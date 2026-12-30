//! JSON holen und senden über WinHTTP: nutzt die Zertifikate und Proxy-Einstellungen von Windows.

use std::fmt;
use std::ptr::{null, null_mut};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value as Json};
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::Networking::WinHttp::*;

use crate::desktop::wide;

/// Größte Antwort, die die App annimmt (Bestenliste)
pub const MAX_READ: usize = 16_000_000;
const TIMEOUT_MS: i32 = 20_000;

static RID: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[0-9a-z-]{1,40}$").expect("fester Ausdruck"));

#[derive(Debug)]
pub enum Error {
    /// ServerData.lua ließ sich nicht in den Addon-Ordner schreiben (kein Serverfehler).
    Write(String),
    /// Der Server hat einen eigenen Fehler protokolliert; die Nummer steht auch in seinem Protokoll.
    Server(String),
    Http(u16),
    Net(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Write(e) => write!(f, "Schreiben: {e}"),
            Error::Server(rid) => write!(f, "Serverfehler {rid}"),
            Error::Http(code) => write!(f, "HTTP {code}"),
            Error::Net(e) => f.write_str(e),
        }
    }
}

pub type Object = Map<String, Json>;

struct Handle(*mut core::ffi::c_void);

impl Handle {
    fn new(raw: *mut core::ffi::c_void, step: &str) -> Result<Self, Error> {
        if raw.is_null() { Err(last_error(step)) } else { Ok(Self(raw)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: der Griff ist gültig und wird nur hier geschlossen.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn last_error(step: &str) -> Error {
    // SAFETY: liest nur den Fehlerwert dieses Threads.
    Error::Net(format!("{step}: Windows-Fehler {}", unsafe { GetLastError() }))
}

fn check(ok: i32, step: &str) -> Result<(), Error> {
    if ok == 0 { Err(last_error(step)) } else { Ok(()) }
}

struct Url {
    secure: bool,
    host: String,
    port: u16,
    path: String,
}

fn split_url(url: &str) -> Option<Url> {
    let (secure, rest) = match url.split_once("://")? {
        ("https", rest) => (true, rest),
        ("http", rest) => (false, rest),
        _ => return None,
    };
    let (server, path) = rest.find('/').map_or((rest, "/"), |i| rest.split_at(i));
    let (host, port) = match server.rsplit_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (server, if secure { 443 } else { 80 }),
    };
    Some(Url { secure, host: host.into(), port, path: path.into() })
}

/// Liefert Status und Antwort; bei Fehlerstatus höchstens `MAX_READ` Bytes davon.
fn exchange(url: &str, body: Option<&[u8]>, limit: usize) -> Result<(u16, Vec<u8>), Error> {
    let target = split_url(url).ok_or_else(|| Error::Net(format!("ungültige Adresse {url}")))?;
    let (agent, host, path) = (wide("SoulscraftApp"), wide(&target.host), wide(&target.path));
    let method = wide(if body.is_some() { "POST" } else { "GET" });
    let header = wide("content-type: application/json");
    let data = body.unwrap_or_default();
    // SAFETY: alle Texte sind nullterminiert und leben bis zum Ende, die Längen passen zu den Puffern,
    // jeder Griff wird von `Handle` geschlossen (Anfrage vor Verbindung vor Sitzung).
    unsafe {
        let session = Handle::new(
            WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0),
            "Öffnen",
        )?;
        check(WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS), "Zeitgrenzen")?;
        let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), target.port, 0), "Verbinden")?;
        let flags = if target.secure { WINHTTP_FLAG_SECURE } else { 0 };
        let request = Handle::new(
            WinHttpOpenRequest(connection.0, method.as_ptr(), path.as_ptr(), null(), null(), null(), flags),
            "Anfrage",
        )?;
        let length = data.len() as u32;
        check(WinHttpSendRequest(request.0, header.as_ptr(), u32::MAX, data.as_ptr().cast(), length, length, 0), "Senden")?;
        check(WinHttpReceiveResponse(request.0, null_mut()), "Empfangen")?;
        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        let query = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        check(WinHttpQueryHeaders(request.0, query, null(), (&raw mut status).cast(), &mut size, null_mut()), "Status")?;
        let mut answer = Vec::new();
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0u32;
            check(WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut read), "Lesen")?;
            if read == 0 {
                return Ok((status as u16, answer));
            }
            answer.extend_from_slice(&chunk[..read as usize]);
            if answer.len() > limit {
                return Err(Error::Net(format!("Antwort von {url} ist größer als {limit} Bytes")));
            }
        }
    }
}

