//! Claude Code hook, in the windows opened from the menu:
//!   claude-hook travail   prompt sent, tool used
//!   claude-hook fini      Claude finished its answer
//!   claude-hook attente   Claude asks for a permission (PermissionRequest at once, the
//!                         notification 6 s later if it is still unanswered)
//!   claude-hook --attendre  for the panel: returns when fenetres.json changes
//!   claude-hook --ligne     status line: size of the conversation, bottom right
//! Writes the state shown in the title bar and the panel, and notifies when the window
//! isn't the one you are looking at. The hooks must never print anything: Claude would
//! add it to the conversation (only --ligne does, for the status line).

use claude_launcher::{
    DirWatch, Paths, detach, focus, placed_by_kwin, publish_windows, read_trim, record_place, record_state, titles, window_of, window_place,
};
use serde_json::{Value, json};
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn run(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd)
        .args(args)
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// Screen locked or session idle: you are not at the computer.
fn away() -> bool {
    let session = env::var("XDG_SESSION_ID").unwrap_or_default();
    run("loginctl", &["show-session", &session, "-p", "LockedHint", "-p", "IdleHint"]).contains("=yes")
        || run("qdbus6", &["org.freedesktop.ScreenSaver", "/ScreenSaver", "org.freedesktop.ScreenSaver.GetActive"]) == "true"
}

/// He sleeps: ~/.local/state/il-dort, written when he says so, counts for 14 h.
fn asleep(paths: &Paths) -> bool {
    fs::metadata(paths.home.join(".local/state/il-dort"))
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|e| e < Duration::from_secs(14 * 3600)))
}

fn focused(konsole: &str) -> bool {
    !konsole.is_empty()
        && run(
            "qdbus6",
            &[
                &format!("org.kde.konsole-{konsole}"),
                "/konsole/MainWindow_1",
                "org.freedesktop.DBus.Properties.Get",
                "org.qtproject.Qt.QWidget",
                "isActiveWindow",
            ],
        ) == "true"
}

/// Plasma's « Ne pas déranger ».
fn do_not_disturb() -> bool {
    use dbus::blocking::stdintf::org_freedesktop_dbus::Properties;
    let Ok(bus) = dbus::blocking::Connection::new_session() else { return false };
    let proxy = bus.with_proxy("org.freedesktop.Notifications", "/org/freedesktop/Notifications", Duration::from_millis(500));
    proxy.get("org.freedesktop.Notifications", "Inhibited").unwrap_or(false)
}

/// Stream volume relative to the PC's: 70 % on KDE's volume slider, which is cubic.
const CHIME_VOLUME: &str = "0.343";

/// A short sound next to the notification, a different one when Claude waits for you.
/// Several windows finishing at once give one sound.
fn chime(paths: &Paths, done: bool) {
    let name = if done { "completion-success" } else { "message-attention" };
    let stamp = paths.run.join(format!(".son-{name}"));
    let recent = fs::metadata(&stamp)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|e| e < Duration::from_secs(2)));
    if recent || fs::write(&stamp, "").is_err() {
        return;
    }
    let file = format!("/usr/share/sounds/ocean/stereo/{name}.oga");
    let _ = detach(Command::new("pw-play").args(["--volume", CHIME_VOLUME, &file])).spawn();
}

