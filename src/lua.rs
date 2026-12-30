//! Kleiner Lua-Tabellen-Leser für SavedVariables: nur Werte, kein Code. Arbeitet auf Bytes, wie Lua sie schreibt.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::bytes::Regex;

/// Tiefer verschachtelt ist kein echter Spielstand; schützt vor einem Stapelüberlauf.
const MAX_DEPTH: usize = 500;

static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?s-u)\s*(?:--[^\n]*\n\s*)*(\{|\}|\[|\]|=|,|;|"(?:\\.|[^"\\])*"|-?[0-9]+(?:\.[0-9]+)?(?:[eE][-+]?[0-9]+)?|true|false|nil|[A-Za-z_]\w*)"#,
    )
    .expect("fester Ausdruck")
});

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(Vec<u8>),
    Table(Table),
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Key {
    Int(i64),
    /// Kommazahl als Bitmuster
    Float(u64),
    Bool(bool),
    Str(Vec<u8>),
}

pub type Table = IndexMap<Key, Value>;

/// Kaputte oder halb geschriebene Datei, oder ein Wert mit unerwartetem Typ.
#[derive(Debug, PartialEq)]
pub struct Malformed;

static NIL: Value = Value::Nil;

impl Value {
    /// Feld einer Tabelle; Nil, wenn es fehlt oder dies keine Tabelle ist.
    pub fn get(&self, key: &str) -> &Value {
        match self {
            Value::Table(t) => t.get(&Key::Str(key.as_bytes().to_vec())).unwrap_or(&NIL),
            _ => &NIL,
        }
    }

    pub fn as_str(&self) -> Option<&[u8]> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_table(&self) -> Option<&Table> {
        match self {
            Value::Table(t) => Some(t),
            _ => None,
        }
    }

    /// Falsch sind nil, false, 0, leerer Text und leere Tabelle.
    pub fn is_set(&self) -> bool {
        match self {
            Value::Nil => false,
            Value::Bool(b) => *b,
            Value::Int(n) => *n != 0,
            Value::Float(n) => *n != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::Table(t) => !t.is_empty(),
        }
    }

    fn into_key(self) -> Result<Key, Malformed> {
        match self {
            Value::Int(n) => Ok(Key::Int(n)),
            Value::Float(n) if n.fract() == 0.0 && n.abs() < 9e15 => Ok(Key::Int(n as i64)),
            Value::Float(n) => Ok(Key::Float(n.to_bits())),
            Value::Bool(b) => Ok(Key::Bool(b)),
            Value::Str(s) => Ok(Key::Str(s)),
            Value::Nil | Value::Table(_) => Err(Malformed),
        }
    }
}

/// Text aus dem Spielstand als UTF-8; ungültige Bytes werden zum Ersatzzeichen.
pub fn utf8(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn unquote(token: &[u8]) -> Vec<u8> {
    let inner = &token[1..token.len() - 1];
    let mut out = Vec::with_capacity(inner.len());
    let mut i = 0;
    while i < inner.len() {
        if inner[i] != b'\\' {
            out.push(inner[i]);
            i += 1;
            continue;
        }
        let digits = inner[i + 1..].iter().take(3).take_while(|b| b.is_ascii_digit()).count();
        if digits > 0 {
            let n = inner[i + 1..i + 1 + digits].iter().fold(0u32, |n, b| n * 10 + u32::from(b - b'0'));
            out.push(u8::try_from(n).unwrap_or(b'?'));
            i += 1 + digits;
            continue;
        }
        out.push(match inner[i + 1] {
            b'n' => b'\n',
            b't' => b'\t',
            b'r' => b'\r',
            b'a' => 7,
            b'b' => 8,
            b'f' => 12,
            b'v' => 11,
            other => other,
        });
        i += 2;
    }
    out
}

fn number(token: &[u8]) -> Result<Value, Malformed> {
    let text = std::str::from_utf8(token).map_err(|_| Malformed)?;
    if !text.starts_with(|c: char| c == '-' || c.is_ascii_digit()) {
        return Err(Malformed);
    }
    match text.parse() {
        Ok(n) => Ok(Value::Int(n)),
        Err(_) => text.parse().map(Value::Float).map_err(|_| Malformed),
    }
}

struct Reader<'a> {
    tokens: Vec<&'a [u8]>,
    pos: usize,
}

