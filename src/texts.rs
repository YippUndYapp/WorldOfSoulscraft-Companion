//! Alle Texte der App in zehn Sprachen (assets/texts.json): die von Windows oder die selbst gewählte. Begriffe (Seele, Bestenliste, Spielstand) wie in
//! Locale.lua des Addons.
//!
//! "forget_login" nennt die Knöpfe "forget" und "sync" wörtlich, "deleted" den Knopf "rejoin".
//! "font": Schrift für Text und Überschriften; Segoe UI fehlen koreanische und chinesische Zeichen.

use std::sync::LazyLock;

use serde_json::{Map, Value as Json};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

pub static ALL: LazyLock<Map<String, Json>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../assets/texts.json")).expect("texts.json"));

/// Auswahlliste: jede Sprache in ihrer eigenen Schreibweise, damit man sie aus jeder anderen wiederfindet.
pub const LANGUAGES: [(&str, &str); 10] = [
    ("de", "Deutsch"),
    ("en", "English"),
    ("fr", "Français"),
    ("es", "Español"),
    ("it", "Italiano"),
    ("pt", "Português (Brasil)"),
    ("ru", "Русский"),
    ("ko", "한국어"),
    ("zh", "简体中文"),
    ("tw", "繁體中文"),
];

/// Die Texte einer Sprache.
#[derive(Clone, Copy)]
pub struct Texts(&'static Map<String, Json>);

impl Texts {
    /// Unbekannte Sprachen bekommen Englisch.
    pub fn new(lang: &str) -> Self {
        Self(ALL.get(lang).or_else(|| ALL.get("en")).and_then(Json::as_object).expect("Texte je Sprache"))
    }

    /// Gewählte Sprache; leer oder unbekannt folgt Windows. SOULSCRAFT_LANG ersetzt zum Testen die Windows-Sprache.
    pub fn choose(lang: &str) -> Self {
        if ALL.contains_key(lang) {
            return Self::new(lang);
        }
        match std::env::var("SOULSCRAFT_LANG") {
            Ok(lang) if !lang.is_empty() => Self::new(&lang),
            // SAFETY: reine Abfrage ohne Parameter.
            _ => Self::new(windows_lang(unsafe { GetUserDefaultUILanguage() })),
        }
    }

    /// Derselbe Text in einer anderen Sprache; None, wenn er eingesetzte Werte enthält.
    pub fn translate(self, text: &str, to: Self) -> Option<&'static str> {
        let (key, _) = self.0.iter().find(|(_, v)| v.as_str() == Some(text))?;
        Some(to.get(key))
    }

    pub fn get(self, key: &str) -> &'static str {
        self.0.get(key).and_then(Json::as_str).unwrap_or_else(|| panic!("Text {key} fehlt"))
    }

    /// Eintrag einer Liste wie "looks", "entries" oder "font".
    pub fn nth(self, key: &str, index: usize) -> &'static str {
        self.0.get(key).and_then(|v| v.get(index)?.as_str()).unwrap_or_else(|| panic!("Text {key}[{index}] fehlt"))
    }

    /// Text mit eingesetzten Werten.
    pub fn fill(self, key: &str, values: &[&str]) -> String {
        fill(self.get(key), values)
    }
}

/// Ersetzt %s und %d der Reihe nach.
pub fn fill(template: &str, values: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = template;
    for value in values {
        let Some(at) = [rest.find("%s"), rest.find("%d")].into_iter().flatten().min() else { break };
        out.push_str(&rest[..at]);
        out.push_str(value);
        rest = &rest[at + 2..];
    }
    out + rest
}

/// Windows-Sprachkennung -> Sprache der App, sonst Englisch.
pub fn windows_lang(langid: u16) -> &'static str {
    match (langid & 0x3FF, langid) {
        (0x04, 0x0404 | 0x0C04 | 0x1404 | 0x7C04) => "tw",
        (0x04, _) => "zh",
        (0x07, _) => "de",
        (0x0C, _) => "fr",
        (0x0A, _) => "es",
        (0x10, _) => "it",
        (0x16, _) => "pt",
        (0x19, _) => "ru",
        (0x12, _) => "ko",
        _ => "en",
    }
}

#[cfg(test)]
mod tests {
    use regex::Regex;

    use super::*;

    #[test]
    fn every_language_is_complete() {
        let marks = |v: &Json| Regex::new("%[sd]").unwrap().find_iter(&v.to_string()).map(|m| m.as_str().to_string()).collect::<Vec<_>>();
        let german = ALL["de"].as_object().unwrap();
        for (lang, texts) in ALL.iter() {
            assert_eq!(german.len(), texts.as_object().unwrap().len(), "{lang}");
            for key in german.keys().filter(|k| *k != "date") {
                assert_eq!(marks(&texts[key]), marks(&german[key]), "{lang} {key}");
            }
            let t = Texts::new(lang);
            assert!(t.get("forget_login").contains(t.get("forget")) && t.get("forget_login").contains(t.get("sync")), "{lang}");
            assert!(t.get("deleted").contains(t.get("rejoin")), "{lang}");
        }
    }

    #[test]
    fn the_list_offers_every_language() {
        assert_eq!(LANGUAGES.map(|l| l.0).to_vec(), ALL.keys().collect::<Vec<_>>());
        assert_eq!(Texts::choose("ru").get("lang"), "Язык / Language");
        assert_eq!(Texts::new("xx").get("lang"), "Language");
    }

    #[test]
    fn translates_plain_texts_only() {
        let (de, fr) = (Texts::new("de"), Texts::new("fr"));
        assert_eq!(de.translate(de.get("nofolder"), fr), Some(fr.get("nofolder")));
        assert_eq!(de.translate(&de.fill("server_err", &["7"]), fr), None);
    }

    #[test]
    fn placeholders() {
        assert_eq!(fill("um %s · %s da %%", &["10:00", "3"]), "um 10:00 · 3 da %%");
        assert_eq!(fill("%d", &[]), "%d");
    }

    #[test]
    fn windows_languages() {
        let ids = [0x407, 0xC07, 0x409, 0x804, 0x404, 0xC04, 0x416, 0x80A, 0x41D];
        assert_eq!(ids.map(windows_lang), ["de", "de", "en", "zh", "tw", "tw", "pt", "es", "en"]);
    }
}
