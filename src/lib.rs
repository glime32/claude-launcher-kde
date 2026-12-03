pub mod index;
pub mod menu;
pub mod titles;

use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const NEW_ID: &str = "__new__";
pub const GREY: &str = "\x1b[38;5;245m";
pub const BOLD: &str = "\x1b[1m";
pub const RESET: &str = "\x1b[0m";

pub struct Paths {
    pub home: PathBuf,
    pub projects: PathBuf,
    pub cache: PathBuf,
    pub index: PathBuf,
    pub pins: PathBuf,
    /// conversations marked ☑ with the box at the right of their window's bar
    pub checks: PathBuf,
    pub color_map: PathBuf,
    pub log: PathBuf,
    pub windows: PathBuf,
    pub titles: PathBuf,
    pub run: PathBuf,
    pub conf: PathBuf,
    pub palette: PathBuf,
    pub bin: PathBuf,
    pub icons: PathBuf,
}

pub fn var_dir(name: &str) -> Option<PathBuf> {
    env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

impl Paths {
    pub fn new() -> Paths {
        let home = var_dir("HOME").unwrap_or_else(|| PathBuf::from("/"));
        let cache = var_dir("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache"));
        let state = var_dir("XDG_STATE_HOME").unwrap_or_else(|| home.join(".local/state"));
        let run = var_dir("XDG_RUNTIME_DIR").unwrap_or_else(|| PathBuf::from("/tmp"));
        let conf = home.join(".config/claude-window");
        Paths {
            projects: home.join(".claude/projects"),
            index: cache.join("claude-launcher/index"),
            cache: cache.join("claude-launcher"),
            pins: state.join("claude-window/epingles.json"),
            checks: state.join("claude-window/coches.json"),
            color_map: state.join("claude-window/couleurs-conversations.json"),
            log: state.join("claude-launcher.log"),
            windows: state.join("claude-window/fenetres"),
            titles: state.join("claude-window/titres"),
            run: run.join("claude-couleurs"),
            palette: conf.join("couleurs"),
            bin: home.join(".local/bin"),
            icons: home.join(".local/share/icons"),
            conf,
            home,
        }
    }

    /// `$XDG_RUNTIME_DIR/claude-couleurs/<color><ext>`: pid, .session, .titre, .etat
    pub fn run_file(&self, color: &str, ext: &str) -> PathBuf {
        self.run.join(format!("{color}{ext}"))
    }
}

impl Default for Paths {
    fn default() -> Self {
        Paths::new()
    }
}

pub type Rgb = (u8, u8, u8);
pub const WHITE: Rgb = (255, 255, 255);
pub const BLACK: Rgb = (0, 0, 0);

pub fn fg(c: Rgb) -> String {
    format!("\x1b[38;2;{};{};{}m", c.0, c.1, c.2)
}

pub fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

pub fn mix(c: Rgb, other: Rgb, t: f64) -> Rgb {
    let m = |a: u8, b: u8| (a as f64 * (1.0 - t) + b as f64 * t).round_ties_even() as u8;
    (m(c.0, other.0), m(c.1, other.1), m(c.2, other.2))
}

pub fn parse_rgb(s: &str) -> Option<Rgb> {
    let mut it = s.split(',').map(|v| v.trim().parse::<u8>());
    Some((it.next()?.ok()?, it.next()?.ok()?, it.next()?.ok()?))
}

/// Windows opened once the colors are all taken have no color of their own: they are
/// named contour-1, contour-2… (after the colors in the palette file), with a dashed frame
/// and their number.
pub const CONTOUR: &str = "contour-";

pub fn contour_number(name: &str) -> Option<u32> {
    name.strip_prefix(CONTOUR)?.parse().ok().filter(|n| *n > 0)
}

/// The coordination window has its own color, handed out to nobody else; rouge and
/// framboise look too much like it, so no new window gets them either (user's choice, 24/11).
pub const COORDINATION: &str = "coordination";
const LOOKALIKES: [&str; 2] = ["rouge", "framboise"];

/// A window given this title takes the coordination color.
pub fn is_coordination(title: &str) -> bool {
    title.trim() == "Coordination"
}