/// Phone notification through ntfy, same channel as the Claude usage widget.
fn push(paths: &Paths, title: &str, body: &str, done: bool) {
    let cfg: Value = fs::read(paths.home.join(".config/claude-usage/config.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null);
    let topic = cfg["ntfy_topic"].as_str().unwrap_or("");
    if topic.is_empty() {
        return;
    }
    let server = cfg["ntfy_server"].as_str().unwrap_or("https://ntfy.sh");
    let tag = if done { "white_check_mark" } else { "warning" };
    // priority 1 on ntfy: in the list, no sound, no vibration
    let priority = if asleep(paths) { 1 } else { 3 };
    let payload = json!({ "topic": topic, "title": title, "message": body, "tags": [tag], "priority": priority }).to_string();
    let child = detach(Command::new("curl").args(["-s", "-m", "10", "-o", "/dev/null", "-d", "@-", server]))
        .stdin(Stdio::piped())
        .spawn();
    if let Ok(mut child) = child
        && let Some(mut stdin) = child.stdin.take()
    {
        let _ = stdin.write_all(payload.as_bytes());
    }
}

/// How long the « Afficher » button keeps working. Plasma never closes a notification
/// that went into the history, so `notify-send -w` would otherwise stay alive with this
/// process (≈ 11 MB together) until it is closed by hand. Past this delay notify-send is
/// killed: the notification stays in the history, its button just does nothing anymore.
const CLICK_WAIT: Duration = Duration::from_secs(120);

/// Desktop notification; its « Afficher » button raises the window. Runs detached so
/// Claude doesn't wait for the click.
fn notifier(paths: &Paths, args: &[String]) {
    let [title, body, konsole] = args else { return };
    let icon = paths.icons.join("claude-code.png");
    let Ok(mut child) = Command::new("notify-send")
        .args(["-a", "Claude Code", "-i"])
        .arg(icon)
        .args(["-A", "afficher=Afficher", "-w", "--", title, body])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    let Some(mut stdout) = child.stdout.take() else { return };
    // read in a thread so the wait can give up: no polling while the notification is up
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut out = String::new();
        let _ = stdout.read_to_string(&mut out);
        let _ = tx.send(out);
    });
    let clicked = match rx.recv_timeout(CLICK_WAIT) {
        Ok(out) => out.trim() == "afficher",
        Err(_) => {
            let _ = child.kill();
            false
        }
    };
    let _ = child.wait();
    if clicked && !konsole.is_empty() {
        focus(paths, konsole);
    }
}

/// Same state on disk, for windows opened by a launcher that cleans it up when the window
/// is closed by hand (CLAUDE_REPRISE=1): after a crash or a shutdown, claude-window
/// --reprise reopens them.
fn remember(paths: &Paths, color: &str, state: &str) {
    if env::var("CLAUDE_REPRISE").as_deref() == Ok("1") {
        record_state(paths, color, state);
    }
}

/// Where the window is, at the end of each answer (the launcher also checks every 30 s).
fn remember_place(paths: &Paths, color: &str) {
    if env::var("CLAUDE_REPRISE").as_deref() != Ok("1") {
        return;
    }
    let Some(konsole) = env::var("CLAUDE_KONSOLE_PID").ok().and_then(|p| p.parse().ok()) else { return };
    if let Some(place) = window_of(konsole).and_then(|w| window_place(&w))
        && !placed_by_kwin(paths, color, &place)
    {
        record_place(paths, color, &place);
    }
}

/// A conversation without a short title gets one from Haiku, in the background: the first
/// message is enough, and Claude doesn't wait for it.
fn title_soon(paths: &Paths, input: &str) {
    let data: Value = serde_json::from_str(input).unwrap_or(Value::Null);
    if data["hook_event_name"] != "UserPromptSubmit" {
        return;
    }
    let (Some(id), Some(prompt)) = (data["session_id"].as_str(), data["prompt"].as_str()) else { return };
    if prompt.trim_start().starts_with('/')
        || titles::stored(paths, id).is_some()
        || paths.titles.join(format!("{id}.encours")).exists()
    {
        return;
    }
    let prompt: String = prompt.chars().take(2500).collect();
    let _ = detach(Command::new(paths.bin.join("claude-titre")).args([id, &prompt])).spawn();
}

/// The 5 h and weekly limits Claude Code got with its last answer, left for the usage widget:
/// claude-usage reads this file instead of calling the API. Inside one period usage only
/// grows, so a lower number comes from a window that stayed idle: it is dropped.
fn note_usage(limits: &Value, file: &Path, now: i64) {
    let old: Value = fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    let mut new = json!({ "t": now });
    let mut changed = false;
    for k in ["five_hour", "seven_day"] {
        let (ou, or) = (old[k]["u"].as_f64(), old[k]["r"].as_f64().map(|r| r as i64));
        new[k] = old[k].clone();
        let (Some(u), Some(r)) = (limits[k]["used_percentage"].as_f64(), limits[k]["resets_at"].as_f64()) else { continue };
        let (u, r) = (u.round(), r as i64);
        if r <= now {
            continue;
        }
        match (ou, or) {
            (Some(ou), Some(or)) if (r - or).abs() <= 120 && u < ou => return,
            (Some(_), Some(or)) if r < or - 120 => return,
            (Some(ou), Some(or)) if (r - or).abs() <= 120 && u == ou => {}
            _ => {
                new[k] = json!({ "u": u, "r": r });
                changed = true;
            }
        }
    }
    let seen = [&new["five_hour"], &new["seven_day"]].iter().any(|w| w.is_object());
    // same numbers: they only confirm that the ones we have are still right, once a minute
    if !seen || (!changed && now - old["t"].as_i64().unwrap_or(0) < 60) {
        return;
    }
    if let Some(dir) = file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    if fs::write(&tmp, new.to_string()).is_ok() {
        let _ = fs::rename(&tmp, file);
    }
}