impl<'a> Reader<'a> {
    fn peek(&self) -> Result<&'a [u8], Malformed> {
        self.tokens.get(self.pos).copied().ok_or(Malformed)
    }

    fn is_assignment(&self) -> bool {
        self.tokens.get(self.pos + 1) == Some(&&b"="[..])
    }

    fn value(&mut self, depth: usize) -> Result<Value, Malformed> {
        if depth > MAX_DEPTH {
            return Err(Malformed);
        }
        let token = self.peek()?;
        self.pos += 1;
        match token {
            b"{" => self.table(depth),
            b"true" => Ok(Value::Bool(true)),
            b"false" => Ok(Value::Bool(false)),
            b"nil" => Ok(Value::Nil),
            _ if token[0] == b'"' => Ok(Value::Str(unquote(token))),
            _ => number(token),
        }
    }

    fn table(&mut self, depth: usize) -> Result<Value, Malformed> {
        let mut table = Table::new();
        let mut index = 1;
        while self.peek()? != b"}" {
            let token = self.peek()?;
            if token == b"[" {
                self.pos += 1;
                let key = self.value(depth + 1)?;
                self.pos += 2; // ] =
                let value = self.value(depth + 1)?;
                table.insert(key.into_key()?, value);
            } else if self.is_assignment() && (token[0].is_ascii_alphabetic() || token[0] == b'_') {
                self.pos += 2;
                let value = self.value(depth + 1)?;
                table.insert(Key::Str(token.to_vec()), value);
            } else {
                let value = self.value(depth + 1)?;
                table.insert(Key::Int(index), value);
                index += 1;
            }
            if matches!(self.peek()?, b"," | b";") {
                self.pos += 1;
            }
        }
        self.pos += 1;
        Ok(Value::Table(table))
    }
}

/// Liest die `Name = { ... }`-Blöcke einer SavedVariables-Datei.
pub fn parse(text: &[u8]) -> Result<Value, Malformed> {
    let tokens = TOKEN.captures_iter(text).filter_map(|c| c.get(1)).map(|m| m.as_bytes()).collect();
    let mut reader = Reader { tokens, pos: 0 };
    let mut out = Table::new();
    while let Ok(name) = reader.peek() {
        if reader.is_assignment() {
            reader.pos += 2;
            let value = reader.value(0)?;
            out.insert(Key::Str(name.to_vec()), value);
        } else {
            reader.pos += 1;
        }
    }
    Ok(Value::Table(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_values_lists_and_comments() {
        let v = parse(b"A = {\n\t[\"n\"] = -1.5, list = { \"a\", 2, true, -- Kommentar\n\t},\n}\nB = nil\n").unwrap();
        assert_eq!(v.get("A").get("n"), &Value::Float(-1.5));
        let list = v.get("A").get("list").as_table().unwrap();
        assert_eq!(list[&Key::Int(1)], Value::Str(b"a".to_vec()));
        assert_eq!(list[&Key::Int(3)], Value::Bool(true));
        assert_eq!(v.get("B"), &Value::Nil);
    }

    #[test]
    fn unquotes_bytes_and_escapes() {
        let v = parse(br#"A = "\195\164\n\"\\ \999""#).unwrap();
        assert_eq!(v.get("A").as_str().unwrap(), b"\xc3\xa4\n\"\\ ?");
    }

    #[test]
    fn broken_files_are_errors_not_panics() {
        let whole = br#"A = { ["a"] = { 1, "x\"y" }, [2] = nil, b = true }"#;
        assert!(parse(whole).is_ok());
        for cut in 5..whole.len() - 1 {
            assert_eq!(parse(&whole[..cut]), Err(Malformed), "nach {cut} Bytes");
        }
        assert_eq!(parse(&[b"A = ".as_slice(), &b"{".repeat(100_000)].concat()), Err(Malformed));
        assert_eq!(parse(b"A = { kaputt"), Err(Malformed));
    }
}