/// Colors never given to an ordinary window.
pub fn reserved(color: &str) -> bool {
    color == COORDINATION || LOOKALIKES.contains(&color)
}

/// Color of the current window, set by claude-window (violet outside of one).
pub fn frame_rgb() -> Rgb {
    env::var("CLAUDE_FRAME_RGB").ok().and_then(|s| parse_rgb(&s)).unwrap_or((139, 92, 246))
}

pub fn read_trim(path: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

pub fn palette(paths: &Paths) -> Vec<(String, Rgb)> {
    let text = fs::read_to_string(&paths.palette).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            Some((it.next()?.to_string(), parse_rgb(it.next()?)?))
        })
        .collect()
}

fn cmdline(pid: &str) -> Option<String> {
    if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let raw = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    Some(String::from_utf8_lossy(&raw).replace('\0', " "))
}

pub struct Window {
    pub color: String,
    pub rgb: Rgb,
    pub state: String,
    pub pid: String,
}

/// Conversations shown in an open Claude window, by session id.
pub fn open_windows(paths: &Paths) -> HashMap<String, Window> {
    let mut out = HashMap::new();
    for (color, rgb) in palette(paths) {
        let Some(pid) = read_trim(paths.run_file(&color, "")) else { continue };
        if !cmdline(&pid).is_some_and(|c| c.contains(&format!("claude-code-{color} "))) {
            continue;
        }
        let Some(session) = read_trim(paths.run_file(&color, ".session")) else { continue };
        let state = read_trim(paths.run_file(&color, ".etat")).unwrap_or_default();
        out.insert(session, Window { color, rgb, state, pid });
    }
    out
}

