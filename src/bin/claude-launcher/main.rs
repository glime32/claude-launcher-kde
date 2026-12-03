//! Conversation picker shown in every Claude window, then the supervisor of Claude.
//!
//! Enter: resume the conversation · Ctrl-N: new one (asks a title) · a title matching
//! nothing + Enter: new conversation with that title · Esc: quit

mod ask;
mod pty;

use ask::{Prompter, expand};
use claude_launcher::index::{self, Session};
use claude_launcher::titles;
use claude_launcher::{
    BLACK, BOLD, COORDINATION, DirWatch, GREY, NEW_ID, Paths, RESET, Rgb, WHITE, color_taken, contour_number, detach, fg, focus, forget_window, frame_rgb, hex,
    input_box, konsole_screen, log_line, note_kwin_spot, placed_by_kwin, publish_windows, record_draft, record_place, record_window,
    restore_place, same_position, show_check, to_free_quarter, window_of, window_place,
    is_coordination, menu, mix, open_windows, reserved, short_dir, which,
};
use serde_json::{Map, Value, json};
use std::env;
use std::ffi::CString;
use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio, exit};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

struct Ctx {
    paths: Paths,
    color: String,
    accent: Rgb,
    light: Rgb,
    selbg: Rgb,
    /// state a reopened window had before the crash, kept until something new happens
    resumed_state: String,
    /// where that window was
    resumed_place: Option<Value>,
    /// and what was typed in it but not sent
    resumed_draft: Option<String>,
}

static CTX: OnceLock<Ctx> = OnceLock::new();
static FIRST_MESSAGE: OnceLock<String> = OnceLock::new();

fn ctx() -> &'static Ctx {
    CTX.get_or_init(|| {
        let c = frame_rgb();
        Ctx {
            paths: Paths::new(),
            color: env::var("CLAUDE_FRAME_COLOR").unwrap_or_default(),
            accent: c,
            light: mix(c, WHITE, 0.45),
            selbg: mix(c, BLACK, 0.75),
            resumed_state: env::var("CLAUDE_REPRISE_ETAT").unwrap_or_default(),
            resumed_place: env::var("CLAUDE_REPRISE_PLACE").ok().and_then(|p| serde_json::from_str(&p).ok()),
            resumed_draft: env::var("CLAUDE_REPRISE_BROUILLON").ok().filter(|d| !d.trim().is_empty()),
        }
    })
}

fn log(msg: &str) {
    log_line(&ctx().paths, msg);
}

/// Title bar: state icon + conversation title.
struct Bar {
    base: String,
    state: String,
    /// « Opus 5.5 · high », from Claude's status line (claude-hook --ligne)
    model: String,
}

static BAR: Mutex<Bar> = Mutex::new(Bar { base: String::new(), state: String::new(), model: String::new() });

fn update_bar(base: Option<&str>, state: Option<&str>) {
    let c = ctx();
    let mut bar = BAR.lock().unwrap();
    if let Some(b) = base {
        bar.base = b.to_string();
        if !c.color.is_empty() {
            let _ = fs::create_dir_all(&c.paths.run);
            let _ = fs::write(c.paths.run_file(&c.color, ".titre"), b);
        }
    }
    if let Some(s) = state {
        bar.state = s.to_string();
        state_stripe(s);
    }
    if !c.color.is_empty() {
        publish_windows(&c.paths);
    }
    let icon = match bar.state.as_str() {
        "travail" => "⏳ ",
        "fini" => "✓ ",
        "attente" => "❗ ",
        _ => "",
    };
    let model = if bar.model.is_empty() { String::new() } else { format!("{} │ ", bar.model) };
    let tail = if icon.is_empty() { String::new() } else { format!(" {}", icon.trim_end()) }; // state on both sides
    let pin = if c.color == COORDINATION { "📌 " } else { "" };
    let title: String = format!("{icon}{model}{pin}{}{tail}", bar.base)
        .chars()
        .map(|ch| if ch < ' ' || ch == '\x7f' { ' ' } else { ch })
        .take(110)
        .collect();
    let mut out = io::stdout().lock();
    let _ = write!(out, "\x1b]2;{title}\x07");
    let _ = out.flush();
}

fn clear_screen() {
    print!("\x1b[0m\x1b[H\x1b[2J");
    let _ = io::stdout().flush();
}

fn color_of(sid: &str) -> Option<String> {
    let data: Value = serde_json::from_slice(&fs::read(&ctx().paths.color_map).ok()?).ok()?;
    data.get(sid)?.as_str().map(str::to_string)
}

/// The first color a conversation got is kept, even when it later opens elsewhere
/// because that color was taken. A contour is never kept: reopened later, the
/// conversation gets a real color.
fn remember_color(sid: &str) {
    let c = ctx();
    if c.color.is_empty() || contour_number(&c.color).is_some() {
        return;
    }
    let mut data: Map<String, Value> = match fs::read(&c.paths.color_map) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(m) => m,
            Err(_) => return,
        },
        Err(_) => Map::new(),
    };
    if data.contains_key(sid) {
        return;
    }
    data.insert(sid.to_string(), Value::String(c.color.clone()));
    if let Some(dir) = c.paths.color_map.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(&c.paths.color_map, serde_json::to_string_pretty(&data).unwrap_or_default());
}

