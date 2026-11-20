//! Short title and subtitle of a conversation, asked to Haiku (see titles.rs).
//!   claude-titre ID [MESSAGE]   one conversation: its first message, or MESSAGE if it has
//!                               none yet (called by claude-hook on the first prompt)
//!   claude-titre --tout         every conversation still without one (started by the menu)

use claude_launcher::{Paths, index, titles};
use std::process::exit;

fn main() {
    unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 19) };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let paths = Paths::new();
    match args.first().map(String::as_str) {
        Some("--tout") => titles::backfill(&paths),
        Some(id) if !id.starts_with('-') => {
            let first = index::find_session(&paths, id).and_then(|s| s.meta.first).filter(|t| !t.trim().is_empty());
            let Some(text) = first.or_else(|| args.get(1).cloned()) else { exit(1) };
            exit(if titles::generate(&paths, id, &text) == Some(true) { 0 } else { 1 });
        }
        _ => {
            eprintln!("usage: claude-titre ID [MESSAGE] | --tout");
            exit(2);
        }
    }
}