/// Status line command: prints nothing, only notes « Opus 5.5 · high » for the title bar
/// and the usage limits for the widget.
fn model_line(paths: &Paths) {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let color = env::var("CLAUDE_FRAME_COLOR").unwrap_or_default();
    if color.is_empty() {
        return;
    }
    let data: Value = serde_json::from_str(&input).unwrap_or(Value::Null);
    if let Some(dir) = env::var_os("XDG_RUNTIME_DIR") {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        note_usage(&data["rate_limits"], &Path::new(&dir).join("claude-usage/fenetres.json"), now);
    }
    let model = data["model"]["display_name"].as_str().unwrap_or("").trim();
    let effort = data["effort"]["level"].as_str().unwrap_or("").trim();
    let text = match (model.is_empty(), effort.is_empty()) {
        (false, false) => format!("{model} · {effort}"),
        (false, true) => model.to_string(),
        _ => String::new(),
    };
    let file = paths.run_file(&color, ".modele");
    if !text.is_empty() && read_trim(&file).as_deref() != Some(text.as_str()) {
        let _ = fs::write(&file, format!("{text}\n"));
    }
    let tokens = data["context_window"]["total_input_tokens"].as_u64().unwrap_or(0);
    if tokens > 0 {
        let title = read_trim(paths.run_file(&color, ".titre")).unwrap_or_default();
        print!("{}", size_line(tokens, &title, terminal_width()));
    }
}

/// Fenêtres importantes ou lourdes, un début de titre par ligne : leur relais est doublé.
fn relais_long(title: &str) -> bool {
    let home = std::env::var("HOME").unwrap_or_default();
    std::fs::read_to_string(format!("{home}/.config/claude-launcher/relais-long"))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .any(|l| !l.is_empty() && !l.starts_with('#') && title.starts_with(l))
}

/// « 312k / 300k ▰▰▰▰▰▰▰▰▰▱ relais », right-aligned: grey under 250k, yellow up to
/// the relay (300k for the coordination, 365k for the others, doubled for the titles
/// in ~/.config/claude-launcher/relais-long), red beyond.
fn size_line(tokens: u64, title: &str, width: usize) -> String {
    let base: u64 = if title.starts_with("Coordination") { 300 } else { 365 };
    let limit = if relais_long(title) { base * 2 } else { base };
    let k = (tokens + 500) / 1000;
    let (r, g, b) = if k > limit {
        (240, 90, 90)
    } else if k >= 250 {
        (232, 184, 48)
    } else {
        (130, 130, 140)
    };
    let full = ((k * 10 + limit / 2) / limit).min(10) as usize;
    let bar = format!("{}{}", "▰".repeat(full), "▱".repeat(10 - full));
    let mut text = format!("{k}k / {limit}k  {bar}");
    if k > limit {
        text.push_str("  relais");
    }
    let pad = width.saturating_sub(text.chars().count() + 4);
    // Claude Code trims the leading spaces: a reset in front keeps them
    format!("\x1b[0m{}\x1b[38;2;{r};{g};{b}m{text}\x1b[0m", " ".repeat(pad))
}

/// Columns of Claude's terminal: the status line command itself has no tty.
fn terminal_width() -> usize {
    let Some(claude) = claude_pid() else { return 0 };
    for fd in 0..3 {
        let Ok(tty) = fs::File::open(format!("/proc/{claude}/fd/{fd}")) else { continue };
        let mut size: libc::winsize = unsafe { std::mem::zeroed() };
        if unsafe { libc::ioctl(std::os::fd::AsRawFd::as_raw_fd(&tty), libc::TIOCGWINSZ, &mut size) } == 0 && size.ws_col > 0 {
            return size.ws_col as usize;
        }
    }
    0
}

