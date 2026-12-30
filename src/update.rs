//! Neue Version der App: bei GitHub nachsehen, Setup herunterladen, prüfen und beim Beenden starten.
//!
//! Gestartet wird nur die Setup-Datei aus den eigenen Releases, und nur, wenn sie zur Prüfsumme passt, die GitHub nennt.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value as Json;
use sha2::{Digest, Sha256};

use crate::app::version;
use crate::desktop::local_data;
use crate::net::{self, Error};

pub const LIST: &str = "https://api.github.com/repos/YippUndYapp/WorldOfSoulscraft-Companion/releases?per_page=20";
pub const DOWNLOADS: &str = "https://github.com/YippUndYapp/WorldOfSoulscraft-Companion/releases/download/";
const SETUP: &str = "WorldOfSoulscraft-Companion-Setup.exe";
const MAX_SETUP: usize = 100_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// Überschriften und Aufzählungen aller Versionen, die neuer sind als diese App, die neueste zuerst
    pub notes: Vec<String>,
    url: String,
    sha256: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Unchecked,
    Checking,
    Current,
    /// GitHub war nicht zu erreichen
    Unreachable,
    Available,
    Downloading,
    /// Herunterladen oder Prüfsumme fehlgeschlagen
    Failed,
}

/// Geprüfte Setup-Datei, die beim Beenden der App startet.
pub struct Installer {
    pub setup: PathBuf,
    /// Die neue App startet wieder im Infobereich statt mit Fenster.
    pub hidden: bool,
}

impl Installer {
    /// Das Setup wartet, bis diese App beendet ist, und startet danach die neue.
    pub fn arguments(&self) -> [&'static str; 5] {
        let (quiet, relaunch) = if self.hidden { ("/VERYSILENT", "/relaunch=--tray") } else { ("/SILENT", "/relaunch=") };
        [quiet, "/SUPPRESSMSGBOXES", "/NORESTART", "/update=1", relaunch]
    }
}

pub fn start(setup: &Path, arguments: &[&str]) -> io::Result<()> {
    Command::new(setup).args(arguments).spawn().map(|_| ())
}

/// Nur eine vom Setup installierte App aktualisiert sich ohne Nachfrage.
pub fn installed() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.with_file_name("unins000.exe").is_file())
}

pub fn find(list: &str, downloads: &str) -> Result<Option<Release>, Error> {
    let answer = net::bytes(list, net::MAX_READ)?;
    let releases = serde_json::from_slice(&answer).map_err(|e| Error::Net(format!("unerwartete Antwort: {e}")))?;
    Ok(newer(&releases, crate::VERSION, downloads))
}

fn notes(body: &str) -> impl Iterator<Item = String> {
    let plain = |line: &str| line.trim().replace("**", "").replace('`', "");
    body.lines().map(plain).filter(|line| ["#", "- ", "* "].iter().any(|start| line.starts_with(start)))
}

/// Die neueste Version über `own`, deren Setup sich prüfen lässt.
fn newer(list: &Json, own: &str, downloads: &str) -> Option<Release> {
    let own = version(own);
    let mut releases: Vec<(&str, &Json)> = list
        .as_array()?
        .iter()
        .filter(|r| r["draft"] != true && r["prerelease"] != true)
        .filter_map(|r| Some((r["tag_name"].as_str()?.trim_start_matches('v'), r)))
        .filter(|(number, _)| version(number) > own)
        .collect();
    releases.sort_by_key(|(number, _)| std::cmp::Reverse(version(number)));
    let (at, url, sha256) = releases.iter().enumerate().find_map(|(at, (_, release))| {
        let asset = release["assets"].as_array()?.iter().find(|a| a["name"] == SETUP)?;
        let url = asset["browser_download_url"].as_str().filter(|url| url.starts_with(downloads))?;
        Some((at, url, asset["digest"].as_str()?.strip_prefix("sha256:")?))
    })?;
    let bodies = releases[at..].iter().filter_map(|(_, release)| release["body"].as_str());
    Some(Release {
        version: releases[at].0.into(),
        notes: bodies.flat_map(notes).collect(),
        url: url.into(),
        sha256: sha256.to_ascii_lowercase(),
    })
}

fn check(data: &[u8], sha256: &str) -> Result<(), Error> {
    if format!("{:x}", Sha256::digest(data)) == sha256 { Ok(()) } else { Err(Error::Net("Setup: falsche Prüfsumme".into())) }
}

/// Lädt das Setup und legt es erst nach der Prüfung ab.
pub fn download(release: &Release) -> Result<PathBuf, Error> {
    let data = net::bytes(&release.url, MAX_SETUP)?;
    check(&data, &release.sha256)?;
    let folder = local_data().join("update");
    let file = folder.join(SETUP);
    fs::create_dir_all(&folder).and_then(|()| fs::write(&file, data)).map_err(|e| Error::Net(format!("Setup ablegen: {e}")))?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn release(tag: &str, body: &str) -> Json {
        json!({ "tag_name": tag, "body": body, "draft": false, "prerelease": false, "assets": [{
            "name": SETUP, "browser_download_url": format!("{DOWNLOADS}{tag}/{SETUP}"), "digest": "sha256:AB" }] })
    }

    #[test]
    fn offers_the_newest_release_with_all_notes() {
        let list = json!([
            release("v1.0.9", "Intro\r\n\r\n- **neun**\r\n\r\nSHA-256: `ab`"),
            release("v1.0.10", "### Version 1.0.10\n- zehn"),
            release("v1.0.0", "- alt"),
        ]);
        let found = newer(&list, "1.0.0", DOWNLOADS).unwrap();
        assert_eq!((found.version.as_str(), found.sha256.as_str()), ("1.0.10", "ab"));
        assert_eq!(found.notes, ["### Version 1.0.10", "- zehn", "- neun"]);
        assert_eq!(newer(&list, "1.0.10", DOWNLOADS), None);
    }

    #[test]
    fn refuses_drafts_foreign_addresses_and_files_without_checksum() {
        let changed = |path: &str, value: Json| {
            let mut release = release("v2.0.0", "");
            *release.pointer_mut(path).unwrap() = value;
            release
        };
        for bad in [
            changed("/draft", json!(true)),
            changed("/prerelease", json!(true)),
            changed("/tag_name", json!("nightly")),
            changed("/assets/0/name", json!("andere.exe")),
            changed("/assets/0/digest", Json::Null),
            changed("/assets/0/browser_download_url", json!("https://example.com/WorldOfSoulscraft-Companion-Setup.exe")),
        ] {
            assert_eq!(newer(&json!([bad]), "1.0.0", DOWNLOADS), None);
        }
        assert_eq!(newer(&json!({ "message": "rate limit" }), "1.0.0", DOWNLOADS), None);
    }

    #[test]
    fn a_changed_file_is_rejected() {
        assert!(check(b"abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad").is_ok());
        assert!(check(b"abd", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad").is_err());
    }

    #[test]
    #[ignore = "lädt das echte Setup von GitHub"]
    fn downloads_a_real_release() {
        let list = serde_json::from_slice(&net::bytes(LIST, net::MAX_READ).unwrap()).unwrap();
        let release = newer(&list, "0.9.0", DOWNLOADS).unwrap();
        check(&net::bytes(&release.url, MAX_SETUP).unwrap(), &release.sha256).unwrap();
    }
}