/// Einzelne Surrogate (`\ud800` ohne Partner) sind in JSON erlaubt, in Rust-Text nicht: sie werden zu `?`.
fn without_lone_surrogates(text: &[u8]) -> Vec<u8> {
    let unit = |at: usize| {
        let digits = text.get(at..at + 6).filter(|s| s.starts_with(b"\\u"))?;
        u16::from_str_radix(std::str::from_utf8(&digits[2..]).ok()?, 16).ok()
    };
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let (keep, skip) = match (text[i], unit(i)) {
            (b'\\', Some(0xD800..=0xDBFF)) if matches!(unit(i + 6), Some(0xDC00..=0xDFFF)) => (true, 12),
            (b'\\', Some(0xD800..=0xDFFF)) => (false, 6),
            (b'\\', _) => (true, 2),
            _ => (true, 1),
        };
        let end = (i + skip).min(text.len());
        if keep { out.extend_from_slice(&text[i..end]) } else { out.push(b'?') }
        i = end;
    }
    out
}

fn object(text: &[u8]) -> Result<Object, Error> {
    serde_json::from_slice(text)
        .or_else(|_| serde_json::from_slice(&without_lone_surrogates(text)))
        .map_err(|e| Error::Net(format!("unerwartete Antwort: {e}")))
}

/// Abweisungen (401 Anmeldung, 403 kein Besitz, 409 andere Seele) kommen als Daten zurück.
pub fn request(url: &str, data: Option<&Object>, limit: usize) -> Result<Object, Error> {
    let body = data.map(|d| Json::Object(d.clone()).to_string());
    let (status, answer) = exchange(url, body.as_deref().map(str::as_bytes), limit)?;
    match status {
        200..=299 | 401 | 403 | 409 => object(&answer),
        500.. => match object(&answer).ok().and_then(|o| Some(o.get("rid")?.as_str()?.to_string())) {
            Some(rid) if RID.is_match(&rid) => Err(Error::Server(rid)),
            _ => Err(Error::Http(status)),
        },
        _ => Err(Error::Http(status)),
    }
}

/// Rohe Antwort, nur bei Erfolg.
pub fn bytes(url: &str, limit: usize) -> Result<Vec<u8>, Error> {
    match exchange(url, None, limit)? {
        (200..=299, answer) => Ok(answer),
        (status, _) => Err(Error::Http(status)),
    }
}

pub fn get(url: &str) -> Result<Object, Error> {
    request(url, None, MAX_READ)
}

pub fn post(url: &str, data: &Object) -> Result<Object, Error> {
    request(url, Some(data), MAX_READ)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lone_surrogates_do_not_break_the_board() {
        let answer = object(br#"{"a":"x\ud800y \ud83d\ude00 \\ud800 \udc00"}"#).unwrap();
        assert_eq!(answer["a"], "x?y \u{1F600} \\ud800 ?");
        assert!(object(b"[1]").is_err());
    }

    #[test]
    fn urls() {
        let u = split_url("http://127.0.0.1:18765/up?x=1").unwrap();
        assert_eq!((u.secure, u.host.as_str(), u.port, u.path.as_str()), (false, "127.0.0.1", 18765, "/up?x=1"));
        assert_eq!(split_url("https://a.b").unwrap().port, 443);
        assert!(split_url("file:///c:/x").is_none());
    }
}
