//! WoW-Ordner und Speicherdateien finden.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::board::ADDON;
use crate::net::MAX_READ;

const SAVE_NAME: &str = "WorldOfSoulscraft.lua";
const GUESSES: [&str; 3] =
    [r"C:\Program Files (x86)\World of Warcraft", r"C:\Program Files\World of Warcraft", r"D:\World of Warcraft"];

/// ...\Interface\AddOns -> Spielordner.
pub fn game_folder(addons: &Path) -> PathBuf {
    let full = std::path::absolute(addons).or_else(|_| env::current_dir()).unwrap_or_default();
    full.ancestors().take(3).last().map(PathBuf::from).unwrap_or_default()
}

/// Unterordner, sortiert, ohne versteckte.
fn subfolders(folder: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    out.sort();
    out
}

fn save_in(folder: &Path) -> Option<PathBuf> {
    Some(folder.join("SavedVariables").join(SAVE_NAME)).filter(|f| f.is_file())
}

/// Speicherdatei je WoW-Account.
pub fn account_saves(addons: &Path) -> Vec<PathBuf> {
    subfolders(&game_folder(addons).join("WTF").join("Account")).iter().filter_map(|a| save_in(a)).collect()
}

/// Alle Speicherdateien des Addons, je Account und je Charakter: Pfad ab WTF -> voller Pfad.
pub fn all_saves(addons: &Path) -> BTreeMap<String, PathBuf> {
    let wtf = game_folder(addons).join("WTF");
    let mut files = account_saves(addons);
    for account in subfolders(&wtf.join("Account")) {
        for realm in subfolders(&account) {
            files.extend(subfolders(&realm).iter().filter_map(|character| save_in(character)));
        }
    }
    files
        .into_iter()
        .filter_map(|f| Some((f.strip_prefix(&wtf).ok()?.to_string_lossy().into_owned(), f)))
        .collect()
}

/// Installationsordner aller Blizzard-Spiele, wie Battle.net sie sich merkt (Protobuf-Feld: 0x0A, Länge, Pfad).
fn battlenet_paths(product_db: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(field) = product_db.get(i..) {
        i += 1;
        if let [b'\n', length, drive, b':', b'/' | b'\\', ..] = field
            && drive.is_ascii_alphabetic()
        {
            let path = &field[2..];
            out.push(String::from_utf8_lossy(&path[..path.len().min(usize::from(*length))]).into_owned());
            i += 1;
        }
    }
    out
}

/// Versionsnummer aus der .toc des installierten Addons, ohne Zusätze wie "-beta". Felder: "Version", "X-Needs-App".
pub fn addon_version(addons: &Path, field: &str) -> Option<String> {
    let toc = fs::read(addons.join(ADDON).join(format!("{ADDON}.toc"))).ok()?;
    let toc = String::from_utf8_lossy(&toc);
    let version = toc.lines().find_map(|line| line.strip_prefix("## ")?.strip_prefix(field)?.strip_prefix(':'))?.trim();
    let end = version.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(version.len());
    Some(version[..end].to_string()).filter(|v| !v.is_empty())
}

fn has_addon(addons: &Path) -> bool {
    addons.join(ADDON).is_dir()
}

/// Gewählter Ordner (Spielordner, _forever_, Interface, AddOns oder der Addon-Ordner selbst) -> der Ordner
/// Interface\AddOns, in dem World of Soulscraft liegt. Findet sich keiner, bleibt die Wahl unverändert.
pub fn addons_folder(picked: &Path) -> PathBuf {
    let mut folder: PathBuf = std::path::absolute(picked).unwrap_or_else(|_| picked.into()).components().collect();
    if folder.file_name().is_some_and(|n| n.eq_ignore_ascii_case(ADDON)) {
        folder.pop();
    }
    let below = |f: &Path| f.join("Interface").join("AddOns");
    let mut tries = vec![folder.clone(), folder.join("AddOns"), below(&folder), below(&folder.join("_forever_"))];
    tries.extend(
        subfolders(&folder)
            .iter()
            .filter(|f| f.file_name().is_some_and(|n| n.len() > 2 && n.to_string_lossy().starts_with('_') && n.to_string_lossy().ends_with('_')))
            .map(|f| below(f)),
    );
    tries.into_iter().find(|t| has_addon(t)).unwrap_or(folder)
}

/// AddOns-Ordner ohne Zutun des Spielers: erst wo Battle.net WoW installiert hat, dann die üblichen Stellen.
pub fn guess_addons() -> Option<PathBuf> {
    let programs = env::var_os("PROGRAMDATA").filter(|p| !p.is_empty()).unwrap_or_else(|| r"C:\ProgramData".into());
    let file = Path::new(&programs).join("Battle.net").join("Agent").join("product.db");
    let known = fs::read(file).unwrap_or_default();
    guess_in(battlenet_paths(&known[..known.len().min(MAX_READ)]).iter().map(String::as_str).chain(GUESSES))
}

fn guess_in<'a>(folders: impl Iterator<Item = &'a str>) -> Option<PathBuf> {
    folders.map(|f| addons_folder(Path::new(f))).find(|f| has_addon(f))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_of_the_installed_addon() {
        let addons = env::temp_dir().join(format!("soulscraft-toc-{}", std::process::id()));
        let folder = addons.join(ADDON);
        fs::create_dir_all(&folder).unwrap();
        let read = |toc: &str| {
            fs::write(folder.join("WorldOfSoulscraft.toc"), toc).unwrap();
            (addon_version(&addons, "Version"), addon_version(&addons, "X-Needs-App"))
        };
        assert_eq!(read("\u{feff}## Title: x\r\n## Version: 2.1.4\r\n## X-Needs-App: 2.1.1\r\nCore.lua\r\n"), (Some("2.1.4".into()), Some("2.1.1".into())));
        assert_eq!(read("## Version: 2.1.1-beta\n"), (Some("2.1.1".into()), None));
        assert_eq!(read("## Title: x\n"), (None, None));
        fs::remove_dir_all(&addons).unwrap();
        assert_eq!(addon_version(&addons, "Version"), None);
    }

    #[test]
    fn paths_from_the_battlenet_file() {
        let field = |p: &[u8]| [b"\x1ab\n", &[p.len() as u8][..], p, b"\x12\x02eu"].concat();
        let file = [field(b"C:/ProgramData/Battle.net/Agent"), field(b"E:/Spiele/World of Warcraft")].concat();
        assert_eq!(battlenet_paths(&file), ["C:/ProgramData/Battle.net/Agent", "E:/Spiele/World of Warcraft"]);
        assert_eq!(battlenet_paths(b"\n\xffC:/x"), ["C:/x"]);
        assert!(battlenet_paths(b"").is_empty());
    }
}
