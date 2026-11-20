//! Raises the window of a process: claude-focus PID
//!   claude-focus --place PID          prints where that window is (JSON)
//!   claude-focus --placer PID JSON    puts it there
//!   claude-focus --publier            rewrites the window list read by the panel widget
//!   claude-focus --brouillon PID      prints what is typed in that window's input box
//! and the right-click menu of a tile in the panel (PID = its Konsole):
//!   --renommer PID · --epingler PID · --bureau PID N · --dossier PID · --nouvelle PID
//! and the box at the right of a window's bar (Konsole plugin coche): --cocher PID

use claude_launcher::{
    Paths, detach, focus, index, input_box, konsole_screen, log_line, menu, publish_windows, read_trim, restore_place,
    send_to_desktop, toggle_check, window_by_pid, window_of, window_place,
};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn session_of(paths: &Paths, pid: Option<u32>) -> Option<(String, String)> {
    let (color, session) = window_by_pid(paths, pid?)?;
    Some((color, session?))
}

/// A small dialog with the current title already written in it.
fn rename(paths: &Paths, pid: Option<u32>) -> bool {
    let Some((color, id)) = session_of(paths, pid) else { return false };
    let current = read_trim(paths.run_file(&color, ".titre")).unwrap_or_default();
    let Ok(out) = Command::new("kdialog")
        .args(["--title", "Renommer la conversation", "--inputbox", "Nouveau nom :", &current])
        .output()
    else {
        return false;
    };
    let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || name.is_empty() || name == current {
        return false;
    }
    // the window's launcher sees the new title in the conversation file within 3 s
    let done = index::rename(paths, &id, &name, true);
    log_line(paths, &format!("barre : {id} renommée {name:?} ({})", if done { "fait" } else { "échec" }));
    done
}

/// The folder Claude runs in: its launcher, Konsole's child, moved there before starting it.
fn folder(pid: Option<u32>) -> Option<PathBuf> {
    let pid = pid?;
    let tasks = fs::read_dir(format!("/proc/{pid}/task")).ok()?;
    let children: Vec<String> = tasks
        .flatten()
        .filter_map(|t| fs::read_to_string(t.path().join("children")).ok())
        .flat_map(|c| c.split_whitespace().map(str::to_string).collect::<Vec<_>>())
        .collect();
    children
        .iter()
        .find(|c| fs::read_to_string(format!("/proc/{c}/comm")).is_ok_and(|n| n.trim() == "claude-launcher"))
        .and_then(|c| fs::read_link(format!("/proc/{c}/cwd")).ok())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let paths = Paths::new();
    let arg = |i: usize| args.get(i).map(String::as_str).unwrap_or("");
    let pid = |i: usize| arg(i).parse::<u32>().ok();
    let ok = match arg(0) {
        "--place" => match pid(1).and_then(window_of).and_then(|w| window_place(&w)) {
            Some(place) => {
                println!("{place}");
                true
            }
            None => false,
        },
        "--placer" => match (pid(1), serde_json::from_str(arg(2))) {
            (Some(p), Ok(place)) => restore_place(&paths, p, &place),
            _ => false,
        },
        "--brouillon" => {
            let bus = dbus::blocking::Connection::new_session().ok();
            match bus.zip(pid(1)).and_then(|(b, p)| konsole_screen(&b, p)).and_then(|s| input_box(&s)) {
                Some(text) => {
                    println!("{text}");
                    true
                }
                None => false,
            }
        }
        "--publier" => {
            publish_windows(&paths);
            true
        }
        "--renommer" => rename(&paths, pid(1)),
        "--epingler" => match session_of(&paths, pid(1)) {
            Some((_, id)) => {
                menu::toggle_pin(&paths, &id);
                true
            }
            None => false,
        },
        "--cocher" => match pid(1).and_then(|p| window_by_pid(&paths, p)) {
            Some((color, Some(id))) => {
                toggle_check(&paths, &color, &id);
                true
            }
            _ => false,
        },
        "--bureau" => match (pid(1), arg(2).parse::<usize>()) {
            (Some(p), Ok(n)) => send_to_desktop(&paths, p, n),
            _ => false,
        },
        "--dossier" => match folder(pid(1)) {
            Some(dir) => detach(Command::new("dolphin").arg(dir)).spawn().is_ok(),
            None => false,
        },
        "--nouvelle" => match folder(pid(1)) {
            Some(dir) => detach(Command::new(paths.bin.join("claude-window")).arg("--dossier").arg(dir)).spawn().is_ok(),
            None => false,
        },
        _ => focus(&paths, arg(0)),
    };
    std::process::exit(if ok { 0 } else { 1 });
}
