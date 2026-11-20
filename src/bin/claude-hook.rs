//! Claude Code hook, in the windows opened from the menu:
//!   claude-hook travail   prompt sent, tool used
//!   claude-hook fini      Claude finished its answer
//!   claude-hook attente   Claude asks for a permission
//! Writes the state shown in the title bar and the panel, and notifies when the window
//! isn't the one you are looking at. Must never print anything: Claude would add it
//! to the conversation.

use claude_launcher::{
    Paths, detach, focus, placed_by_kwin, publish_windows, read_trim, record_place, record_state, titles, window_of, window_place,
};
use serde_json::{Value, json};
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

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
    let payload = json!({ "topic": topic, "title": title, "message": body, "tags": [tag] }).to_string();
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

/// Status line command: prints nothing, only notes « Opus 5.5 · high » for the title bar.
fn model_line(paths: &Paths) {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let color = env::var("CLAUDE_FRAME_COLOR").unwrap_or_default();
    if color.is_empty() {
        return;
    }
    let data: Value = serde_json::from_str(&input).unwrap_or(Value::Null);
    let model = data["model"]["display_name"].as_str().unwrap_or("").trim();
    let effort = data["effort"]["level"].as_str().unwrap_or("").trim();
    let text = match (model.is_empty(), effort.is_empty()) {
        (false, false) => format!("{model} · {effort}"),
        (false, true) => model.to_string(),
        _ => return,
    };
    let file = paths.run_file(&color, ".modele");
    if read_trim(&file).as_deref() != Some(text.as_str()) {
        let _ = fs::write(&file, format!("{text}\n"));
    }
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

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let paths = Paths::new();
    if args.first().is_some_and(|a| a == "--notifier") {
        return notifier(&paths, &args[1..]);
    }
    if args.first().is_some_and(|a| a == "--ligne") {
        return model_line(&paths);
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
        let _ = fs::remove_file(&question_file);
        if input.contains("UserPromptSubmit") {
            title_soon(&paths, &input);
            if input.contains("[Image : ") {
                show_images(&paths, &input);
            }
        }
        if read_trim(&state_file).as_deref() != Some("travail") {
            let _ = fs::write(&state_file, "travail\n");
            remember(&paths, &color, "travail");
            publish_windows(&paths);
        }
        return;
    }

    let data: Value = serde_json::from_str(&input).unwrap_or(Value::Null);
    let msg = data["message"].as_str().unwrap_or("");
    // « Claude is waiting for your input » (idle) is already covered by « fini »
    if state == "attente" && !msg.contains("ermission") {
        return;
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
    if !away && !do_not_disturb() {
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
}
