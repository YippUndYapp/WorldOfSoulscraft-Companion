//! Protokoll der App: was sie tut und jeder Absturz, in %LOCALAPPDATA%\SoulscraftApp\logs (höchstens 3 x 1 MB).
//!
//! Bevor eine Zeile in die Datei kommt, fliegt heraus, was niemand sehen soll: Sitzung, Besitz-Token, Ketten-Glieder
//! und Schlüssel (lange Hex-Folgen), Anmelde-Codes, der Windows-Benutzername und die WoW-Account-, Realm- und
//! Charakternamen in Pfaden. Seelen-IDs (16 Zeichen) bleiben, die braucht die Fehlersuche.

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, PoisonError};

use chrono::Local;
use regex::{Captures, NoExpand, Regex};

use crate::desktop::local_data;

const MAX_BYTES: u64 = 1_000_000;
const TAIL_BYTES: u64 = 48_000;

static WRITING: Mutex<()> = Mutex::new(());
static HEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[0-9a-fA-F]{24,}\b").expect("fester Ausdruck"));
static QUERY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)((?:code|state|sess|tok|token|verifier|ch)=)[^&\s"']+"#).expect("fester Ausdruck")
});
static WTF: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)(WTF[\\/]+Account)((?:[\\/]+[^\\/"'\r\n]+)+)"#).expect("fester Ausdruck"));
static PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([\\/]+)([^\\/]+)").expect("fester Ausdruck"));
static SAVES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^SavedVariables\b").expect("fester Ausdruck"));
static USER: LazyLock<Option<Regex>> = LazyLock::new(|| {
    let user = env::var("USERNAME").ok().or_else(home_name).filter(|u| u.chars().count() > 2)?;
    Regex::new(&format!("(?i){}", regex::escape(&user))).ok()
});

fn home_name() -> Option<String> {
    Some(PathBuf::from(env::var_os("USERPROFILE")?).file_name()?.to_string_lossy().into_owned())
}

pub fn folder() -> PathBuf {
    local_data().join("logs")
}

/// Account, Realm und Charakter hinter WTF\Account, bis zum Ordner SavedVariables.
fn hide_names(found: &Captures) -> String {
    let mut out = found[1].to_string();
    let mut names = true;
    for part in PART.captures_iter(&found[2]) {
        names = names && !SAVES.is_match(&part[2]);
        out.push_str(&part[1]);
        out.push_str(if names { "<name>" } else { &part[2] });
    }
    out
}

pub fn redact(text: &str) -> String {
    let text = HEX.replace_all(text, "<geheim>");
    let text = QUERY.replace_all(&text, "${1}<geheim>");
    let mut text = WTF.replace_all(&text, hide_names).into_owned();
    if let Some(home) = env::var("USERPROFILE").ok().filter(|h| h.len() > 3) {
        text = text.replace(&home, "%USERPROFILE%");
    }
    match &*USER {
        Some(user) => user.replace_all(&text, NoExpand("<benutzer>")).into_owned(),
        None => text,
    }
}

fn write(level: &str, message: &str) {
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let line = redact(&format!("{} {level} {message}\n", Local::now().format("%Y-%m-%d %H:%M:%S")));
    let file = folder().join("app.log");
    if fs::metadata(&file).is_ok_and(|m| m.len() + line.len() as u64 > MAX_BYTES) {
        let _ = fs::rename(folder().join("app.log.1"), folder().join("app.log.2"));
        let _ = fs::rename(&file, folder().join("app.log.1"));
    }
    // Ohne beschreibbaren Ordner läuft die App ohne Protokoll weiter.
    let _ = fs::create_dir_all(folder());
    let _ = OpenOptions::new().create(true).append(true).open(file).and_then(|mut f| f.write_all(line.as_bytes()));
}

pub fn info(message: impl AsRef<str>) {
    write("INFO", message.as_ref());
}

pub fn warning(message: impl AsRef<str>) {
    write("WARNING", message.as_ref());
}

pub fn error(message: impl AsRef<str>) {
    write("ERROR", message.as_ref());
}

pub fn critical(message: impl AsRef<str>) {
    write("CRITICAL", message.as_ref());
}

/// Das Ende des Protokolls (schon bereinigt), für einen Fehlerbericht.
pub fn tail() -> String {
    let read = || -> std::io::Result<Vec<u8>> {
        let mut file = File::open(folder().join("app.log"))?;
        let start = file.metadata()?.len().saturating_sub(TAIL_BYTES);
        file.seek(SeekFrom::Start(start))?;
        let mut text = Vec::new();
        file.read_to_end(&mut text)?;
        Ok(text)
    };
    read().map(|text| redact(&String::from_utf8_lossy(&text))).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_secrets_are_removed() {
        let secret = "ab".repeat(32);
        let text = format!(r"sess={secret} W:\WoW\WTF\Account\KONTO\Die Aldor\Yipp\SavedVariables\WorldOfSoulscraft.lua c0355dc81a475f2b");
        let clean = redact(&text);
        assert!(clean.contains(r"WTF\Account\<name>\<name>\<name>\SavedVariables\WorldOfSoulscraft.lua c0355dc81a475f2b"), "{clean}");
        assert!(clean.starts_with("sess=<geheim> "));
        assert_eq!(redact(r"WTF\Account\SavedVariables\x"), r"WTF\Account\SavedVariables\x");
    }
}
