//! Anmeldung im Browser. Der Server schickt den Browser mit einem Einmal-Code an 127.0.0.1 zurück; nur diese App
//! kennt das Prüfwort, mit dem sich der Code gegen eine Sitzung tauschen lässt.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};

use crate::board::{hex, is_set};
use crate::net::{self, Error, Object};

pub struct Session {
    pub token: String,
    /// die mit der Anmeldung schon verknüpfte Seele
    pub soul: Option<String>,
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], code) {
            (b'%', Some(b)) => {
                out.push(b);
                i += 2;
            }
            (b'+', _) => out.push(b' '),
            (b, _) => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Erster nicht leerer Wert eines Felds in der Abfrage.
fn field(query: &str, name: &str) -> Option<String> {
    query.split('&').filter_map(|p| p.split_once('=')).find(|(k, v)| *k == name && !v.is_empty()).map(|(_, v)| percent_decode(v))
}

/// Beantwortet einen Browser-Aufruf. Kommt er vom Server zurück, geht der Code (oder None bei Ablehnung) an `back`.
fn answer(stream: TcpStream, pages: &(String, String), back: &Sender<Option<String>>) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    // Browser öffnen oft Verbindungen auf Vorrat, die nie etwas senden
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new((&stream).take(64 * 1024));
    let mut first = String::new();
    reader.read_line(&mut first)?;
    // Kopfzeilen als Bytes: Cookies anderer lokaler Programme sind nicht immer gültiger Text
    let mut line = Vec::new();
    while reader.read_until(b'\n', &mut line)? > 2 {
        line.clear();
    }
    let Some(target) = first.strip_prefix("GET ").and_then(|r| r.split(' ').next()) else { return Ok(()) };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let code = field(query, "code");
    // andere Aufrufe beenden das Warten nicht
    if path == "/cb" && (code.is_some() || field(query, "err").is_some() || field(query, "error").is_some()) {
        let _ = back.send(code.clone());
    }
    let text = if code.is_some() { &pages.0 } else { &pages.1 };
    let page = format!(
        "<!doctype html><meta charset='utf-8'><title>World of Soulscraft</title>\
         <body style='font:16px Segoe UI,sans-serif;background:#0d0b08;color:#d9a441;text-align:center;padding-top:80px'>\
         <p>{text}</p>"
    );
    write!(
        &stream,
        "HTTP/1.0 200 OK\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{page}",
        page.len()
    )
}

/// `pages`: Text der Browserseite nach gelungener und nach fehlgeschlagener Anmeldung.
pub fn login(
    server: &str,
    provider: &str,
    open_url: &dyn Fn(&str),
    timeout: Duration,
    pages: (String, String),
) -> Result<Option<Session>, Error> {
    let io = |e: std::io::Error| Error::Net(e.to_string());
    let base = server.trim_end_matches('/');
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(|e| Error::Net(e.to_string()))?;
    let verifier = hex(&secret);
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(io)?;
    listener.set_nonblocking(true).map_err(io)?;
    let port = listener.local_addr().map_err(io)?.port();
    open_url(&format!("{base}/login?p={provider}&port={port}&ch={}", hex(&Sha256::digest(&verifier))));
    let (back, returned) = channel();
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        // Fehler heißt: nichts da oder eine abgebrochene Verbindung, also weiter warten
        if let Ok((stream, _)) = listener.accept() {
            let (pages, back) = (pages.clone(), back.clone());
            thread::spawn(move || answer(stream, &pages, &back));
        }
        let Ok(code) = returned.recv_timeout(Duration::from_millis(50)) else { continue };
        let Some(code) = code else { return Ok(None) };
        let mut body = Object::new();
        body.insert("code".into(), json!(code));
        body.insert("verifier".into(), json!(verifier));
        let answer = net::post(&format!("{base}/session"), &body)?;
        // "bad code" (z. B. untergeschobener Link): weiter warten
        if let Some(token) = answer.get("sess").filter(|s| is_set(s)).and_then(Json::as_str) {
            let soul = answer.get("soul").and_then(Json::as_str).map(String::from);
            return Ok(Some(Session { token: token.into(), soul }));
        }
    }
    Ok(None)
}

pub fn logout(server: &str, session: &str) -> Result<(), Error> {
    let mut body = Object::new();
    body.insert("sess".into(), json!(session));
    net::post(&format!("{}/logout", server.trim_end_matches('/')), &body).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_fields() {
        assert_eq!(field("a=1&code=x%2By+z%", "code").as_deref(), Some("x+y z%"));
        assert_eq!(field("code=&err=1", "code"), None);
        assert_eq!(field("code=%zz%c3%a4", "code").as_deref(), Some("%zz\u{e4}"));
    }

    #[test]
    fn callback_survives_odd_headers() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let mut browser = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        browser.write_all(b"GET /cb?code=abc HTTP/1.1\r\nCookie: x=\xff\xfe\r\n\r\n").unwrap();
        let (back, returned) = channel();
        answer(listener.accept().unwrap().0, &("ok".into(), "no".into()), &back).unwrap();
        assert_eq!(returned.recv().unwrap().as_deref(), Some("abc"));
        let mut page = String::new();
        browser.read_to_string(&mut page).unwrap();
        assert!(page.ends_with("<p>ok</p>"));
    }
}