/// Tells the other windows' menus which conversation this window shows.
fn mark_session(sid: &str) {
    let c = ctx();
    if !c.color.is_empty() {
        let _ = fs::write(c.paths.run_file(&c.color, ".session"), sid);
        show_check(&c.paths, &c.color, sid);
        record_window(&c.paths, &c.color, sid, &c.resumed_state);
        if let Some(place) = &c.resumed_place {
            record_place(&c.paths, &c.color, place);
        }
        if let Some(draft) = &c.resumed_draft {
            record_draft(&c.paths, &c.color, sid, draft);
        }
    }
}

static HUNG_UP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_hangup(_: libc::c_int) {
    HUNG_UP.store(true, Ordering::Relaxed);
}

/// Logout, shutdown, or the session already gone.
fn session_ending() -> bool {
    let output = |cmd: &str, args: &[&str]| {
        let out = Command::new(cmd).args(args).stderr(Stdio::null()).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let ksmserver = output("qdbus6", &["org.kde.ksmserver", "/KSMServer", "org.kde.KSMServerInterface.isShuttingDown"]);
    ksmserver.is_none_or(|v| v == "true") || output("systemctl", &["is-system-running"]).is_some_and(|v| v == "stopping")
}

fn terminal_alive() -> bool {
    let mut t: libc::termios = unsafe { std::mem::zeroed() };
    unsafe { libc::tcgetattr(0, &mut t) == 0 }
}

/// Quitting Claude or closing the window by hand forgets it; a window closed by a logout
/// or a shutdown stays recorded, and the next login reopens it (claude-window --reprise).
fn finish(code: i32) -> ! {
    let c = ctx();
    if !c.color.is_empty() {
        let closed = HUNG_UP.load(Ordering::Relaxed) || !terminal_alive();
        if closed && session_ending() {
            log("fenêtre fermée par la fin de session : elle sera rouverte");
        } else {
            forget_window(&c.paths, &c.color);
        }
    }
    leave();
    exit(code)
}

/// This window is closing: off the panel at once.
fn leave() {
    let c = ctx();
    if c.color.is_empty() {
        return;
    }
    for ext in ["", ".session", ".etat", ".titre", ".modele", ".coche", ".question"] {
        let _ = fs::remove_file(c.paths.run_file(&c.color, ext));
    }
    publish_windows(&c.paths);
}

/// The window is gone. Had we died, the kernel would have sent SIGHUP to Claude.
fn hang_up(pid: libc::pid_t) -> ! {
    log("fenêtre fermée");
    unsafe {
        libc::killpg(pid, libc::SIGHUP);
        libc::killpg(pid, libc::SIGCONT);
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut status = 0;
    while unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) } == 0 {
        if Instant::now() > deadline {
            unsafe { libc::killpg(pid, libc::SIGKILL) };
            unsafe { libc::waitpid(pid, &mut status, 0) };
            break;
        }
        sleep(Duration::from_millis(100));
    }
    finish(1)
}

/// Matching theme, reduced motion (less CPU), and the hooks that feed the title bar.
fn claude_cmd(extra: &[&str]) -> Vec<String> {
    let c = ctx();
    let claude = which("claude").unwrap_or_else(|| c.paths.home.join(".local/bin/claude"));
    let mut settings = json!({ "prefersReducedMotion": true });
    if !c.color.is_empty() && c.paths.home.join(format!(".claude/themes/claude-{}.json", c.color)).exists() {
        settings["theme"] = json!(format!("custom:claude-{}", c.color));
    }
    let hook = c.paths.bin.join("claude-hook");
    if !c.color.is_empty() && hook.exists() {
        let h = |state: &str, matcher: Option<&str>| {
            let mut e = json!({ "hooks": [{ "type": "command", "command": format!("{} {state}", hook.display()) }] });
            if let Some(m) = matcher {
                e["matcher"] = json!(m);
            }
            json!([e])
        };
        // prints nothing: only tells the title bar the model and effort in use
        settings["statusLine"] = json!({ "type": "command", "command": format!("{} --ligne", hook.display()) });
        settings["hooks"] = json!({
            "UserPromptSubmit": h("travail", None),
            "PostToolUse": h("travail", Some("*")),
            "Stop": h("fini", None),
            "Notification": h("attente", None),
            "PermissionRequest": h("attente", None),
        });
    }
    // claude-relais (~/claude-tel) lets the phone type in the window and read its screen, even locked
    let relais = c.paths.bin.join("claude-relais");
    let mut cmd: Vec<String> = relais.exists().then(|| relais.to_string_lossy().into_owned()).into_iter().collect();
    cmd.push(claude.to_string_lossy().into_owned());
    cmd.extend(extra.iter().map(|s| s.to_string()));
    cmd.extend(["--settings".to_string(), settings.to_string()]);
    cmd
}

struct Watch {
    id: String,
    file: Box<dyn Fn() -> Option<PathBuf> + Send>,
    title: String,
    custom: bool,
}

