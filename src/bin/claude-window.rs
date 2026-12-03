//! Opens a Claude Konsole window in a color no other window uses.
//!
//!   claude-window                  first free color, then the menu
//!   claude-window --libre C        exit 0 if color C is free, 1 if taken
//!   claude-window --couleur C      C if it is free (else the first free one)
//!   claude-window --reprendre ID   open conversation ID directly, without the menu
//!   claude-window --dossier DIR    new conversation in DIR, without the menu (asks its title)
//!   claude-window --reprise        at login: reopen every window a crash or a shutdown closed
//!   claude-window --coordination   the coordination window to the front, or reopened in its color
//!                                  (the « Coordination » conversation started last)
//!   claude-window --derniere-coordination   prints that conversation
//!   claude-window --numeroter-coordinations [--essai]   numbers the older ones (--essai: only shows)
//!
//! The color is reserved in $XDG_RUNTIME_DIR/claude-couleurs/<color> (our pid, which
//! becomes Konsole's through exec).

use claude_launcher::{
    COORDINATION, Paths, color_taken, detach, focus, forget_window, hex, index, is_coordination, log_line, palette,
    read_trim, recorded_windows, reserved, which,
};
use std::env;
use std::fs::{self, File};
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, exit};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Konsole runs from a copy named claude-konsole. KWin names a window after its
/// executable, and the taskbar files every window named "konsole" under Konsole (its
/// .desktop says StartupWMClass=konsole) whatever its app id. Under another name each
/// window gets its own entry, with the icon of claude-code-<color>.desktop.
/// The copy (51 kB) is refreshed whenever Konsole is updated.
fn konsole_binary(paths: &Paths) -> PathBuf {
    let Some(src) = which("konsole").and_then(|p| fs::canonicalize(p).ok()) else {
        return PathBuf::from("konsole");
    };
    let dest = paths.cache.join("claude-konsole");
    let stamp = |p: &Path| fs::metadata(p).ok().map(|m| (m.len(), m.modified().ok()));
    if stamp(&src) != stamp(&dest) && copy_binary(&src, &dest).is_err() {
        return src;
    }
    dest
}

fn copy_binary(src: &Path, dest: &Path) -> io::Result<()> {
    fs::create_dir_all(dest.parent().unwrap_or(Path::new("/")))?;
    let tmp = dest.with_extension("tmp");
    fs::copy(src, &tmp)?;
    File::options().write(true).open(&tmp)?.set_modified(fs::metadata(src)?.modified()?)?;
    fs::rename(&tmp, dest)
}

/// 25 conversations resumed in the same second left every window empty for a long time
/// (OP1a, 2/12): three at a time, the coordination and the busy ones first.
const REPRISE_PAR: usize = 3;
const REPRISE_PAUSE: Duration = Duration::from_secs(4);

fn reopen(paths: &Paths) {
    let Ok(me) = env::current_exe() else { return };
    let mut todo = Vec::new();
    for w in recorded_windows(paths) {
        if color_taken(paths, &w.color) {
            continue; // still open
        }
        if index::session_file(paths, &w.session).is_none() {
            forget_window(paths, &w.color);
            continue; // conversation never started or deleted
        }
        todo.push(w);
    }
    todo.sort_by_key(|w| {
        let state = match w.state.as_str() {
            "travail" => 0,
            "attente" => 1,
            _ => 2,
        };
        (w.color != COORDINATION, state)
    });
    for (i, w) in todo.iter().enumerate() {
        if i > 0 && i % REPRISE_PAR == 0 {
            sleep(REPRISE_PAUSE);
        }
        if color_taken(paths, &w.color) {
            continue; // opened by hand during the pauses
        }
        forget_window(paths, &w.color);
        log_line(paths, &format!("reprise après coupure : {} ({}, {})", w.session, w.color, w.state));
        let mut cmd = Command::new(&me);
        cmd.args(["--couleur", &w.color, "--reprendre", &w.session]).env("CLAUDE_REPRISE_ETAT", &w.state);
        if let Some(place) = &w.place {
            cmd.env("CLAUDE_REPRISE_PLACE", place.to_string());
        }
        if let Some(draft) = &w.draft {
            cmd.env("CLAUDE_REPRISE_BROUILLON", draft);
        }
        let _ = detach(&mut cmd).spawn();
    }
}

/// The coordination hands over to a new conversation now and then: the last one started
/// titled « Coordination » is the right one (the launcher numbers the older ones). Not the
/// last modified: an old one reopened by mistake would become it.
fn latest_coordination(paths: &Paths) -> Option<String> {
    index::all_sessions(paths)
        .into_iter()
        .filter(|s| is_coordination(&s.title))
        .max_by_key(|s| index::started(&s.file))
        .map(|s| s.id)
}

