//! Called by fzf: list | search WORDS | preview ID [WORDS] | pin ID | info ID | dirs
//! and, printing fzf actions back: renommer ID | nommer NAME | annuler | supprimer ID | oublier

use claude_launcher::{NEW_ID, Paths, index, log_line, menu, now, open_windows};
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

const RENAMING: &str = "Nouveau nom › ";
/// keys that would leave the rename line half done
const MENU_KEYS: &str = "ctrl-f,ctrl-t,ctrl-e,ctrl-d,ctrl-r";
/// a second Ctrl-D later than this asks again
const CONFIRM_SECS: i64 = 30;

/// fzf action with a free-text argument, between delimiters the text doesn't contain.
fn act(name: &str, text: &str) -> String {
    let pairs = [
        ('(', ')'), ('[', ']'), ('{', '}'), ('<', '>'), ('~', '~'), ('!', '!'), ('@', '@'), ('#', '#'),
        ('%', '%'), ('^', '^'), ('&', '&'), ('*', '*'), (';', ';'), ('/', '/'), ('|', '|'),
    ];
    for (open, close) in pairs {
        if !text.contains(open) && !text.contains(close) {
            return format!("{name}{open}{text}{close}");
        }
    }
    format!("{name}({})", text.replace(['(', ')'], ""))
}

/// What a Ctrl-R or a first Ctrl-D started, one file per menu window.
fn pending_file(paths: &Paths) -> PathBuf {
    let color = env::var("CLAUDE_FRAME_COLOR").ok().filter(|c| !c.is_empty()).unwrap_or_else(|| "sans-couleur".into());
    paths.run_file(&color, ".menu")
}

fn pending(paths: &Paths) -> Vec<String> {
    fs::read_to_string(pending_file(paths)).unwrap_or_default().split('\t').map(str::to_string).collect()
}

fn set_pending(paths: &Paths, fields: &[&str]) {
    let _ = fs::create_dir_all(&paths.run);
    let _ = fs::write(pending_file(paths), fields.join("\t"));
}

fn clear_pending(paths: &Paths) {
    let _ = fs::remove_file(pending_file(paths));
}

fn in_messages() -> bool {
    env::var("FZF_PROMPT").is_ok_and(|p| p.starts_with("Dans"))
}

fn me() -> String {
    env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| "claude-menu".into())
}

fn reload() -> String {
    if in_messages() { format!("reload({} search {{q}})", me()) } else { format!("reload({} list)", me()) }
}

fn start_rename(paths: &Paths, id: &str) -> String {
    let Some(s) = index::find_session(paths, id).filter(|_| id != NEW_ID) else { return String::new() };
    let mode = if in_messages() { "messages" } else { "titres" };
    let query = env::var("FZF_QUERY").unwrap_or_default();
    set_pending(paths, &["renommer", id, mode, &query]);
    let title = if s.title == "(sans titre)" { "" } else { s.title.as_str() };
    format!(
        "unbind(change,{MENU_KEYS})+change-prompt({RENAMING})+disable-search+{}+{}",
        act("change-footer", "Entrée : enregistrer le nouveau nom · Échap : annuler"),
        act("change-query", title)
    )
}

/// Back where Ctrl-R was pressed, on the same conversation.
fn end_rename(paths: &Paths, name: Option<&str>) -> String {
    let p = pending(paths);
    clear_pending(paths);
    if p.first().map(String::as_str) != Some("renommer") || p.len() < 4 {
        return format!("change-prompt(Rechercher › )+enable-search+change-footer()+rebind({MENU_KEYS})+reload({} list)", me());
    }
    let (id, mode, query) = (&p[1], &p[2], &p[3]);
    if let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) {
        let open = open_windows(paths).contains_key(id.as_str());
        let done = index::rename(paths, id, name, open);
        log_line(paths, &format!("menu : {id} renommée {name:?} ({})", if done { "fait" } else { "échec" }));
    }
    let m = me();
    let back = format!("change-footer()+rebind({MENU_KEYS})+{}+track-current", act("change-query", query));
    if mode == "messages" {
        format!("change-prompt(Dans les messages › )+{back}+reload({m} search {{q}})+rebind(change)")
    } else {
        format!("change-prompt(Rechercher › )+enable-search+{back}+reload({m} list)")
    }
}

/// First Ctrl-D asks, a second one on the same conversation puts it in the trash.
fn delete(paths: &Paths, id: &str) -> String {
    let Some(s) = index::find_session(paths, id).filter(|_| id != NEW_ID) else { return String::new() };
    if open_windows(paths).contains_key(id) {
        return act("change-footer", &format!("« {} » est ouverte : ferme d'abord sa fenêtre", s.title));
    }
    let p = pending(paths);
    let armed = p.first().map(String::as_str) == Some("supprimer")
        && p.get(1).map(String::as_str) == Some(id)
        && p.get(2).and_then(|t| t.parse::<i64>().ok()).is_some_and(|t| now() - t <= CONFIRM_SECS);
    if !armed {
        set_pending(paths, &["supprimer", id, &now().to_string()]);
        return format!("{}+rebind(focus)", act("change-footer", &format!("Ctrl-D encore pour supprimer « {} »", s.title)));
    }
    clear_pending(paths);
    let done = menu::trash(paths, id);
    log_line(paths, &format!("menu : {id} mise à la corbeille ({})", if done { "fait" } else { "échec" }));
    let note = if done {
        format!("« {} » est dans la corbeille : Dolphin peut la restaurer", s.title)
    } else {
        format!("Impossible de mettre « {} » à la corbeille", s.title)
    };
    format!("unbind(focus)+{}+{}", reload(), act("change-footer", &note))
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let paths = Paths::new();
    let arg = |i: usize| args.get(i).map(String::as_str).unwrap_or("");
    let rest = |i: usize| args.get(i..).map(|a| a.join(" ")).unwrap_or_default();
    let out = match arg(0) {
        "list" => menu::list(&paths),
        "search" => menu::search(&paths, &rest(1)),
        "preview" => {
            // while renaming, the query is the new name, not words to look for
            let renaming = env::var("FZF_PROMPT").is_ok_and(|p| p == RENAMING);
            let words = if renaming { String::new() } else { rest(2) };
            menu::preview(&paths, arg(1), &words)
        }
        "pin" => {
            menu::toggle_pin(&paths, arg(1));
            String::new()
        }
        "renommer" => start_rename(&paths, arg(1)),
        "nommer" => end_rename(&paths, Some(&rest(1))),
        "annuler" => end_rename(&paths, None),
        "supprimer" => delete(&paths, arg(1)),
        "oublier" => {
            if pending(&paths).first().map(String::as_str) == Some("supprimer") {
                clear_pending(&paths);
            }
            String::new()
        }
        "info" => match index::find_session(&paths, arg(1)) {
            Some(s) => {
                let json = serde_json::json!({
                    "id": s.id,
                    "title": s.title,
                    "cwd": s.meta.cwd,
                    "custom": s.meta.custom.is_some(),
                    "file": s.file,
                });
                format!("{json}\n")
            }
            None => String::new(),
        },
        "dirs" => format!("{}\n", serde_json::to_string(&menu::recent_dirs(&paths)).unwrap_or_default()),
        _ => {
            eprintln!(
                "usage: claude-menu list | search MOTS | preview ID [MOTS] | pin ID | info ID | dirs\n       \
                 renommer ID | nommer NOM | annuler | supprimer ID | oublier"
            );
            std::process::exit(2);
        }
    };
    // fzf may stop reading when a newer reload replaces this one
    let _ = io::stdout().lock().write_all(out.as_bytes());
}