/// Keeps the bar up to date: Claude's state (written by claude-hook) every second, and
/// the conversation title (automatic title, /rename) every 3 s, reading only what was
/// appended to the conversation file.
/// Notes where the window is (asked to KWin), so a crash or a shutdown can put it back.
fn note_place(uuid: &mut Option<String>, last: &mut String) {
    let c = ctx();
    if uuid.is_none() {
        *uuid = window_of(unsafe { libc::getppid() } as u32);
    }
    let Some(id) = uuid.as_deref() else { return };
    match window_place(id) {
        Some(place) if place.to_string() != *last => {
            if !placed_by_kwin(&c.paths, &c.color, &place) {
                record_place(&c.paths, &c.color, &place);
            }
            *last = place.to_string();
        }
        Some(_) => {}
        None => *uuid = None,
    }
}

fn wait_window(konsole: u32) -> Option<String> {
    (0..20).find_map(|i| {
        if i > 0 {
            sleep(Duration::from_millis(250));
        }
        window_of(konsole)
    })
}

fn spot(p: &Value) -> String {
    format!("{},{} ({}×{})", p["x"], p["y"], p["w"], p["h"])
}

/// For 10 s, puts the window back at `place` whenever it is somewhere else. Where it ends,
/// and how many times it was put there.
fn settle(konsole: u32, uuid: &mut String, place: &Value) -> (Option<Value>, u32) {
    let c = ctx();
    let (mut now, mut tries) = (None, 1);
    for wait in [300, 700, 1500, 3000, 5000] {
        sleep(Duration::from_millis(wait));
        now = window_place(uuid).or_else(|| {
            *uuid = window_of(konsole)?;
            window_place(uuid)
        });
        if !now.as_ref().is_some_and(|p| same_position(p, place)) {
            tries += 1;
            restore_place(&c.paths, konsole, place);
        }
    }
    (now, tries)
}

/// A new window goes to a free quarter of the desktop shown (user's choice, 17/11), or
/// stays in the middle where KWin put it when none is free.
fn place_new() {
    let c = ctx();
    let konsole = unsafe { libc::getppid() } as u32;
    let Some(mut uuid) = wait_window(konsole) else { return };
    let Some(first) = window_place(&uuid) else { return };
    // twice: KWin may still undo a move made this early
    let target = (0..2).find_map(|_| {
        to_free_quarter(&c.paths, konsole);
        window_place(&uuid).filter(|p| !same_position(p, &first))
    });
    let Some(target) = target else {
        log(&format!("fenêtre neuve laissée en {} : aucun quart libre", spot(&first)));
        return;
    };
    note_kwin_spot(&c.paths, &c.color, konsole, &first);
    match settle(konsole, &mut uuid, &target) {
        (Some(p), tries) if same_position(&p, &target) => log(&format!(
            "fenêtre neuve mise dans un quart libre : {} ({tries} essai{})",
            spot(&p),
            if tries > 1 { "s" } else { "" }
        )),
        (now, _) => log(&format!(
            "fenêtre neuve pas restée dans son quart {} : en {}",
            spot(&target),
            now.as_ref().map(spot).unwrap_or_else(|| "?".into())
        )),
    }
}

/// A window reopened after a crash goes back where it was, once KWin shows it. Then it is
/// checked for 10 s and put back again if needed: when the windows reopen at login, KWin
/// may send one back to its own spot afterwards (bleu and vert, 16/11).
fn put_back(place: Value) {
    let c = ctx();
    let konsole = unsafe { libc::getppid() } as u32;
    let Some(mut uuid) = wait_window(konsole) else {
        log("fenêtre introuvable : pas remise à sa place");
        return;
    };
    let first = window_place(&uuid);
    if let Some(first) = &first {
        note_kwin_spot(&c.paths, &c.color, konsole, first);
    }
    restore_place(&c.paths, konsole, &place);
    let (now, tries) = settle(konsole, &mut uuid, &place);
    let kwin = first.as_ref().map(spot).unwrap_or_else(|| "?".into());
    match now {
        Some(p) if same_position(&p, &place) => log(&format!(
            "fenêtre remise à sa place {} (KWin l'avait mise en {kwin}, {tries} essai{})",
            spot(&p),
            if tries > 1 { "s" } else { "" }
        )),
        Some(p) => log(&format!("fenêtre pas restée à sa place : en {} au lieu de {} (KWin : {kwin})", spot(&p), spot(&place))),
        None => log("fenêtre perdue de vue pendant la remise à sa place"),
    }
}

/// Claude's state as a colored line under the title (Konsole's tab color): yellow while it
/// works, red when it waits for approval, green when it is done.
fn state_stripe(state: &str) {
    let color = match state {
        "travail" => "#eab308",
        "attente" => "#ef4444",
        "fini" => "#22c55e",
        _ => "",
    };
    let Ok(bus) = dbus::blocking::Connection::new_session() else { return };
    let konsole = unsafe { libc::getppid() };
    let proxy = bus.with_proxy(format!("org.kde.konsole-{konsole}"), "/Sessions/1", Duration::from_millis(500));
    let _: Result<(), _> = proxy.method_call("org.kde.konsole.Session", "setTabColor", (color,));
}