pub fn checked(paths: &Paths) -> Vec<String> {
    fs::read(&paths.checks).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// `$RUN/<color>.coche` exists while the window's conversation is checked: the Konsole
/// plugin draws ☑ instead of ☐ in the bar.
pub fn show_check(paths: &Paths, color: &str, session: &str) {
    let file = paths.run_file(color, ".coche");
    if checked(paths).iter().any(|s| s == session) {
        let _ = fs::write(file, "");
    } else {
        let _ = fs::remove_file(file);
    }
}

/// Checks or unchecks the conversation of a window, kept after it closes.
pub fn toggle_check(paths: &Paths, color: &str, session: &str) {
    let mut list = checked(paths);
    match list.iter().position(|s| s == session) {
        Some(i) => {
            list.remove(i);
        }
        None => list.push(session.to_string()),
    }
    if let Some(dir) = paths.checks.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let tmp = paths.checks.with_extension("tmp");
    if fs::write(&tmp, serde_json::to_vec(&list).unwrap_or_default()).is_ok() {
        let _ = fs::rename(&tmp, &paths.checks);
    }
    show_check(paths, color, session);
    publish_windows(paths);
}

/// Color and conversation (none while its menu is shown) of the Claude window whose
/// Konsole is `pid`.
pub fn window_by_pid(paths: &Paths, pid: u32) -> Option<(String, Option<String>)> {
    palette(paths).into_iter().map(|(color, _)| color).find_map(|color| {
        let mine = read_trim(paths.run_file(&color, "")).and_then(|p| p.parse::<u32>().ok()) == Some(pid);
        let session = read_trim(paths.run_file(&color, ".session")).filter(|s| !s.is_empty());
        mine.then_some((color, session))
    })
}

/// Is this color used by a window (or by a claude-window still starting one)?
pub fn color_taken(paths: &Paths, color: &str) -> bool {
    if let Some(cmd) = read_trim(paths.run_file(color, "")).and_then(|pid| cmdline(&pid))
        && (cmd.contains("claude-window") || cmd.contains(&format!("claude-code-{color} ")))
    {
        return true;
    }
    // windows opened before reservations existed
    let wanted = format!("--desktopfile claude-code-{color} ");
    let me = std::process::id().to_string();
    fs::read_dir("/proc").into_iter().flatten().flatten().any(|e| {
        let name = e.file_name();
        let name = name.to_string_lossy();
        name != me && cmdline(&name).is_some_and(|c| c.contains(&wanted))
    })
}

/// Every open Claude window in one small file, read by the panel widget every 3 s:
/// $XDG_RUNTIME_DIR/claude-couleurs/fenetres.json. Rewritten by the launchers and the hook
/// whenever a window opens, closes, or changes title or state.
pub fn publish_windows(paths: &Paths) {
    let mut list = Vec::new();
    let (pinned, ticked) = (menu::pins(paths), checked(paths));
    for (color, rgb) in palette(paths) {
        let Some(pid) = read_trim(paths.run_file(&color, "")) else { continue };
        if !cmdline(&pid).is_some_and(|c| c.contains(&format!("claude-code-{color} "))) {
            continue;
        }
        let title = read_trim(paths.run_file(&color, ".titre")).filter(|t| !t.is_empty());
        let session = read_trim(paths.run_file(&color, ".session")).unwrap_or_default();
        list.push(json!({
            "couleur": color,
            "hex": hex(rgb),
            "pid": pid,
            "titre": title.unwrap_or_else(|| "Claude Code".into()),
            "etat": read_trim(paths.run_file(&color, ".etat")).unwrap_or_default(),
            "icone": paths.icons.join(format!("claude-code-{color}-tuile.png")),
            "epingle": !session.is_empty() && pinned.contains(&session),
            "coche": !session.is_empty() && ticked.contains(&session),
            "question": paths.run_file(&color, ".question").exists(),
            "session": session,
        }));
    }
    let text = Value::Array(list).to_string();
    let path = paths.run.join("fenetres.json");
    if fs::read_to_string(&path).is_ok_and(|old| old == text) {
        return;
    }
    let tmp = paths.run.join(format!(".fenetres.{}.tmp", std::process::id()));
    if fs::write(&tmp, &text).is_ok() {
        let _ = fs::rename(&tmp, &path);
    }
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub fn local_tm(t: i64) -> libc::tm {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    tm
}

/// Timestamped line in ~/.local/state/claude-launcher.log, trimmed to its last 500 lines past 200 kB.
pub fn log_line(paths: &Paths, msg: &str) {
    if fs::metadata(&paths.log).is_ok_and(|m| m.len() > 200_000)
        && let Ok(text) = fs::read_to_string(&paths.log)
    {
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        let _ = fs::write(&paths.log, lines[lines.len().saturating_sub(500)..].concat());
    }
    let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&paths.log) else { return };
    let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let tm = local_tm(t.as_secs() as i64);
    let _ = writeln!(
        f,
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} [{}] {msg}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
        t.subsec_millis(),
        std::process::id()
    );
}

pub fn short_dir(home: &Path, cwd: &str) -> String {
    if cwd.is_empty() {
        return String::new();
    }
    match Path::new(cwd).strip_prefix(home) {
        Ok(rel) if rel.as_os_str().is_empty() => "~".into(),
        Ok(rel) => format!("~/{}", rel.display()),
        Err(_) => cwd.to_string(),
    }
}