/// Paths of the « [Image : …] » marks claude-editeur writes (images pasted in Kate).
fn image_marks(paths: &Paths, prompt: &str) -> Vec<String> {
    let mut found = Vec::new();
    for part in prompt.split("[Image : ").skip(1) {
        let Some((path, _)) = part.split_once(']') else { continue };
        let path = path.trim();
        let full = match path.strip_prefix("~/") {
            Some(rest) => paths.home.join(rest),
            None => std::path::PathBuf::from(path),
        };
        let full = full.to_string_lossy().into_owned();
        if std::path::Path::new(&full).is_file() && !found.contains(&full) {
            found.push(full);
        }
    }
    found
}

/// The only output this hook ever prints: asks Claude to look at the images of the message.
fn show_images(paths: &Paths, input: &str) {
    let data: Value = serde_json::from_str(input).unwrap_or(Value::Null);
    if data["hook_event_name"] != "UserPromptSubmit" {
        return;
    }
    let images = image_marks(paths, data["prompt"].as_str().unwrap_or(""));
    if images.is_empty() {
        return;
    }
    let context = format!(
        "The message contains images pasted by the user, marked « [Image : path] ». Open each of them with the Read tool before answering, and treat them as attached images: {}",
        images.join(", ")
    );
    let reply = json!({ "hookSpecificOutput": { "hookEventName": "UserPromptSubmit", "additionalContext": context } });
    let _ = std::io::stdout().write_all(reply.to_string().as_bytes());
}

/// Does Claude's last message end on a question for the user? One of its last lines has
/// a « ? » at its end (markdown and quotes after it don't count) or before a space, as in
/// « 1. Quel bouton ? a) … b) … ».
fn asks_question(last: &str) -> bool {
    let lines: Vec<&str> = last.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    lines.iter().rev().take(15).any(|l| {
        l.contains("? ") || l.trim_end_matches(|c: char| "*_`»\"' )".contains(c)).ends_with('?')
    })
}

/// Back to « travail » at once, without waiting for the end of the tool.
fn set_working(paths: &Paths, color: &str) {
    let _ = fs::remove_file(paths.run_file(color, ".question"));
    let state_file = paths.run_file(color, ".etat");
    if read_trim(&state_file).as_deref() != Some("travail") {
        let _ = fs::write(&state_file, "travail\n");
        remember(paths, color, "travail");
        publish_windows(paths);
    }
}

/// The claude process this hook runs under.
fn claude_pid() -> Option<u32> {
    let mut pid = std::process::id();
    for _ in 0..6 {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        pid = stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()?;
        let exe = fs::read_link(format!("/proc/{pid}/exe")).unwrap_or_default();
        if exe.to_string_lossy().contains("/claude/versions/") {
            return Some(pid);
        }
    }
    None
}