/// What is typed in the input box, saved every 6 s (when it changed) so a crash or a
/// shutdown doesn't lose it.
fn note_draft(bus: &mut Option<dbus::blocking::Connection>, last: &mut Option<String>, session: &str) {
    let c = ctx();
    if bus.is_none() {
        *bus = dbus::blocking::Connection::new_session().ok();
    }
    let Some(conn) = bus.as_ref() else { return };
    let konsole = unsafe { libc::getppid() } as u32;
    let Some(text) = konsole_screen(conn, konsole).and_then(|s| input_box(&s)) else { return };
    if last.as_deref() != Some(text.as_str()) {
        record_draft(&c.paths, &c.color, session, &text);
        *last = Some(text);
    }
}

/// SIGHUP must reach the main thread (blocked in waitpid), not these helpers.
fn spawn_quiet(f: impl FnOnce() + Send + 'static) {
    unsafe {
        let mut hup: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut hup);
        libc::sigaddset(&mut hup, libc::SIGHUP);
        libc::pthread_sigmask(libc::SIG_BLOCK, &hup, std::ptr::null_mut());
        thread::spawn(f);
        libc::pthread_sigmask(libc::SIG_UNBLOCK, &hup, std::ptr::null_mut());
    }
}

/// Title of the background agent Claude's agents view shows in this window instead of its
/// own conversation (~/.claude/sessions/<pid>.json says parkedJobId), while it does.
/// `found` keeps which of those files is this window's Claude.
fn parked_title(paths: &Paths, sid: &str, found: &mut Option<PathBuf>) -> Option<String> {
    let read = |p: &Path| fs::read(p).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let mine = |v: &Value| v["sessionId"].as_str() == Some(sid);
    let claude = match found.as_deref().and_then(read).filter(mine) {
        Some(v) => v,
        None => {
            let dir = fs::read_dir(paths.home.join(".claude/sessions")).ok()?;
            let (p, v) = dir
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .find_map(|p| read(&p).filter(mine).map(|v| (p, v)))?;
            *found = Some(p);
            v
        }
    };
    let job = claude["parkedJobId"].as_str().filter(|j| !j.is_empty() && j.bytes().all(|b| b.is_ascii_alphanumeric()))?;
    let job = read(&paths.home.join(format!(".claude/jobs/{job}/state.json")))?;
    let agent = job["sessionId"].as_str()?;
    titles::stored(paths, agent)
        .map(|t| t.titre)
        .filter(|t| !t.is_empty())
        .or_else(|| index::find_session(paths, agent).map(|s| s.title).filter(|t| !t.is_empty()))
        .or_else(|| job["name"].as_str().map(str::to_string))
}

fn watch_title(w: Watch) {
    let c = ctx();
    let state_file = c.paths.run_file(&c.color, ".etat");
    let model_file = c.paths.run_file(&c.color, ".modele");
    let (mut pos, mut tick) = (None::<u64>, 0u64);
    let (mut current, mut has_custom) = (w.title, w.custom);
    let (mut window, mut place) = (None, String::new());
    let mut has_short = false;
    let (mut bus, mut draft) = (None, None);
    let (mut parked, mut claude_file) = (None::<String>, None);
    // the state is shown as soon as claude-hook writes it, the rest once a second
    let wake = DirWatch::new(&c.paths.run, &format!("{}.etat", c.color));
    let mut next = Instant::now() + Duration::from_secs(1);
    loop {
        let left = next.saturating_duration_since(Instant::now());
        match &wake {
            Some(w) => {
                w.wait(left);
            }
            None => sleep(left),
        }
        let state = fs::read_to_string(&state_file).map(|s| s.trim().to_string()).unwrap_or_default();
        if state != BAR.lock().unwrap().state {
            update_bar(None, Some(&state));
        }
        if Instant::now() < next {
            continue;
        }
        next = Instant::now() + Duration::from_secs(1);
        tick += 1;
        let model = fs::read_to_string(&model_file).map(|s| s.trim().to_string()).unwrap_or_default();
        if model != BAR.lock().unwrap().model {
            BAR.lock().unwrap().model = model;
            update_bar(None, None);
        }
        if !c.color.is_empty() && tick % 30 == 5 {
            note_place(&mut window, &mut place);
        }
        if !c.color.is_empty() && tick % 6 == 0 {
            note_draft(&mut bus, &mut draft, &w.id);
        }
        if tick % 3 != 0 {
            continue;
        }
        let agent = parked_title(&c.paths, &w.id, &mut claude_file);
        if agent != parked {
            log(&format!("agent en fond affiché : {agent:?}"));
            parked = agent;
            update_bar(Some(parked.as_deref().unwrap_or(&current)), None);
        }
        // short title from Haiku (claude-titre): wins over Claude's automatic one
        if !has_custom
            && let Some(t) = titles::stored(&c.paths, &w.id).map(|t| t.titre).filter(|t| !t.is_empty())
        {
            has_short = true;
            if t != current {
                current = t;
                if parked.is_none() {
                    update_bar(Some(&current), None);
                }
                log(&format!("titre court : {current:?}"));
            }
        }
        let Some(path) = (w.file)() else { continue };
        let Ok(size) = fs::metadata(&path).map(|m| m.len()) else { continue };
        let start = match pos {
            Some(p) if p <= size => p,
            _ => size.saturating_sub(512_000),
        };
        pos = Some(start);
        if size == start {
            continue;
        }
        let mut chunk = Vec::new();
        let Ok(mut f) = fs::File::open(&path) else { continue };
        if f.seek(SeekFrom::Start(start)).is_err() || f.take(size - start).read_to_end(&mut chunk).is_err() {
            continue;
        }
        let Some(nl) = chunk.iter().rposition(|&b| b == b'\n') else { continue };
        pos = Some(start + nl as u64 + 1);
        let (custom, ai) = index::titles_in(&chunk[..=nl]);
        let new = custom.clone().or(if has_custom || has_short { None } else { ai });
        has_custom |= custom.is_some();
        if let Some(t) = new
            && t != current
        {
            current = t;
            if parked.is_none() {
                update_bar(Some(&current), None);
            }
            log(&format!("titre mis à jour : {current:?}"));
        }
    }
}

