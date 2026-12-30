//! Was hochgeladen wird und was das Addon zurückbekommt.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value as Json, json};
use sha2::{Digest, Sha256};

use crate::lua::{Key, Malformed, Table, Value, utf8};

pub const ADDON: &str = "WorldOfSoulscraft";
/// Länge der Prüfkette, Abstand ihrer gespeicherten Glieder und Vorsprung des Bindungs-Nachweises (wie Board.lua)
pub const CHAIN: i64 = 8192;
pub const STEP: i64 = 128;
const BIND_GAP: i64 = 1024;
const MAX_PROFILES: usize = 12;

static PARTNER: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?:^|[~=])([0-9a-f]{16})@").expect("fester Ausdruck"));
static NOTICE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^A\|([0-9a-z]+)\|").expect("fester Ausdruck"));

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Ein Glied der Prüfkette, wie Board.lua: SHA-256 als Hex-Text, die ersten 32 Zeichen.
pub fn link(x: &[u8]) -> String {
    hex(&Sha256::digest(x)[..16])
}

/// Bytes als Text, ein Zeichen je Byte (Seelen-IDs und Bekanntmachungen sind ASCII).
fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

/// Unterfeld als Tabelle; fehlt es, eine leere. Ein anderer Typ macht den Spielstand ungültig.
fn table_or_empty(v: &Value) -> Result<Table, Malformed> {
    match v {
        Value::Table(t) => Ok(t.clone()),
        v if !v.is_set() => Ok(Table::new()),
        _ => Err(Malformed),
    }
}

fn integer(v: &Value) -> Result<i64, Malformed> {
    match v {
        Value::Int(n) => Ok(*n),
        Value::Float(n) => Ok(*n as i64),
        Value::Bool(b) => Ok(i64::from(*b)),
        Value::Str(s) if !s.is_empty() => utf8(s).trim().parse().map_err(|_| Malformed),
        v if !v.is_set() => Ok(0),
        _ => Err(Malformed),
    }
}

/// Bindungs-Nachweis: c(v + 1024) der eigenen Kette (wie ChainAt in Board.lua), am Kettenende c(CHAIN).
/// None, wenn die Kette noch nicht fertig gerechnet ist.
pub fn proof_of(me: &Value) -> Result<Option<String>, Malformed> {
    if !me.get("cpDone").is_set() {
        return Ok(None);
    }
    let v = integer(me.get("v"))?.saturating_add(BIND_GAP).min(CHAIN);
    let points = table_or_empty(me.get("cp"))?;
    let up = v.div_euclid(STEP) + i64::from(v.rem_euclid(STEP) != 0);
    let Some(Value::Str(point)) = points.get(&Key::Int(up)) else { return Ok(None) };
    let mut x = point.clone();
    for _ in 0..up * STEP - v {
        x = link(&x).into_bytes();
    }
    Ok(Some(latin1(&x)))
}

/// Seelen-IDs der Koop-Partner im eigenen Eintrag (Koop-Feld und eingefrorene Koop-Hälften).
pub fn partners_of(raw: &str) -> BTreeSet<String> {
    let fields: Vec<&str> = raw.split('|').collect();
    [9, 11]
        .iter()
        .filter_map(|&i| fields.get(i))
        .flat_map(|field| PARTNER.captures_iter(field))
        .map(|c| c[1].to_string())
        .collect()
}

/// Besitz-Token der Seele. Der Schlüssel selbst verlässt den PC nie.
pub fn owner_token(key: &[u8]) -> String {
    hex(&Sha256::digest([b"owner", key].concat()))
}

/// Was von einem WoW-Account hochgeladen würde.
#[derive(Clone, Debug, PartialEq)]
pub struct Payload {
    pub me: String,
    pub token: String,
    pub profiles: Vec<String>,
    pub proof: Option<String>,
}

impl Payload {
    pub fn to_json(&self) -> Map<String, Json> {
        let mut out = Map::new();
        out.insert("profiles".into(), json!(self.profiles));
        out.insert("me".into(), json!(self.me));
        out.insert("tok".into(), json!(self.token));
        if let Some(proof) = &self.proof {
            out.insert("proof".into(), json!(proof));
        }
        out
    }
}

/// Eigener Eintrag + Einträge der eigenen Koop-Partner, dazu Besitz-Nachweis. None, wenn es noch keine Seele gibt.
pub fn payload_of(db: &Value) -> Result<Option<Payload>, Malformed> {
    let me = db.get("me");
    let (Some(id), Some(key)) = (me.get("id").as_str(), me.get("key").as_str()) else { return Ok(None) };
    let board = Value::Table(table_or_empty(db.get("board"))?);
    let known = table_or_empty(board.get("prof"))?;
    let raw_of = |id: &[u8]| known.get(&Key::Str(id.to_vec())).and_then(|e| e.get("raw").as_str()).map(utf8);
    let mut profiles = Vec::new();
    if let Some(own) = raw_of(id).filter(|raw| !raw.is_empty()) {
        let partners = partners_of(&own);
        profiles.push(own);
        profiles.extend(partners.iter().filter_map(|p| raw_of(p.as_bytes())).filter(|raw| !raw.is_empty()));
        profiles.truncate(MAX_PROFILES);
    }
    Ok(Some(Payload { me: latin1(id), token: owner_token(key), profiles, proof: proof_of(me)? }))
}

