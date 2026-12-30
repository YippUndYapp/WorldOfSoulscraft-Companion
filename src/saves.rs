//! Sicherungen der Spielstände: Kopien der WoW-Speicherdateien (Account und jeder Charakter), nur lesbare, nur wenn
//! sich etwas geändert hat.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};

use chrono::{DateTime, Local, NaiveDateTime};
use regex::Regex;
use sha2::{Digest, Sha256};

use crate::board::{ADDON, hex};
use crate::folders::{all_saves, game_folder};
use crate::lua;

/// Behalten: die 3 neuesten und je Tag die letzte der vergangenen 10 Tage, damit zehn /reload keine gute Kopie
/// verdrängen.
pub const KEEP_NEWEST: usize = 3;
pub const KEEP_DAYS: usize = 10;
const NAME_FORMAT: &str = "%Y-%m-%d_%H-%M-%S";

static NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}_[0-9]{2}-[0-9]{2}-[0-9]{2}$").expect("fester Ausdruck"));
/// Sichern (Abgleich) und Wiederherstellen (Fenster) nie gleichzeitig
static BUSY: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Restored {
    Done,
    /// WoW läuft noch: beim Beenden schreibt es seine Speicherdateien und würde alles überschreiben.
    WowRunning,
    Failed,
}

fn readable(text: &[u8]) -> bool {
    lua::parse(text).is_ok_and(|all| {
        let account = all.get("WorldOfSoulscraftDB");
        let found = if account.is_set() { account } else { all.get("WorldOfSoulscraftChar") };
        found.as_table().is_some()
    })
}

fn digest(files: &BTreeMap<String, Vec<u8>>) -> String {
    let mut hash = Sha256::new();
    for (name, text) in files {
        hash.update(name);
        hash.update(Sha256::digest(text));
    }
    hex(&hash.finalize())
}

fn write_with_folders(target: &Path, text: &[u8]) -> io::Result<()> {
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(target, text)
}

/// Neue Sicherung, wenn sich etwas geändert hat und alles lesbar ist. Liefert ihren Namen.
pub fn backup(addons: &Path, dest: &Path, now: DateTime<Local>) -> io::Result<Option<String>> {
    let _busy = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
    backup_now(addons, dest, now, None)
}

/// `spare`: diese Sicherung beim Aufräumen behalten.
fn backup_now(addons: &Path, dest: &Path, now: DateTime<Local>, spare: Option<&str>) -> io::Result<Option<String>> {
    let mut files = BTreeMap::new();
    for (name, path) in all_saves(addons) {
        match fs::read(path) {
            Ok(text) if readable(&text) => files.insert(name, text),
            // halb geschrieben oder kaputt: die letzte gute Sicherung behalten
            _ => return Ok(None),
        };
    }
    if files.is_empty() {
        return Ok(None);
    }
    fs::create_dir_all(dest)?;
    let digest = digest(&files);
    let mark = dest.join("last.txt");
    let name = now.format(NAME_FORMAT).to_string();
    if fs::read_to_string(&mark).is_ok_and(|last| last.trim() == digest) || dest.join(&name).exists() {
        return Ok(None);
    }
    let tmp = dest.join(format!("{name}.tmp"));
    for (file, text) in &files {
        write_with_folders(&tmp.join(file), text)?;
    }
    fs::rename(&tmp, dest.join(&name))?;
    fs::write(mark, digest)?;
    prune(dest, spare);
    Ok(Some(name))
}

/// Vorhandene Sicherungen, neueste zuerst.
pub fn backups(dest: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dest)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| NAME.is_match(n))
        .collect();
    names.sort_by(|a, b| b.cmp(a));
    names
}

/// Zeitpunkt einer Sicherung in der Schreibweise der Sprache.
pub fn label(name: &str, format: &str) -> String {
    NaiveDateTime::parse_from_str(name, NAME_FORMAT).map_or_else(|_| name.into(), |t| t.format(format).to_string())
}

fn prune(dest: &Path, spare: Option<&str>) {
    let all = backups(dest);
    let mut keep: BTreeSet<&str> = all.iter().take(KEEP_NEWEST).map(String::as_str).chain(spare).collect();
    let mut days: Vec<&str> = Vec::new();
    for name in &all {
        if days.last().is_none_or(|last| last[..10] != name[..10]) {
            days.push(name);
        }
    }
    keep.extend(days.into_iter().take(KEEP_DAYS));
    for name in all.iter().filter(|n| !keep.contains(n.as_str())) {
        let _ = fs::remove_dir_all(dest.join(name));
    }
}

fn files_below(folder: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            files_below(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

/// Sicherung zurückspielen, vorher wird der jetzige Stand selbst gesichert. Erst wenn alle Dateien neben dem Ziel
/// liegen, werden sie ausgetauscht.
pub fn restore(addons: &Path, dest: &Path, name: &str, wow_running: bool) -> io::Result<Restored> {
    if wow_running {
        return Ok(Restored::WowRunning);
    }
    let source = dest.join(name);
    // ohne Addon-Ordner entstünde ein neuer WTF-Ordner an falscher Stelle
    if !addons.join(ADDON).is_dir() {
        return Ok(Restored::Failed);
    }
    let wtf = game_folder(addons).join("WTF");
    let _busy = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
    backup_now(addons, dest, Local::now(), Some(name))?;
    let mut files = Vec::new();
    if source.is_dir() {
        files_below(&source, &mut files)?;
    }
    let mut swaps = Vec::new();
    for file in &files {
        let Ok(inside) = file.strip_prefix(&source) else { continue };
        let target = wtf.join(inside);
        let mut tmp = target.clone().into_os_string();
        tmp.push(".tmp");
        write_with_folders(Path::new(&tmp), &fs::read(file)?)?;
        swaps.push((PathBuf::from(tmp), target));
    }
    for (tmp, target) in &swaps {
        fs::rename(tmp, target)?;
    }
    Ok(if swaps.is_empty() { Restored::Failed } else { Restored::Done })
}