pub fn which(name: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    env::split_paths(&env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|p| fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

/// Own session, no terminal: survives the window closing and never writes into it.
pub fn detach(cmd: &mut Command) -> &mut Command {
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}

/// Runs a short KWin script once.
fn kwin_script(paths: &Paths, name: &str, script: &str) -> bool {
    let _ = fs::create_dir_all(&paths.run);
    let js = paths.run.join(format!("{name}.js"));
    if fs::write(&js, script).is_err() {
        return false;
    }
    let qdbus = |args: &[&str]| {
        let out = Command::new("qdbus6").args(args).stderr(Stdio::null()).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let unload = || qdbus(&["org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting.unloadScript", name]);
    unload();
    let js = js.to_string_lossy();
    let Some(id) = qdbus(&["org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting.loadScript", &js, name]) else {
        return false;
    };
    qdbus(&["org.kde.KWin", &format!("/Scripting/Script{id}"), "org.kde.kwin.Script.run"]);
    sleep(Duration::from_millis(300));
    unload();
    true
}

/// Raises and unminimizes the window of process `pid`.
pub fn focus(paths: &Paths, pid: &str) -> bool {
    let Ok(pid) = pid.trim().parse::<u32>() else { return false };
    let script = format!(
        "for (const w of workspace.windowList()) if (w.pid === {pid}) {{ w.minimized = false; workspace.activeWindow = w; }}\n"
    );
    kwin_script(paths, &format!("claude-activer-{pid}"), &script)
}

/// Sends the window of process `pid` to desktop number `n` (from 1); you stay where you are.
pub fn send_to_desktop(paths: &Paths, pid: u32, n: usize) -> bool {
    if n == 0 {
        return false;
    }
    let script = format!(
        "const d = workspace.desktops[{}];\nif (d) for (const w of workspace.windowList()) if (w.pid === {pid}) w.desktops = [d];\n",
        n - 1
    );
    kwin_script(paths, &format!("claude-bureau-{pid}"), &script)
}

fn busctl(args: &[&str]) -> Option<Value> {
    let out = Command::new("busctl").args(["--user", "--json=short", "call"]).args(args).stderr(Stdio::null()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}

fn window_info(uuid: &str) -> Option<Map<String, Value>> {
    let reply = busctl(&["org.kde.KWin", "/KWin", "org.kde.KWin", "getWindowInfo", "s", uuid])?;
    let info = reply["data"][0].as_object()?;
    (!info.is_empty()).then(|| info.iter().map(|(k, v)| (k.clone(), v["data"].clone())).collect())
}

/// KWin id of the window of process `pid` (a Konsole: its title ends with « Konsole »).
pub fn window_of(pid: u32) -> Option<String> {
    let reply = busctl(&["org.kde.KWin", "/WindowsRunner", "org.kde.krunner1", "Match", "s", "Konsole"])?;
    reply["data"][0]
        .as_array()?
        .iter()
        .filter_map(|m| m[0].as_str()?.split_once('_').map(|(_, uuid)| uuid.to_string()))
        .find(|uuid| window_info(uuid).is_some_and(|i| i.get("pid").and_then(Value::as_u64) == Some(pid as u64)))
}

/// Position, size, maximized / full screen and desktops (empty: all of them) of a window.
pub fn window_place(uuid: &str) -> Option<Value> {
    let info = window_info(uuid)?;
    let flag = |k: &str| info.get(k).is_some_and(|v| v.as_bool() == Some(true) || v.as_i64().is_some_and(|n| n != 0));
    Some(json!({
        "x": info.get("x")?, "y": info.get("y")?, "w": info.get("width")?, "h": info.get("height")?,
        "maxh": flag("maximizeHorizontal"), "maxv": flag("maximizeVertical"), "full": flag("fullscreen"),
        "desktops": info.get("desktops").cloned().unwrap_or(json!([])),
    }))
}

fn same(a: &Value, b: &Value, keys: &[&str]) -> bool {
    keys.iter().all(|k| match (a[*k].as_f64(), b[*k].as_f64()) {
        (Some(p), Some(q)) => (p - q).abs() < 1.0,
        _ => false,
    })
}

/// Same position and size, to the pixel.
pub fn same_spot(a: &Value, b: &Value) -> bool {
    same(a, b, &["x", "y", "w", "h"])
}

/// Same position (Konsole may round the size its own way).
pub fn same_position(a: &Value, b: &Value) -> bool {
    same(a, b, &["x", "y"])
}

fn kwin_spot_file(paths: &Paths, color: &str) -> PathBuf {
    paths.run_file(color, ".place-kwin")
}

/// Where KWin put a reopened window by itself (centered, or cascaded over the others
/// reopened at the same time). Kept for the Konsole `konsole` only.
pub fn note_kwin_spot(paths: &Paths, color: &str, konsole: u32, place: &Value) {
    let _ = fs::write(kwin_spot_file(paths, color), format!("{konsole}\n{place}"));
}

/// True when `place` is that spot: the window was not put back, or KWin sent it back
/// there. Never its place, so never recorded.
pub fn placed_by_kwin(paths: &Paths, color: &str, place: &Value) -> bool {
    let Ok(text) = fs::read_to_string(kwin_spot_file(paths, color)) else { return false };
    let Some((pid, spot)) = text.split_once('\n') else { return false };
    read_trim(paths.run_file(color, "")).as_deref() == Some(pid)
        && serde_json::from_str::<Value>(spot).is_ok_and(|spot| same_spot(&spot, place))
}

/// Moves the window of process `pid` to the first free quarter of the desktop shown (top
/// left, top right, bottom left, bottom right): one that no other Claude window covers by
/// half. None free: it stays where it is.
pub fn to_free_quarter(paths: &Paths, pid: u32) -> bool {
    let script = format!(
        "const ici = workspace.currentDesktop;
for (const w of workspace.windowList()) if (w.pid === {pid}) {{
    const a = workspace.clientArea(KWin.MaximizeArea, w);
    const lw = Math.round(a.width / 2), th = Math.round(a.height / 2);
    const quarts = [
        {{x: a.x, y: a.y, width: lw, height: th}},
        {{x: a.x + lw, y: a.y, width: a.width - lw, height: th}},
        {{x: a.x, y: a.y + th, width: lw, height: a.height - th}},
        {{x: a.x + lw, y: a.y + th, width: a.width - lw, height: a.height - th}},
    ];
    const autres = workspace.windowList().filter(o => o.pid !== {pid} && !o.minimized
        && String(o.resourceClass).startsWith(\"claude-code-\")
        && (o.onAllDesktops || o.desktops.some(d => d.id === ici.id)));
    const couvre = (o, q) => {{
        const g = o.frameGeometry;
        const l = Math.min(g.x + g.width, q.x + q.width) - Math.max(g.x, q.x);
        const h = Math.min(g.y + g.height, q.y + q.height) - Math.max(g.y, q.y);
        return l > 0 && h > 0 && l * h > q.width * q.height / 2;
    }};
    const libre = quarts.find(q => !autres.some(o => couvre(o, q)));
    if (libre) {{ w.setMaximize(false, false); w.frameGeometry = libre; }}
}}
"
    );
    kwin_script(paths, &format!("claude-quart-{pid}"), &script)
}

/// Puts the window of process `pid` back where `place` says.
pub fn restore_place(paths: &Paths, pid: u32, place: &Value) -> bool {
    let num = |k: &str| place[k].as_f64().unwrap_or(0.0);
    let flag = |k: &str| place[k].as_bool().unwrap_or(false);
    let script = format!(
        "for (const w of workspace.windowList()) if (w.pid === {pid}) {{
    const ids = {desktops};
    if (ids.length === 0) w.onAllDesktops = true;
    else {{ const ds = workspace.desktops.filter(d => ids.includes(d.id)); if (ds.length) w.desktops = ds; }}
    w.setMaximize(false, false);
    w.frameGeometry = {{x: {x}, y: {y}, width: {w}, height: {h}}};
    if ({maxv} || {maxh}) w.setMaximize({maxv}, {maxh});
    if ({full}) w.fullScreen = true;
}}
",
        desktops = if place["desktops"].is_array() { place["desktops"].to_string() } else { "[]".into() },
        x = num("x"),
        y = num("y"),
        w = num("w"),
        h = num("h"),
        maxv = flag("maxv"),
        maxh = flag("maxh"),
        full = flag("full"),
    );
    kwin_script(paths, &format!("claude-placer-{pid}"), &script)
}

/// Open windows are also kept on disk, to reopen them after a crash or a shutdown:
/// ~/.local/state/claude-window/fenetres/<color> holds the session, Claude's state and
/// where the window was. Synced, since a crash is exactly when it matters.
pub struct Recorded {
    pub color: String,
    pub session: String,
    pub state: String,
    pub place: Option<Value>,
    pub draft: Option<String>,
}

/// The hook and the launcher both write these files: read, change and write under a lock.
fn update_record(paths: &Paths, color: &str, change: impl FnOnce(&mut Vec<String>) -> bool) {
    let path = paths.windows.join(color);
    let tmp = paths.windows.join(format!(".{color}.tmp"));
    let written = (|| -> io::Result<()> {
        fs::create_dir_all(&paths.windows)?;
        let lock = File::create(paths.windows.join(".verrou"))?;
        lock.lock()?;
        let mut lines: Vec<String> = fs::read_to_string(&path).unwrap_or_default().lines().map(str::to_string).collect();
        lines.resize(3, String::new());
        if !change(&mut lines) {
            return Ok(());
        }
        let mut f = File::create(&tmp)?;
        f.write_all(format!("{}\n", lines.join("\n")).as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, &path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

pub fn record_window(paths: &Paths, color: &str, session: &str, state: &str) {
    update_record(paths, color, |lines| {
        if lines[0] != session {
            lines[2].clear(); // another conversation: its place is not known yet
        }
        lines[0] = session.to_string();
        lines[1] = state.to_string();
        true
    });
}

/// Claude's state, from the hook. Only for a window already recorded: one closing at the
/// same moment must not come back to life.
pub fn record_state(paths: &Paths, color: &str, state: &str) {
    update_record(paths, color, |lines| {
        let changed = !lines[0].is_empty() && lines[1] != state;
        if changed {
            lines[1] = state.to_string();
        }
        changed
    });
}

pub fn record_place(paths: &Paths, color: &str, place: &Value) {
    let place = place.to_string();
    update_record(paths, color, |lines| {
        let changed = !lines[0].is_empty() && lines[2] != place;
        if changed {
            lines[2] = place;
        }
        changed
    });
}

pub fn forget_window(paths: &Paths, color: &str) {
    let lock = File::create(paths.windows.join(".verrou"));
    if let Ok(lock) = &lock {
        let _ = lock.lock();
    }
    let _ = fs::remove_file(paths.windows.join(color));
    let _ = fs::remove_file(draft_file(paths, color));
}

/// Text typed in Claude's input box but not sent yet, read from the screen: the lines
/// between the last two rules of the box, the first one starting with « ❯ ».
pub fn input_box(screen: &str) -> Option<String> {
    let lines: Vec<&str> = screen.lines().collect();
    let is_rule = |l: &&str| {
        let t = l.trim();
        let n = t.chars().filter(|&c| c == '─').count();
        n >= 10 && n * 10 >= t.chars().count() * 6
    };
    let rules: Vec<usize> = (0..lines.len()).filter(|&i| is_rule(&lines[i])).collect();
    let (&bottom, rest) = rules.split_last()?;
    let &top = rest.last()?;
    let body = &lines[top + 1..bottom];
    let first = body.first()?.trim_start().strip_prefix('❯')?.trim();
    // a choice list (« ❯ 1. Yes ») is a question from Claude, not something typed
    if first.split_once(". ").is_some_and(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let parts = std::iter::once(first).chain(body[1..].iter().map(|l| l.trim()));
    Some(parts.filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" "))
}

fn draft_file(paths: &Paths, color: &str) -> PathBuf {
    paths.windows.join("brouillons").join(color)
}

/// Unsent text of a window, kept with its conversation so a reopened window gets it back.
pub fn record_draft(paths: &Paths, color: &str, session: &str, text: &str) {
    let path = draft_file(paths, color);
    if text.is_empty() {
        let _ = fs::remove_file(&path);
        return;
    }
    let tmp = path.with_extension("tmp");
    let written = (|| -> io::Result<()> {
        fs::create_dir_all(path.parent().unwrap_or(&paths.windows))?;
        let mut f = File::create(&tmp)?;
        f.write_all(format!("{session}\n{text}").as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, &path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

pub fn recorded_draft(paths: &Paths, color: &str, session: &str) -> Option<String> {
    let text = fs::read_to_string(draft_file(paths, color)).ok()?;
    let (owner, draft) = text.split_once('\n')?;
    (owner == session && !draft.trim().is_empty()).then(|| draft.to_string())
}

/// What is on the screen of the Konsole window `pid`, asked over D-Bus (allowed, unlike
/// sending text to it).
pub fn konsole_screen(bus: &dbus::blocking::Connection, pid: u32) -> Option<String> {
    let proxy = bus.with_proxy(format!("org.kde.konsole-{pid}"), "/Sessions/1", Duration::from_millis(500));
    let (text,): (String,) = proxy.method_call("org.kde.konsole.Session", "getAllDisplayedText", (true,)).ok()?;
    Some(text)
}

pub fn recorded_windows(paths: &Paths) -> Vec<Recorded> {
    let mut out = Vec::new();
    for entry in fs::read_dir(&paths.windows).into_iter().flatten().flatten() {
        let color = entry.file_name().to_string_lossy().into_owned();
        if color.starts_with('.') {
            continue;
        }
        let text = fs::read_to_string(entry.path()).unwrap_or_default();
        let mut lines = text.lines().map(str::trim);
        let session = lines.next().unwrap_or("").to_string();
        let state = lines.next().unwrap_or("").to_string();
        let place = lines.next().and_then(|l| serde_json::from_str(l).ok());
        if !session.is_empty() {
            let draft = recorded_draft(paths, &color, &session);
            out.push(Recorded { color, session, state, place, draft });
        }
    }
    out.sort_by(|a, b| a.color.cmp(&b.color));
    out
}

#[cfg(test)]
mod tests {
    use super::input_box;

    #[test]
    fn reads_the_input_box() {
        let rule = "─".repeat(40);
        let screen = format!(
            "  - Limites Firebase\n{rule} site sondage ─\n❯ 1 gabriela g pas les 36 prenom sadly \n{rule}\n  ⏵⏵ auto mode on (shift+tab to cycle)\n"
        );
        assert_eq!(input_box(&screen).as_deref(), Some("1 gabriela g pas les 36 prenom sadly"));
        let wrapped = format!("{rule}\n❯ une longue phrase coupée\n  sur deux lignes\n{rule}\n");
        assert_eq!(input_box(&wrapped).as_deref(), Some("une longue phrase coupée sur deux lignes"));
        assert_eq!(input_box(&format!("{rule}\n❯ \n{rule}\n")).as_deref(), Some(""));
        assert_eq!(input_box(&format!("{rule}\n❯ 1. Yes\n  2. No\n{rule}\n")), None);
        assert_eq!(input_box("rien à voir\n"), None);
    }
}

/// Waits for a file of a directory to be written (closed after writing, or renamed into
/// it), without polling. Several windows share the directory: other names are ignored.
pub struct DirWatch {
    fd: std::os::fd::OwnedFd,
    name: Vec<u8>,
}

impl DirWatch {
    pub fn new(dir: &Path, name: &str) -> Option<DirWatch> {
        use std::os::fd::FromRawFd;
        use std::os::unix::ffi::OsStrExt;
        let raw = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if raw < 0 {
            return None;
        }
        let fd = unsafe { std::os::fd::OwnedFd::from_raw_fd(raw) };
        let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
        let mask = libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO;
        (unsafe { libc::inotify_add_watch(raw, path.as_ptr(), mask) } >= 0).then(|| DirWatch { fd, name: name.as_bytes().to_vec() })
    }

    /// True as soon as the file is written, false after `limit`.
    pub fn wait(&self, limit: Duration) -> bool {
        use std::os::fd::AsRawFd;
        let end = std::time::Instant::now() + limit;
        let mut buf = [0u8; 4096];
        loop {
            let left = end.saturating_duration_since(std::time::Instant::now());
            let mut p = libc::pollfd { fd: self.fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            if left.is_zero() || unsafe { libc::poll(&mut p, 1, left.as_millis().max(1) as i32) } <= 0 {
                return false;
            }
            let mut hit = false;
            loop {
                let n = unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
                if n <= 0 {
                    break;
                }
                let mut at = 0;
                while at + 16 <= n as usize {
                    let len = u32::from_ne_bytes(buf[at + 12..at + 16].try_into().unwrap()) as usize;
                    let name = &buf[at + 16..(at + 16 + len).min(n as usize)];
                    hit |= name.split(|&b| b == 0).next() == Some(&self.name[..]);
                    at += 16 + len;
                }
            }
            if hit {
                return true;
            }
        }
    }
}