fn main() {
    let paths = Paths::new();
    let _ = fs::create_dir_all(&paths.run);
    let args: Vec<String> = env::args().skip(1).collect();
    let (mut wanted, mut resume, mut folder) = (None, None, None);
    let mut i = 0;
    while i < args.len() {
        let value = args.get(i + 1).cloned();
        match args[i].as_str() {
            "--libre" => exit(if color_taken(&paths, value.as_deref().unwrap_or("")) { 1 } else { 0 }),
            "--couleur" => wanted = value,
            "--reprendre" => resume = value,
            "--dossier" => folder = value,
            "--reprise" => {
                reopen(&paths);
                exit(0);
            }
            "--numeroter-coordinations" => {
                // the one running is the one in the coordination's color, else the last started
                let current = read_trim(paths.run_file(COORDINATION, ".session"))
                    .filter(|_| color_taken(&paths, COORDINATION))
                    .or_else(|| latest_coordination(&paths))
                    .unwrap_or_default();
                if value.as_deref() == Some("--essai") {
                    for (id, now, name) in index::coordination_names(&paths, &current) {
                        println!("{}  {now:?} → {name:?}", &id[..8.min(id.len())]);
                    }
                } else {
                    println!("{} renommées", index::number_coordinations(&paths, &current));
                }
                exit(0);
            }
            "--derniere-coordination" => {
                println!("{}", latest_coordination(&paths).unwrap_or_default());
                exit(0);
            }
            "--coordination" => {
                if color_taken(&paths, COORDINATION) {
                    let pid = read_trim(paths.run_file(COORDINATION, "")).unwrap_or_default();
                    exit(if focus(&paths, &pid) { 0 } else { 1 });
                }
                wanted = Some(COORDINATION.to_string());
                resume = latest_coordination(&paths);
                i += 1;
                continue;
            }
            _ => {
                i += 1;
                continue;
            }
        }
        i += 2;
    }

    let coordination = env::var("CLAUDE_NEW_TITLE").is_ok_and(|t| is_coordination(&t))
        || resume.as_ref().and_then(|id| index::find_session(&paths, id)).is_some_and(|s| is_coordination(&s.title));
    if coordination && !color_taken(&paths, COORDINATION) {
        wanted = Some(COORDINATION.to_string());
    }

    let lock = File::create(paths.run.join(".verrou")).ok();
    if let Some(f) = &lock {
        let deadline = Instant::now() + Duration::from_secs(5);
        while f.try_lock().is_err() && Instant::now() < deadline {
            sleep(Duration::from_millis(50));
        }
    }
    let colors = palette(&paths);
    let free = |name: &String| !color_taken(&paths, name);
    let pick = wanted
        .filter(|w| w == COORDINATION || !reserved(w))
        .and_then(|w| colors.iter().find(|(n, _)| *n == w))
        .filter(|(n, _)| free(n))
        .or_else(|| colors.iter().find(|(n, _)| !reserved(n) && free(n)));
    let Some((name, rgb)) = pick.cloned() else {
        drop(lock);
        let _ = Command::new("notify-send")
            .args(["-a", "Claude Code", "-i"])
            .arg(paths.icons.join("claude-code.png"))
            .arg("Claude Code")
            .arg(format!(
                "Plus aucune place libre ({} fenêtres Claude ouvertes, contours compris). Ferme-en une pour en ouvrir une autre.",
                colors.len()
            ))
            .status();
        exit(1);
    };
    let _ = fs::write(paths.run_file(&name, ""), format!("{}\n", std::process::id()));
    let konsole = konsole_binary(&paths); // under the lock: two windows may start at once
    drop(lock);

    // Konsole settings for these windows only (the launcher restores the original for Claude)
    let orig_dirs = env::var("XDG_CONFIG_DIRS").unwrap_or_default();
    let base_dirs = if orig_dirs.is_empty() { "/etc/xdg" } else { &orig_dirs };
    let defaults = paths.conf.join("defaults");
    let mut cmd = Command::new(&konsole);
    cmd.env("CLAUDE_FRAME_COLOR", &name)
        .env("CLAUDE_FRAME_RGB", format!("{},{},{}", rgb.0, rgb.1, rgb.2))
        .env("CLAUDE_ORIG_XDG_CONFIG_DIRS", &orig_dirs)
        .env("XDG_CONFIG_DIRS", format!("{}:{base_dirs}", defaults.display()));
    match &resume {
        Some(id) => cmd.env("CLAUDE_RESUME_SID", id),
        None => cmd.env_remove("CLAUDE_RESUME_SID"),
    };
    match &folder {
        Some(dir) => cmd.env("CLAUDE_NEW_DIR", dir),
        None => cmd.env_remove("CLAUDE_NEW_DIR"),
    };
    let style = paths.conf.join(format!("style-{name}.qss"));
    let icon = paths.icons.join(format!("claude-code-{name}.png"));
    cmd.arg("--separate")
        .arg(format!("-stylesheet={}", style.display()))
        .args(["--desktopfile", &format!("claude-code-{name}")])
        .args(["--hide-toolbars", "--show-tabbar", "--notransparency"])
        .args(["-p", "ColorScheme=ClaudeOLED"])
        .args(["-p", "TerminalMargin=8"]) // same gap on every side, whatever the window size
        // the tallest lowercase of the fonts compared; its own line height is already ~2 px
        // more than Hack's above and below each line
        .args(["-p", "Font=JetBrains Mono,10.5,-1,5,400,0,0,0,0,0,0,0,0,0,0,1"])
        .args(["-p", "ScrollBarPosition=2", "-p", "UseCustomCursorColor=true"])
        .args(["-p", &format!("CustomCursorColor={}", hex(rgb))])
        .args(["-p", "LocalTabTitleFormat=%w", "-p", "RemoteTabTitleFormat=%w"])
        .args(["-p", "DimWhenInactive=true", "-p", "DimmValue=40"])
        .args(["-p", "KeyBindings=claude"]) // Ctrl+Z undoes, see konsole/claude.keytab
        .args(["-p", &format!("Icon={}", icon.display())])
        .arg("--workdir")
        .arg(&paths.home)
        .arg("-e")
        .arg(paths.bin.join("claude-launcher"));
    let err = cmd.exec();
    eprintln!("claude-window: konsole: {err}");
    exit(1);
}
