//! Abgleich mit dem Server: hochladen, Bestenliste holen, Daten löschen und wieder teilnehmen.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::time::SystemTime;

use indexmap::IndexMap;
use serde_json::{Value as Json, json};

use crate::board::{self, ADDON, is_set, notice_seq, payloads, server_data_lua};
use crate::folders::account_saves;
use crate::lua::{self, Value};
use crate::net::{self, Error, Object};

/// Wartezeit in Sekunden vor dem nächsten automatischen Versuch nach so vielen Fehlschlägen in Folge.
pub fn retry_delay(fails: u32) -> u64 {
    5u64.saturating_mul(2u64.saturating_pow(fails)).min(600)
}

/// Änderungszeit einer Datei, der Anfang der Zeitrechnung, wenn sie gerade fehlt.
pub fn mtime(path: &Path) -> SystemTime {
    fs::metadata(path).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH)
}

/// WorldOfSoulscraftDB je WoW-Account und die Zahl unlesbarer Dateien: eine halb geschriebene oder kaputte Datei hält
/// die anderen Accounts nicht auf. Der zuletzt gespeicherte Spielstand kommt zuerst: mit zwei Seelen auf einem PC
/// bindet die zuletzt gespielte.
pub fn read_dbs(addons: &Path) -> (Vec<Value>, usize) {
    let mut files = account_saves(addons);
    files.sort_by_cached_key(|f| std::cmp::Reverse(mtime(f)));
    let (mut dbs, mut broken) = (Vec::new(), 0);
    for file in files {
        match fs::read(file).ok().and_then(|text| lua::parse(&text).ok()) {
            Some(all) => dbs.extend(Some(all.get("WorldOfSoulscraftDB").clone()).filter(|db| db.as_table().is_some())),
            None => broken += 1,
        }
    }
    (dbs, broken)
}

pub struct Outcome {
    /// Antwort des Servers je Seele, mit ihrer ID in "me"; ein gescheiterter Upload steht mit "err": "net" darin
    pub results: Vec<Object>,
    pub board: Object,
    pub souls: Vec<String>,
    pub broken: usize,
}

/// Ein Durchgang: hochladen (nur angemeldet; gelöschte Seelen nur Stand erfragen), Bestenliste holen,
/// ServerData.lua schreiben. Die Bestenliste gibt es auch ohne Anmeldung.
pub fn sync(server: &str, addons: &Path, session: Option<&str>, forgotten: &BTreeSet<String>) -> Result<Outcome, Error> {
    let base = server.trim_end_matches('/');
    let (dbs, broken) = read_dbs(addons);
    let payloads = payloads(&dbs);
    let mut results = Vec::new();
    if let Some(session) = session {
        for payload in &payloads {
            let mut body = payload.to_json();
            if forgotten.contains(&payload.me) {
                body.retain(|key, _| key == "me" || key == "tok");
            }
            body.insert("sess".into(), json!(session));
            let mut answer = net::post(&format!("{base}/up"), &body).unwrap_or_else(|e| {
                let mut failed = Object::new();
                failed.insert("err".into(), json!("net"));
                if let Error::Server(rid) = e {
                    failed.insert("rid".into(), json!(rid));
                }
                failed
            });
            answer.insert("me".into(), json!(payload.me));
            results.push(answer);
        }
    }
    // nach den Uploads, damit der eigene Eintrag schon drin ist
    let mut board = net::get(&format!("{base}/board"))?;
    if let Some(notice) = board::newest_notice(&dbs)
        && notice_seq(&notice) > board.get("notice").and_then(Json::as_str).map_or(0, notice_seq)
    {
        let mut body = Object::new();
        body.insert("notice".into(), json!(notice));
        if net::post(&format!("{base}/notice"), &body).is_ok_and(|r| r.get("ok").is_some_and(is_set)) {
            // /board liegt bis zu 60 s im Zwischenspeicher
            board.insert("notice".into(), json!(notice));
        }
    }
    let addon = addons.join(ADDON);
    if addon.is_dir() {
        let tmp = addon.join("ServerData.lua.tmp");
        fs::write(&tmp, server_data_lua(&board))
            .and_then(|()| fs::rename(&tmp, addon.join("ServerData.lua")))
            .map_err(|e| Error::Write(e.to_string()))?;
    }
    Ok(Outcome { results, board, souls: payloads.into_iter().map(|p| p.me).collect(), broken })
}

fn refusal(answer: &Object) -> String {
    answer.get("err").and_then(Json::as_str).filter(|e| !e.is_empty()).unwrap_or("server").into()
}

/// Alle Seelen dieses PCs vom Server löschen, außer den schon gelöschten (`skip`). `on_done` nach jeder gelöschten.
/// `soul`: die mit der Anmeldung verknüpfte Seele; die löscht der Server auch ohne Spielstand.
/// Hat der Server von einer Seele nie etwas gespeichert, zählt sie weder als gelöscht noch als stehen geblieben.
/// Liefert die stehen gebliebenen Seelen mit der Abweisung des Servers, z. B. "login" bei abgelaufener Sitzung.
pub fn forget(
    server: &str,
    addons: &Path,
    session: &str,
    on_done: &mut dyn FnMut(&str),
    soul: Option<&str>,
    skip: &BTreeSet<String>,
) -> Result<IndexMap<String, String>, Error> {
    let url = format!("{}/forget", server.trim_end_matches('/'));
    let mut tokens: IndexMap<String, Option<String>> =
        payloads(&read_dbs(addons).0).into_iter().map(|p| (p.me, Some(p.token))).collect();
    if let Some(soul) = soul {
        tokens.entry(soul.into()).or_insert(None);
    }
    tokens.retain(|id, _| !skip.contains(id));
    // die verknüpfte zuletzt: ihr Löschen beendet die Sitzung
    tokens.sort_by_cached_key(|id, _| Some(id.as_str()) == soul);
    let mut left = IndexMap::new();
    for (id, token) in tokens {
        let mut body = Object::new();
        body.insert("sess".into(), json!(session));
        body.insert("me".into(), json!(id));
        if let Some(token) = token {
            body.insert("tok".into(), json!(token));
        }
        let answer = net::post(&url, &body)?;
        if !answer.get("ok").is_some_and(is_set) {
            left.insert(id, refusal(&answer));
        } else if !answer.get("none").is_some_and(is_set) {
            on_done(&id);
        }
    }
    Ok(left)
}

/// Gelöschte Seelen dieses PCs wieder teilnehmen lassen.
/// Liefert (wieder freigegebene Seelen, Abweisungen des Servers wie "login" oder "not owner").
pub fn rejoin(
    server: &str,
    addons: &Path,
    session: &str,
    ids: &BTreeSet<String>,
) -> Result<(Vec<String>, Vec<String>), Error> {
    let url = format!("{}/rejoin", server.trim_end_matches('/'));
    let (mut back, mut refused) = (Vec::new(), Vec::new());
    for payload in payloads(&read_dbs(addons).0).into_iter().filter(|p| ids.contains(&p.me)) {
        let mut body = Object::new();
        body.insert("sess".into(), json!(session));
        body.insert("me".into(), json!(payload.me));
        body.insert("tok".into(), json!(payload.token));
        let answer = net::post(&url, &body)?;
        if answer.get("ok").is_some_and(is_set) {
            back.push(payload.me);
        } else {
            refused.push(refusal(&answer));
        }
    }
    Ok((back, refused))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_time_grows_up_to_ten_minutes() {
        assert_eq!([0, 1, 2, 3, 7, 50, 5000].map(retry_delay), [5, 10, 20, 40, 600, 600, 600]);
    }
}