/// Je WoW-Account mit Seele: was hochgeladen würde. Spielstände mit unerwarteten Typen fallen heraus.
pub fn payloads(dbs: &[Value]) -> Vec<Payload> {
    dbs.iter().filter_map(|db| payload_of(db).ok().flatten()).collect()
}

/// Laufende Nummer einer Bekanntmachung `A|seq|zeit|text|signatur`, 0 ohne gültige.
pub fn notice_seq(notice: &str) -> u128 {
    NOTICE.captures(notice).map_or(0, |c| {
        c[1].bytes().fold(0u128, |n, b| {
            let digit = if b.is_ascii_digit() { b - b'0' } else { b - b'a' + 10 };
            n.saturating_mul(36).saturating_add(digit.into())
        })
    })
}

/// Neueste Bekanntmachung der Spielleitung aus den Spielständen. Ob sie echt ist, prüft der Server an der Signatur.
pub fn newest_notice(dbs: &[Value]) -> Option<String> {
    let mut best: Option<String> = None;
    for notice in dbs.iter().filter_map(|db| db.get("notice").as_str()).map(latin1) {
        if notice_seq(&notice) > best.as_deref().map_or(0, notice_seq) {
            best = Some(notice);
        }
    }
    best
}

const HEADER: &str = "-- Von der Soulscraft-App geschrieben. Nicht von Hand aendern.\n";

/// Liegt im Addon-Ordner eine von der App geschriebene ServerData.lua? Nach einem Addon-Update liegt dort der leere
/// Platzhalter: dann sofort neu abgleichen.
pub fn server_data_ok(addons: &Path) -> bool {
    std::fs::read(addons.join(ADDON).join("ServerData.lua")).is_ok_and(|text| text.starts_with(HEADER.as_bytes()))
}

/// Lua-Text, Byte für Byte: druckbares ASCII bleibt, alles andere als \ddd (sicher für jede Kodierung).
pub fn lua_string(s: &str) -> String {
    let mut out = String::from('"');
    for b in s.bytes() {
        match b {
            b'"' | b'\\' => out.push_str(&format!("\\{b:03}")),
            32..127 => out.push(char::from(b)),
            _ => out.push_str(&format!("\\{b:03}")),
        }
    }
    out.push('"');
    out
}

pub fn is_set(v: &Json) -> bool {
    match v {
        Json::Null => false,
        Json::Bool(b) => *b,
        Json::Number(n) => n.as_f64() != Some(0.0),
        Json::String(s) => !s.is_empty(),
        Json::Array(a) => !a.is_empty(),
        Json::Object(o) => !o.is_empty(),
    }
}

/// ServerData.lua: das Addon liest sie bei /reload (lokale Tabelle, keine globale Variable).
pub fn server_data_lua(board: &Map<String, Json>) -> String {
    let rows: Vec<String> = board
        .get("profiles")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| match item.as_array()?.as_slice() {
            [Json::String(raw), app, name_ok, ..] => {
                Some(format!("{{{},{},{}}}", lua_string(raw), u8::from(is_set(app)), u8::from(is_set(name_ok))))
            }
            _ => None,
        })
        .collect();
    let time = board.get("t").and_then(Json::as_f64).unwrap_or(0.0) as i64;
    let notice = board.get("notice").and_then(Json::as_str).unwrap_or("");
    format!(
        "{HEADER}local _, ns = ...\nns.ServerData = {{ t = {time}, app = \"{}\", needs = \"{}\", notice = {}, prof = {{\n{}\n}} }}\n",
        crate::VERSION,
        crate::NEEDS_ADDON,
        lua_string(notice),
        rows.join(",\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partner_ids_come_only_from_the_coop_fields() {
        let a = "0123456789abcdef";
        let b = "fedcba9876543210";
        let raw = format!("1|{a}@|2|3|4|5|6|7|8|{b}@1@0|10|x={a}@2~kaputt@1");
        assert_eq!(partners_of(&raw).into_iter().collect::<Vec<_>>(), [a, b]);
        assert!(partners_of("kurz|er").is_empty());
    }

    #[test]
    fn notice_numbers() {
        assert_eq!(notice_seq("A|z|1|b=;|x"), 35);
        assert_eq!(notice_seq("B|z|1"), 0);
        assert_eq!(notice_seq(&format!("A|{}|", "z".repeat(60))), u128::MAX);
    }
}