/// Runs Claude and stays behind it, like a shell would: Claude gets its own process
/// group in the foreground of the terminal, otherwise Linux drops its Ctrl+Z and it
/// stays stuck "suspended". If it does stop, it is resumed at once, since there is
/// no shell here to type `fg`.
fn launch(cwd: &Path, args: Vec<String>, watch: Watch) -> ! {
    let _ = env::set_current_dir(cwd);
    log(&format!("lancement dans {} : {:?}", cwd.display(), &args[1..]));
    if ctx().color == COORDINATION {
        let n = index::number_coordinations(&ctx().paths, &watch.id);
        if n > 0 {
            log(&format!("{n} anciennes coordinations numérotées"));
        }
    }
    // SAFETY: no other thread is running at this point
    unsafe {
        env::set_var("CLAUDE_CODE_DISABLE_TERMINAL_TITLE", "1");
        env::set_var("CLAUDE_KONSOLE_PID", libc::getppid().to_string()); // tells claude-hook if the window has focus
        env::set_var("CLAUDE_REPRISE", "1"); // claude-hook may record this window, finish() cleans up
        // Ctrl+G opens the message in Kate, where a copied image pastes as a file mark
        if which("kate").is_some() {
            let editor = ctx().paths.bin.join("claude-editeur");
            env::set_var("VISUAL", &editor);
            env::set_var("EDITOR", &editor);
        }
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = on_hangup as *const () as usize;
        libc::sigemptyset(&mut sa.sa_mask);
        libc::sigaction(libc::SIGHUP, &sa, std::ptr::null_mut()); // no SA_RESTART: waitpid returns
    }
    // Claude's classic renderer writes after whatever is on screen: start from a clean one,
    // without the menu's questions in the scrollback either
    print!("\x1b[0m\x1b[H\x1b[2J\x1b[3J");
    let _ = io::stdout().flush();
    let cargs: Vec<CString> = args.iter().filter_map(|a| CString::new(a.as_str()).ok()).collect();
    let mut argv: Vec<*const libc::c_char> = cargs.iter().map(|a| a.as_ptr()).collect();
    argv.push(std::ptr::null());

    let pid = unsafe { libc::fork() };
    if pid < 0 {
        log("fork impossible");
        exit(1);
    }
    if pid == 0 {
        unsafe {
            libc::setpgid(0, 0);
            libc::signal(libc::SIGTTOU, libc::SIG_IGN);
            libc::tcsetpgrp(0, libc::getpgrp());
            libc::signal(libc::SIGTTOU, libc::SIG_DFL);
            libc::signal(libc::SIGPIPE, libc::SIG_DFL);
            libc::execv(argv[0], argv.as_ptr());
            libc::_exit(127);
        }
    }
    unsafe {
        libc::setpgid(pid, pid);
        for s in [libc::SIGINT, libc::SIGQUIT, libc::SIGTSTP, libc::SIGTTOU] {
            libc::signal(s, libc::SIG_IGN);
        }
    }
    spawn_quiet(move || watch_title(watch));
    loop {
        let mut status = 0;
        if unsafe { libc::waitpid(pid, &mut status, libc::WUNTRACED) } < 0 {
            if io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                if HUNG_UP.load(Ordering::Relaxed) {
                    hang_up(pid);
                }
                continue;
            }
            finish(1);
        }
        if libc::WIFSTOPPED(status) {
            log("Claude suspendu (Ctrl+Z) : reprise automatique");
            sleep(Duration::from_millis(200));
            unsafe {
                libc::tcsetpgrp(0, pid);
                libc::killpg(pid, libc::SIGCONT);
            }
            continue;
        }
        let code = if libc::WIFEXITED(status) { libc::WEXITSTATUS(status) } else { -libc::WTERMSIG(status) };
        log(&format!("Claude terminé (code {code})"));
        finish(if code >= 0 { code } else { 1 });
    }
}

fn ask(p: &mut Prompter, styled: &str, dirs: bool) -> String {
    let plain = ask::strip_ansi(styled);
    log(&format!("question : {}", plain.split('(').next().unwrap_or("").trim()));
    match p.ask(styled, dirs) {
        Some(r) => {
            log(&format!("réponse : {r:?}"));
            r
        }
        None => {
            log("annulé");
            exit(0);
        }
    }
}

