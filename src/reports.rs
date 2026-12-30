//! Fehlerberichte und Namensmeldungen aus dem Spiel und aus der App.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::json;

use crate::board::is_set;
use crate::lua::{Key, Value, utf8};
use crate::net::{self, Error, Object};

const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[A-HJ-NP-Z2-9]{6}$").expect("fester Ausdruck"));

/// Fehlerbericht, den ein Spieler im Spiel mit „Senden“ abgelegt hat.
#[derive(Clone, Debug, PartialEq)]
pub struct GameReport {
    pub me: Option<String>,
    pub code: String,
    pub text: String,
}

/// In der Bestenliste gemeldeter Name.
#[derive(Clone, Debug, PartialEq)]
pub struct NameReport {
    pub me: String,
    pub target: String,
    pub name: String,
}

impl NameReport {
    /// Merker, damit eine Meldung nur einmal rausgeht.
    pub fn key(&self) -> String {
        format!("{}:{}", self.target, self.name)
    }
}

/// Kurzer Code für einen Fehlerbericht aus der App (gleiche Zeichen wie im Spiel, ohne 0/O und 1/I).
pub fn new_code() -> Result<String, getrandom::Error> {
    let mut random = [0u8; 6];
    getrandom::fill(&mut random)?;
    Ok(random.iter().map(|b| char::from(ALPHABET[usize::from(b % 32)])).collect())
}

fn soul_id(bytes: &[u8]) -> Option<String> {
    let hex = |b: &u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
    (bytes.len() == 16 && bytes.iter().all(hex)).then(|| utf8(bytes))
}

fn first_chars(text: &str, n: usize) -> &str {
    text.char_indices().nth(n).map_or(text, |(end, _)| &text[..end])
}

fn last_chars(text: &str, n: usize) -> &str {
    text.char_indices().rev().nth(n - 1).map_or(text, |(start, _)| &text[start..])
}

pub fn game_reports(dbs: &[Value]) -> Vec<GameReport> {
    dbs.iter()
        .filter_map(|db| {
            let report = db.get("reportOut");
            let code = utf8(report.get("code").as_str()?);
            let text = utf8(report.get("text").as_str()?);
            let me = db.get("me").get("id").as_str().map(utf8);
            CODE.is_match(&code).then(|| GameReport { me, code, text: first_chars(&text, 32_000).into() })
        })
        .collect()
}

pub fn name_reports(dbs: &[Value]) -> Vec<NameReport> {
    let mut out = Vec::new();
    for db in dbs {
        let Some(me) = db.get("me").get("id").as_str().and_then(soul_id) else { continue };
        for (target, report) in db.get("nameReports").as_table().into_iter().flatten() {
            let Key::Str(target) = target else { continue };
            let (Some(target), Some(name)) = (soul_id(target), report.get("name").as_str()) else { continue };
            if (1..=80).contains(&name.len()) {
                out.push(NameReport { me: me.clone(), target, name: utf8(name) });
            }
        }
    }
    out
}

#[derive(Debug, Default, PartialEq)]
pub struct Pending {
    pub reports: Vec<GameReport>,
    pub names: Vec<NameReport>,
    /// Codes, die auf eine Anmeldung warten
    pub waiting: Vec<String>,
}

/// Was nach einem Abgleich rausgeht. Ohne Anmeldung nichts; nach „Daten gelöscht“ (`held`) auch nicht, bis der Spieler
/// wieder mitmacht.
pub fn pending(
    reports: Vec<GameReport>,
    names: Vec<NameReport>,
    sent: &BTreeSet<String>,
    signed_in: bool,
    held: bool,
) -> Pending {
    let reports: Vec<_> = reports.into_iter().filter(|r| !sent.contains(&r.code)).collect();
    if !signed_in {
        return Pending { waiting: reports.into_iter().map(|r| r.code).collect(), ..Pending::default() };
    }
    if held {
        return Pending::default();
    }
    Pending { reports, names: names.into_iter().filter(|n| !sent.contains(&n.key())).collect(), waiting: Vec::new() }
}

/// Einen Bericht schicken. true = angekommen (auch wenn der Server ihn schon hatte).
pub fn send_report(
    server: &str,
    session: &str,
    code: &str,
    kind: &str,
    game: &str,
    app: &str,
    me: Option<&str>,
) -> Result<bool, Error> {
    let mut body = Object::new();
    body.insert("sess".into(), json!(session));
    body.insert("code".into(), json!(code));
    body.insert("kind".into(), json!(kind));
    body.insert("game".into(), json!(first_chars(game, 32_000)));
    body.insert("app".into(), json!(last_chars(app, 64_000)));
    if let Some(me) = me.filter(|m| !m.is_empty()) {
        body.insert("me".into(), json!(me));
    }
    let answer = net::post(&format!("{}/report", server.trim_end_matches('/')), &body)?;
    Ok(answer.get("ok").is_some_and(is_set))
}

/// Eine Namensmeldung schicken. true = erledigt (angenommen oder vom Server bewusst nicht gezählt).
pub fn send_name_report(server: &str, session: &str, report: &NameReport) -> Result<bool, Error> {
    let mut body = Object::new();
    body.insert("sess".into(), json!(session));
    body.insert("me".into(), json!(report.me));
    body.insert("target".into(), json!(report.target));
    body.insert("name".into(), json!(report.name));
    let answer = net::post(&format!("{}/name-report", server.trim_end_matches('/')), &body)?;
    Ok(answer.get("ok").is_some_and(is_set))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_count_characters() {
        assert_eq!(first_chars("äöü", 2), "äö");
        assert_eq!(last_chars("äöü", 2), "öü");
        assert_eq!((first_chars("ä", 5), last_chars("ä", 5)), ("ä", "ä"));
    }

    #[test]
    fn codes_are_valid() {
        assert!(CODE.is_match(&new_code().unwrap()));
    }
}
