//! Editor behind Claude's Ctrl+G: the message opens in Kate and, while it is open, any image
//! copied to the clipboard is saved in ~/claude/images and replaced in the clipboard by the
//! text « [Image : ~/claude/images/…] », so a plain Ctrl+V in Kate pastes it. When the
//! message is sent, claude-hook asks Claude to open those files.
//!   claude-editeur FILE               what Claude Code runs (EDITOR)
//!   claude-editeur --presse-papiers   run by `wl-paste --watch` on every clipboard change

use claude_launcher::{Paths, local_tm, now};
use std::env;
use std::fs;
use std::io::Read;
use std::process::{Command, Stdio, exit};

fn output(cmd: &str, args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then_some(out.stdout)
}

/// An image alone in the clipboard (a screenshot, « copy image »): not a copied file or
/// text that happens to come with a picture.
fn clipboard_image() -> Option<String> {
    let types = String::from_utf8(output("wl-paste", &["--list-types"])?).ok()?;
    if types.lines().any(|t| t.starts_with("text/")) {
        return None;
    }
    let images: Vec<&str> = types.lines().filter(|t| t.starts_with("image/")).collect();
    images.iter().find(|t| **t == "image/png").or(images.first()).map(|t| t.to_string())
}

fn convert_clipboard(paths: &Paths) {
    let Some(kind) = clipboard_image() else { return };
    let Some(data) = output("wl-paste", &["--type", &kind]).filter(|d| !d.is_empty()) else { return };
    let ext = match kind.trim_start_matches("image/") {
        "jpeg" => "jpg",
        "svg+xml" => "svg",
        other => other,
    };
    let dir = paths.home.join("claude/images");
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let t = local_tm(now());
    let stamp = format!(
        "{:04}-{:02}-{:02}-{:02}{:02}{:02}",
        t.tm_year + 1900,
        t.tm_mon + 1,
        t.tm_mday,
        t.tm_hour,
        t.tm_min,
        t.tm_sec
    );
    let mut name = format!("{stamp}.{ext}");
    let mut n = 2;
    while dir.join(&name).exists() {
        name = format!("{stamp}-{n}.{ext}");
        n += 1;
    }
    if fs::write(dir.join(&name), data).is_err() {
        return;
    }
    let mark = format!("[Image : ~/claude/images/{name}]");
    let _ = Command::new("wl-copy").arg(mark).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let paths = Paths::new();
    if args.first().is_some_and(|a| a == "--presse-papiers") {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        return convert_clipboard(&paths);
    }
    // the watcher also runs once at start: an image copied before Ctrl+G works too
    let watcher = env::current_exe().ok().and_then(|me| {
        Command::new("wl-paste")
            .arg("--watch")
            .arg(me)
            .arg("--presse-papiers")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    });
    let status = Command::new("kate").arg("-b").args(&args).status();
    if let Some(mut w) = watcher {
        let _ = w.kill();
        let _ = w.wait();
    }
    exit(status.ok().and_then(|s| s.code()).unwrap_or(1));
}