fn ask_dir(p: &mut Prompter, recent: &[PathBuf]) -> PathBuf {
    let c = ctx();
    let v = fg(c.light);
    println!("\n{GREY}Dossier :{RESET}");
    println!("  {v}Entrée{RESET} ~/claude {GREY}(dossier des conversations){RESET}");
    for (i, d) in recent.iter().enumerate() {
        println!("  {v}{:>6}{RESET} {}", i + 1, short_dir(&c.paths.home, &d.to_string_lossy()));
    }
    println!("  {v}{:>6}{RESET} ton dossier perso\n", "~");
    loop {
        let raw = ask(p, &format!("Dossier {GREY}(Entrée, numéro ou chemin · Tab pour compléter){RESET} : "), true);
        if raw.is_empty() {
            let d = c.paths.home.join("claude");
            let _ = fs::create_dir(&d);
            return d;
        }
        if raw.bytes().all(|b| b.is_ascii_digit())
            && let Ok(n) = raw.parse::<usize>()
            && (1..=recent.len()).contains(&n)
        {
            return recent[n - 1].clone();
        }
        let d = expand(&c.paths.home, &raw);
        if d.is_dir() {
            return fs::canonicalize(&d).unwrap_or(d);
        }
        if d.exists() {
            println!("{} n'est pas un dossier.", d.display());
            continue;
        }
        let answer = ask(p, &format!("{} n'existe pas. Le créer ? (o/N) ", d.display()), false).to_lowercase();
        if ["o", "oui", "y", "yes"].contains(&answer.as_str()) && fs::create_dir_all(&d).is_ok() {
            return d;
        }
    }
}

