//! Short titles (2–3 words) and a longer subtitle, asked to Haiku from the first message.
//! Kept in ~/.local/state/claude-window/titres/<session>.json; a title given by the user
//! (menu, /rename) still wins over them.

use crate::Paths;
use crate::index::all_sessions;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Titles {
    #[serde(default)]
    pub titre: String,
    #[serde(default)]
    pub sous_titre: String,
}

const PROMPT: &str = "Tu donnes un titre à une conversation entre une personne et un assistant de code. \
Réponds uniquement avec un objet JSON : {\"titre\": \"…\", \"sous_titre\": \"…\"}. \
titre : 2 ou 3 mots, 25 caractères au plus, sans ponctuation finale. \
sous_titre : une phrase de 15 mots au plus qui précise le sujet. En français.";

const MAX_INPUT: usize = 2500;
const TIMEOUT: Duration = Duration::from_secs(90);

pub fn stored(paths: &Paths, id: &str) -> Option<Titles> {
    serde_json::from_slice(&fs::read(paths.titles.join(format!("{id}.json"))).ok()?).ok()
}

fn clean(s: &str, max: usize) -> String {
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.trim_matches(|c: char| "\"'«» .".contains(c));
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out = String::new();
    for word in s.split(' ') {
        if out.chars().count() + word.chars().count() + 1 > max {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Haiku's answer, or None if it could not be asked (offline, signed out…).
fn ask_haiku(paths: &Paths, text: &str) -> Option<String> {
    let claude = crate::which("claude").unwrap_or_else(|| paths.home.join(".local/bin/claude"));
    let mut cmd = Command::new(claude);
    cmd.args(["-p", "--model", "haiku", "--no-session-persistence", "--strict-mcp-config"])
        .args(["--tools", "", "--disable-slash-commands", "--system-prompt", PROMPT])
        .arg(format!("Premier message de la conversation :\n{text}"))
        .current_dir(&paths.cache)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // started from a Claude window: none of its settings must leak into this one-off call
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("CLAUDE") {
            cmd.env_remove(key);
        }
    }
    let _ = fs::create_dir_all(&paths.cache);
    let mut child = cmd.spawn().ok()?;
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) | Err(_) => return None,
            Ok(None) if Instant::now() > deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => sleep(Duration::from_millis(200)),
        }
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    Some(out)
}

fn parse(answer: &str) -> Titles {
    let json = match (answer.find('{'), answer.rfind('}')) {
        (Some(a), Some(b)) if a < b => &answer[a..=b],
        _ => "",
    };
    let t: Titles = serde_json::from_str(json).unwrap_or_default();
    Titles { titre: clean(&t.titre, 30), sous_titre: clean(&t.sous_titre, 160) }
}

/// One title at a time per conversation: the hook and the background pass may both try.
fn claim(paths: &Paths, id: &str) -> Option<std::path::PathBuf> {
    let mark = paths.titles.join(format!("{id}.encours"));
    let stale = fs::metadata(&mark)
        .and_then(|m| m.modified())
        .is_ok_and(|t| SystemTime::now().duration_since(t).unwrap_or_default() > Duration::from_secs(300));
    if stale {
        let _ = fs::remove_file(&mark);
    }
    OpenOptions::new().write(true).create_new(true).open(&mark).ok().map(|_| mark)
}

/// Asks Haiku for the titles of conversation `id`, from `text` (its first message).
/// An answer that can't be read is stored empty so it is not asked again; a failed call
/// (Some(false)) is retried by the next background pass. None: already being done.
pub fn generate(paths: &Paths, id: &str, text: &str) -> Option<bool> {
    let _ = fs::create_dir_all(&paths.titles);
    if stored(paths, id).is_some() {
        return Some(true);
    }
    let mark = claim(paths, id)?;
    let text: String = text.trim().chars().take(MAX_INPUT).collect();
    let titles = ask_haiku(paths, &text).map(|a| parse(&a));
    if let Some(t) = &titles {
        let path = paths.titles.join(format!("{id}.json"));
        let tmp = paths.titles.join(format!(".{id}.tmp"));
        if fs::write(&tmp, serde_json::to_vec(t).unwrap_or_default()).is_ok() {
            let _ = fs::rename(&tmp, &path);
        }
    }
    let _ = fs::remove_file(mark);
    Some(titles.is_some())
}

/// Every conversation without titles yet, one after the other. Only one pass at a time.
pub fn backfill(paths: &Paths) {
    let _ = fs::create_dir_all(&paths.titles);
    let Ok(lock) = File::create(paths.titles.join(".remplissage")) else { return };
    if lock.try_lock().is_err() {
        return;
    }
    for s in all_sessions(paths) {
        if stored(paths, &s.id).is_some() {
            continue;
        }
        let Some(first) = s.meta.first.as_deref().filter(|t| !t.trim().is_empty()) else { continue };
        if generate(paths, &s.id, first) == Some(false) {
            return; // offline or signed out: the next pass will try again
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_haiku_answers() {
        let t = parse("Voici :\n{\"titre\": \"Titres courts.\", \"sous_titre\": \"Générer un titre dès le premier message\"}\n");
        assert_eq!(t.titre, "Titres courts");
        assert_eq!(t.sous_titre, "Générer un titre dès le premier message");
        assert_eq!(parse("désolé").titre, "");
        assert_eq!(clean("Un titre beaucoup trop long pour la barre", 20), "Un titre beaucoup");
    }
}