/// Letters and digits only: the shell quoting Claude adds around a command doesn't count.
fn bare(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Commands of the Bash tool running under claude (they source a shell snapshot).
fn shell_children(claude: u32) -> Vec<(u32, String)> {
    let mut found = Vec::new();
    let Ok(tasks) = fs::read_dir(format!("/proc/{claude}/task")) else { return found };
    for task in tasks.flatten() {
        let children = fs::read_to_string(task.path().join("children")).unwrap_or_default();
        for pid in children.split_whitespace().filter_map(|p| p.parse::<u32>().ok()) {
            let cmd = fs::read(format!("/proc/{pid}/cmdline")).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            if cmd.contains("/shell-snapshots/") {
                found.push((pid, cmd));
            }
        }
    }
    found
}

/// After « attente »: no hook tells that the permission was given, and PostToolUse only
/// comes at the end of the command. The command showing up under claude means yes.
fn watch_answer(paths: &Paths, args: &[String]) {
    let (Some(claude), Some(command)) = (args.first().and_then(|p| p.parse::<u32>().ok()), args.get(1)) else { return };
    let color = env::var("CLAUDE_FRAME_COLOR").unwrap_or_default();
    let mark = paths.run_file(&color, ".guet");
    if read_trim(&mark).is_some_and(|p| std::path::Path::new(&format!("/proc/{p}")).exists()) {
        return;
    }
    let me = std::process::id().to_string();
    let _ = fs::write(&mark, format!("{me}\n"));
    let key: String = bare(command).chars().take(40).collect();
    let before: Vec<u32> = shell_children(claude).into_iter().map(|(p, _)| p).collect();
    let state_file = paths.run_file(&color, ".etat");
    let end = Instant::now() + Duration::from_secs(1800);
    while Instant::now() < end && std::path::Path::new(&format!("/proc/{claude}")).exists() {
        thread::sleep(Duration::from_millis(150));
        if read_trim(&state_file).as_deref() != Some("attente") {
            break;
        }
        if shell_children(claude).iter().any(|(p, cmd)| !before.contains(p) && (key.is_empty() || bare(cmd).contains(&key))) {
            set_working(paths, &color);
            break;
        }
    }
    if read_trim(&mark).as_deref() == Some(me.as_str()) {
        let _ = fs::remove_file(&mark);
    }
}

/// For the panel widget: returns as soon as the list of windows changes (2 min at most).
fn wait_windows(paths: &Paths) {
    if let Some(w) = DirWatch::new(&paths.run, "fenetres.json") {
        w.wait(Duration::from_secs(120));
    } else {
        thread::sleep(Duration::from_secs(3));
    }
}

fn start_watch(color: &str, command: &str) {
    let (Some(claude), Ok(me)) = (claude_pid(), env::current_exe()) else { return };
    let command: String = command.chars().take(2000).collect();
    let _ = detach(Command::new(me).args(["--guetter", &claude.to_string(), &command]).env("CLAUDE_FRAME_COLOR", color)).spawn();
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let paths = Paths::new();
    if args.first().is_some_and(|a| a == "--notifier") {
        return notifier(&paths, &args[1..]);
    }
    if args.first().is_some_and(|a| a == "--ligne") {
        return model_line(&paths);
    }
    if args.first().is_some_and(|a| a == "--guetter") {
        return watch_answer(&paths, &args[1..]);
    }
    if args.first().is_some_and(|a| a == "--attendre") {
        return wait_windows(&paths);
    }
    let state = args.first().map(String::as_str).unwrap_or("");
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let color = env::var("CLAUDE_FRAME_COLOR").unwrap_or_default();
    if color.is_empty() {
        return;
    }
    let state_file = paths.run_file(&color, ".etat");
    let question_file = paths.run_file(&color, ".question");
    if state == "travail" {
        if input.contains("UserPromptSubmit") {
            title_soon(&paths, &input);
            if input.contains("[Image : ") {
                show_images(&paths, &input);
            }
        }
        return set_working(&paths, &color);
    }

    let data: Value = serde_json::from_str(&input).unwrap_or(Value::Null);
    let msg = data["message"].as_str().unwrap_or("");
    // the permission prompt is on screen: the panel at once, the notification comes from
    // the Notification hook 6 s later, and only if it is still unanswered
    if data["hook_event_name"] == "PermissionRequest" {
        let _ = fs::write(&state_file, "attente\n");
        let _ = fs::remove_file(&question_file);
        publish_windows(&paths);
        remember(&paths, &color, "attente");
        start_watch(&color, data["tool_input"]["command"].as_str().unwrap_or(""));
        return;
    }
    // « Claude is waiting for your input » (idle) is already covered by « fini »
    if state == "attente" && !msg.contains("ermission") {
        return;
    }
    if state == "attente" {
        start_watch(&color, "");
    }
    let _ = fs::write(&state_file, format!("{state}\n"));
    // a window that finished on a question keeps its tile in the panel
    if state == "fini" && asks_question(data["last_assistant_message"].as_str().unwrap_or("")) {
        let _ = fs::write(&question_file, "1\n");
    } else {
        let _ = fs::remove_file(&question_file);
    }
    publish_windows(&paths);
    remember(&paths, &color, state);
    remember_place(&paths, &color);

    let name = read_trim(paths.run_file(&color, ".titre")).filter(|t| !t.is_empty());
    let name = name.as_deref().unwrap_or("Claude Code");
    let done = state == "fini";
    let (title, body) = if done {
        let last = data["last_assistant_message"].as_str().unwrap_or("");
        let body: String = last.split('\n').filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
        let body: String = body.trim().chars().take(180).collect();
        (format!("✓ {name}"), if body.is_empty() { "Claude a terminé.".into() } else { body })
    } else {
        let body = match msg.strip_prefix("Claude needs your permission to use") {
            Some(rest) => format!("Claude attend ton accord pour utiliser{rest}"),
            None => msg.to_string(),
        };
        (format!("❗ {name}"), body)
    };

    let konsole = env::var("CLAUDE_KONSOLE_PID").unwrap_or_default();
    // checked before focus: while locked, the window still counts as active
    let away = away();
    if away {
        push(&paths, &title, &body, done);
    } else if focused(&konsole) {
        return;
    }
    if !away && !do_not_disturb() && !asleep(&paths) {
        chime(&paths, done);
    }
    if let Ok(me) = env::current_exe() {
        let _ = detach(Command::new(me).args(["--notifier", &title, &body, &konsole])).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::asks_question;

    #[test]
    fn questions_at_the_end() {
        assert!(asks_question("C'est installé.\n\n**Questions :**\n1. Quel bouton ? a) 4 points (**reco**), b) 3 points."));
        assert!(asks_question("Tout marche.\n\nTu veux que je le pousse ?"));
        assert!(asks_question("Fait.\n\nOn garde le gris ?**"));
        assert!(!asks_question("C'est fait et poussé (`0177dcd`).\n\nRien d'autre à faire."));
        assert!(!asks_question("Le site https://exemple.fr/page?id=3 répond.\n\nC'est bon."));
        assert!(!asks_question(""));
    }

    #[test]
    fn size_of_the_conversation() {
        use super::size_line;
        let home = std::env::temp_dir().join(format!("claude-hook-relais-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".config/claude-launcher")).unwrap();
        std::fs::write(home.join(".config/claude-launcher/relais-long"), "# essai\nSite\n").unwrap();
        unsafe { std::env::set_var("HOME", &home) };
        assert!(size_line(400_000, "Site : Algo CC3", 0).contains("400k / 730k"));
        let grey = size_line(120_400, "Compteur Claude", 0);
        assert!(grey.contains("130;130;140m120k / 365k  ▰▰▰▱▱▱▱▱▱▱"));
        assert!(size_line(280_000, "Coordination", 0).contains("232;184;48m280k / 300k  ▰▰▰▰▰▰▰▰▰▱\x1b"));
        assert!(size_line(312_000, "Coordination", 0).contains("240;90;90m312k / 300k  ▰▰▰▰▰▰▰▰▰▰  relais"));
        assert!(size_line(312_000, "Révision", 40).starts_with(&format!("\x1b[0m{}\x1b", " ".repeat(40 - 23 - 4))));
    }

    #[test]
    fn usage_for_the_widget() {
        use serde_json::{Value, json};
        let file = std::env::temp_dir().join(format!("claude-hook-usage-{}/fenetres.json", std::process::id()));
        let read = || serde_json::from_slice::<Value>(&std::fs::read(&file).unwrap()).unwrap();
        let limits = |u: f64, r: i64| json!({"five_hour": {"used_percentage": u, "resets_at": r}, "seven_day": {"used_percentage": 36.2, "resets_at": 900_000}});
        super::note_usage(&Value::Null, &file, 1000);
        assert!(!file.exists());
        super::note_usage(&limits(12.4, 20_000), &file, 1000);
        assert_eq!(read(), json!({"t": 1000, "five_hour": {"u": 12.0, "r": 20_000}, "seven_day": {"u": 36.0, "r": 900_000}}));
        // same numbers: the time is confirmed once a minute, not at each status line
        super::note_usage(&limits(12.0, 20_000), &file, 1030);
        assert_eq!(read()["t"], json!(1000));
        super::note_usage(&limits(12.0, 20_000), &file, 1070);
        assert_eq!(read()["t"], json!(1070));
        super::note_usage(&limits(14.0, 20_001), &file, 1080);
        assert_eq!(read()["five_hour"], json!({"u": 14.0, "r": 20_001}));
        // an idle window still showing less, or an earlier period: nothing is written
        super::note_usage(&limits(9.0, 20_000), &file, 1200);
        super::note_usage(&limits(80.0, 2_000), &file, 1300);
        assert_eq!((read()["t"].clone(), read()["five_hour"]["u"].clone()), (json!(1080), json!(14.0)));
        // the next period starts lower
        super::note_usage(&limits(1.0, 38_000), &file, 20_100);
        assert_eq!(read()["five_hour"], json!({"u": 1.0, "r": 38_000}));
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
}