fn uuid4() -> String {
    let mut b = [0u8; 16];
    unsafe { libc::getrandom(b.as_mut_ptr().cast(), b.len(), 0) };
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

fn new_session(title: Option<String>, folder: Option<PathBuf>) -> ! {
    let c = ctx();
    log("nouvelle conversation");
    println!("{BOLD}{}Nouvelle conversation{RESET}\n", fg(c.light));
    let Some(mut p) = Prompter::new(&c.paths.home) else {
        log("pas de terminal pour les questions");
        exit(1);
    };
    let title = match title {
        Some(t) => {
            println!("Titre   : {t}");
            t
        }
        None => ask(&mut p, &format!("Titre   {GREY}(Entrée = titre automatique){RESET} : "), false),
    };
    let cwd = match folder {
        Some(d) => {
            println!("Dossier : {}", short_dir(&c.paths.home, &d.to_string_lossy()));
            d
        }
        None => ask_dir(&mut p, &menu::recent_dirs(&c.paths)),
    };
    if is_coordination(&title) && c.color != COORDINATION && !color_taken(&c.paths, COORDINATION) {
        log("nouvelle coordination : ouverte dans sa couleur");
        let mut cmd = Command::new(c.paths.bin.join("claude-window"));
        cmd.args(["--couleur", COORDINATION, "--dossier"]).arg(&cwd).env("CLAUDE_NEW_TITLE", &title);
        if let Some(m) = FIRST_MESSAGE.get() {
            cmd.env("CLAUDE_NEW_MESSAGE", m);
        }
        if let Some(place) = window_of(unsafe { libc::getppid() } as u32).and_then(|w| window_place(&w)) {
            cmd.env("CLAUDE_REPRISE_PLACE", place.to_string());
        }
        let _ = detach(&mut cmd).spawn();
        leave();
        exit(0);
    }
    let sid = uuid4(); // known in advance, so the title of the conversation can be followed
    let shown = if title.is_empty() { "Nouvelle conversation".to_string() } else { title.clone() };
    update_bar(Some(&shown), None);
    remember_color(&sid);
    mark_session(&sid);
    let mut args = vec!["--session-id", sid.as_str()];
    if !title.is_empty() {
        args.extend(["-n", title.as_str()]);
    }
    let id = sid.clone();
    let watch = Watch {
        id: sid.clone(),
        file: Box::new(move || index::session_file(&ctx().paths, &id)),
        title: shown,
        custom: !title.is_empty(),
    };
    let mut cmd = claude_cmd(&args);
    // first message typed on the phone (claude-tel)
    if let Some(m) = FIRST_MESSAGE.get() {
        cmd.push(if m.starts_with('-') { format!(" {m}") } else { m.clone() });
    }
    launch(&cwd, cmd, watch)
}

/// Color the conversation should be shown in, when it isn't this window's: the coordination
/// color for the coordination, an ordinary one for anything else shown in it, else its usual
/// color. None when it can stay here.
fn better_color(s: &Session) -> Option<String> {
    let c = ctx();
    if is_coordination(&s.title) {
        return (c.color != COORDINATION && !color_taken(&c.paths, COORDINATION)).then(|| COORDINATION.to_string());
    }
    if c.color == COORDINATION {
        return Some(color_of(&s.id).filter(|p| !reserved(p) && !color_taken(&c.paths, p)).unwrap_or_default());
    }
    color_of(&s.id).filter(|p| *p != c.color && !reserved(p) && !color_taken(&c.paths, p))
}

fn resume(s: Session, move_to_own_color: bool) {
    let c = ctx();
    if move_to_own_color
        && !c.color.is_empty()
        && let Some(pref) = better_color(&s)
    {
        // reopen it in a window of that color (empty: the first free one), at this one's
        // place, and this one closes
        log(&format!("reprise de {} dans une fenêtre {} (couleur habituelle)", s.id, if pref.is_empty() { "libre" } else { &pref }));
        let mut cmd = Command::new(c.paths.bin.join("claude-window"));
        if !pref.is_empty() {
            cmd.args(["--couleur", &pref]);
        }
        cmd.args(["--reprendre", &s.id]);
        if let Some(place) = window_of(unsafe { libc::getppid() } as u32).and_then(|w| window_place(&w)) {
            cmd.env("CLAUDE_REPRISE_PLACE", place.to_string());
        }
        let _ = detach(&mut cmd).spawn();
        return;
    }
    let cwd = s.meta.cwd.as_deref().map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(|| c.paths.home.clone());
    update_bar(Some(&s.title), None);
    remember_color(&s.id);
    mark_session(&s.id);
    let file = s.file.clone();
    let watch = Watch {
        id: s.id.clone(),
        file: Box::new(move || Some(file.clone())),
        title: s.title.clone(),
        custom: s.meta.custom.is_some(),
    };
    let mut args = vec!["--resume", s.id.as_str()];
    if let Some(draft) = &c.resumed_draft {
        args.extend(["--prefill", draft.as_str()]); // back in the input box, not sent
    }
    launch(&cwd, claude_cmd(&args), watch)
}

/// claude-window adds a Konsole settings folder to XDG_CONFIG_DIRS; everything started
/// from here (fzf, Claude) gets the original value back.
fn restore_config_dirs() {
    let Some(orig) = env::var_os("CLAUDE_ORIG_XDG_CONFIG_DIRS") else { return };
    // SAFETY: first thing in main, before any thread exists
    unsafe {
        env::remove_var("CLAUDE_ORIG_XDG_CONFIG_DIRS");
        if orig.is_empty() {
            env::remove_var("XDG_CONFIG_DIRS");
        } else {
            env::set_var("XDG_CONFIG_DIRS", orig);
        }
    }
}

fn fzf_args(menu_bin: &str) -> Vec<String> {
    let c = ctx();
    let (accent, light, selbg) = (hex(c.accent), hex(c.light), hex(c.selbg));
    let m = menu_bin;
    [
        "--ansi",
        "--delimiter=\t",
        "--with-nth=2..",
        "--nth=3",
        "--tabstop=1",
        "--layout=reverse",
        "--height=100%",
        "--border=none",
        "--prompt=Rechercher › ",
        "--header=Entrée : ouvrir · Ctrl-N : nouvelle · Échap : quitter   ● = déjà ouverte\n\
         Ctrl-F : chercher dans les messages · Ctrl-T : revenir aux titres\n\
         Ctrl-E : épingler · Ctrl-R : renommer · Ctrl-D : supprimer",
        "--print-query",
        "--expect=ctrl-n",
        // the cursor stays on the same conversation when the list is reloaded
        "--id-nth=1",
        "--bind=start:unbind(change,focus)",
    ]
    .into_iter()
    .map(String::from)
    .chain([
        // in "messages" mode, Enter with no result doesn't create a conversation
        format!(
            "--bind=enter:transform:case \"$FZF_PROMPT\" in Nouveau*) {m} nommer {{q}};; Dans*) echo accept;; \
             *) echo accept-or-print-query;; esac"
        ),
        format!("--bind=esc:transform:case \"$FZF_PROMPT\" in Nouveau*) {m} annuler;; *) echo abort;; esac"),
        format!("--bind=ctrl-r:transform:{m} renommer {{1}}"),
        format!("--bind=ctrl-d:transform:{m} supprimer {{1}}"),
        // moving after a first Ctrl-D cancels it
        format!("--bind=focus:execute-silent({m} oublier)+change-footer()+unbind(focus)"),
        format!("--bind=ctrl-f:change-prompt(Dans les messages › )+disable-search+reload({m} search {{q}})+first+rebind(change)"),
        format!("--bind=change:reload({m} search {{q}})+first"),
        format!("--bind=ctrl-e:execute-silent({m} pin {{1}})+change-prompt(Rechercher › )+enable-search+unbind(change)+reload({m} list)"),
        format!("--bind=ctrl-t:change-prompt(Rechercher › )+enable-search+unbind(change)+reload({m} list)+first"),
        "--with-shell=sh -c".to_string(),
        format!("--preview={m} preview {{1}} {{q}}"),
        "--preview-window=right,45%,wrap,border-left".to_string(),
        format!(
            "--color=fg+:#ffffff,bg+:{selbg},hl:{light},hl+:{light},pointer:{accent},prompt:{light},border:{accent},\
             label:{light},header:#8a8a8a,info:{accent},preview-border:{accent}"
        ),
    ])
    .collect()
}

fn main() {
    run();
    leave();
}

fn run() {
    restore_config_dirs();
    let c = ctx();
    log(&format!("démarrage (cadre {})", if c.color.is_empty() { "?" } else { &c.color }));
    if !c.color.is_empty() {
        for ext in [".etat", ".session", ".coche", ".question"] {
            let _ = fs::remove_file(c.paths.run_file(&c.color, ext));
        }
    }
    update_bar(Some("Claude Code"), Some(""));
    // conversations still without a short title get one, in the background
    // reaped by a thread: the launcher lives as long as the window, it would keep a zombie
    if let Ok(mut titre) = detach(Command::new(c.paths.bin.join("claude-titre")).arg("--tout")).spawn() {
        std::thread::spawn(move || titre.wait());
    }
    let direct = env::var("CLAUDE_RESUME_SID").unwrap_or_default();
    let folder = env::var_os("CLAUDE_NEW_DIR").map(PathBuf::from).filter(|d| d.is_dir());
    // a new conversation asked from the phone: its title and first message (claude-tel)
    let new_title = env::var("CLAUDE_NEW_TITLE").ok().filter(|t| !t.trim().is_empty());
    if let Some(m) = env::var("CLAUDE_NEW_MESSAGE").ok().filter(|m| !m.trim().is_empty()) {
        let _ = FIRST_MESSAGE.set(m);
    }
    // SAFETY: still single-threaded
    unsafe {
        env::remove_var("CLAUDE_RESUME_SID");
        env::remove_var("CLAUDE_NEW_DIR");
        env::remove_var("CLAUDE_NEW_TITLE");
        env::remove_var("CLAUDE_NEW_MESSAGE");
        env::remove_var("CLAUDE_REPRISE_ETAT");
        env::remove_var("CLAUDE_REPRISE_PLACE");
        env::remove_var("CLAUDE_REPRISE_BROUILLON");
    }
    if let Some(place) = c.resumed_place.clone() {
        spawn_quiet(move || put_back(place));
    } else if !c.color.is_empty() {
        spawn_quiet(place_new);
    }
    if !direct.is_empty()
        && let Some(s) = index::find_session(&c.paths, &direct)
    {
        log(&format!("ouverture directe de {direct}"));
        clear_screen();
        return resume(s, false);
    }
    if let Some(d) = folder {
        log(&format!("nouvelle conversation dans {}", d.display()));
        new_session(new_title, Some(d));
    }

    let rows = menu::list(&c.paths);
    log(&format!("{} conversations lues", rows.matches('\n').count().saturating_sub(1)));
    let menu_bin = c.paths.bin.join("claude-menu");
    log("menu affiché");
    let (code, out) = pty::run_fzf(&fzf_args(&menu_bin.to_string_lossy()), rows);
    let lines: Vec<&str> = out.split('\n').collect();
    let query = lines.first().map(|l| l.trim()).unwrap_or("");
    let key = lines.get(1).copied().unwrap_or("");
    let choice = lines.get(2).copied().unwrap_or("");
    let sid = choice.split('\t').next().unwrap_or("");
    log(&format!(
        "menu fermé (code {code}, touche {}, choix {})",
        if key.is_empty() { "Entrée" } else { key },
        if sid.is_empty() { "-" } else { sid }
    ));
    if code != 0 && code != 1 {
        return; // Esc / Ctrl-C
    }
    clear_screen();

    if key == "ctrl-n" || choice.is_empty() {
        new_session((!query.is_empty()).then(|| query.to_string()), None);
    }
    if sid == NEW_ID {
        new_session(None, None);
    }
    if let Some(w) = open_windows(&c.paths).get(sid) {
        // already open: show its window instead of opening a second one
        log(&format!("{sid} déjà ouverte (fenêtre {}) : mise au premier plan", w.color));
        focus(&c.paths, &w.pid);
        return;
    }
    if let Some(s) = index::find_session(&c.paths, sid) {
        resume(s, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parked_window_shows_the_agent_title() {
        let d = std::env::temp_dir().join(format!("fenetre-garee-{}", std::process::id()));
        let paths = Paths {
            home: d.clone(),
            titles: d.join("titres"),
            projects: d.join(".claude/projects"),
            cache: d.join("cache"),
            index: d.join("cache/index"),
            ..Paths::new()
        };
        fs::create_dir_all(d.join(".claude/sessions")).unwrap();
        fs::create_dir_all(d.join(".claude/jobs/abc123")).unwrap();
        fs::create_dir_all(&paths.titles).unwrap();
        let mine = d.join(".claude/sessions/42.json");
        fs::write(d.join(".claude/sessions/7.json"), r#"{"sessionId":"autre","parkedJobId":"zzz"}"#).unwrap();
        fs::write(&mine, r#"{"sessionId":"fenetre","parkedJobId":"abc123"}"#).unwrap();
        fs::write(d.join(".claude/jobs/abc123/state.json"), r#"{"sessionId":"agent","name":"nom-auto"}"#).unwrap();
        let mut found = None;
        assert_eq!(parked_title(&paths, "fenetre", &mut found).as_deref(), Some("nom-auto"));
        assert_eq!(found.as_deref(), Some(mine.as_path()));
        fs::write(paths.titles.join("agent.json"), r#"{"titre":"Site révision"}"#).unwrap();
        assert_eq!(parked_title(&paths, "fenetre", &mut found).as_deref(), Some("Site révision"));
        fs::write(&mine, r#"{"sessionId":"fenetre"}"#).unwrap();
        assert_eq!(parked_title(&paths, "fenetre", &mut found), None);
        assert_eq!(parked_title(&paths, "personne", &mut None), None);
        let _ = fs::remove_dir_all(&d);
    }
}
