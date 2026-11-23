//! Redbox record text: the Lua table literals stored in `profile.data` `Value` columns, e.g.
//! `{ product_id = 1000 , starring = { "Animated" } , genres = { [1001] = true } , banner_id = nil }`.
//!
//! Goals:
//! * **Byte-exact round trip** of unmodified records: every parsed table keeps its source text and
//!   is written back verbatim until modified through the API (Redbox data has irregular spacing
//!   such as `id =1662`); strings and numbers keep their raw tokens.
//! * **Lenient** where Redbox's own data is not valid Lua: some strings contain unescaped `"`.
//!   A `"` closes a string only if the next non-space character is `,` or `}` (or end of input).
//!
//! Serialization format (matches Redbox/legacy app): `{ ` + fields joined by ` , ` + ` }`.

use std::fmt::{self, Write};

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum Error {
    #[error("unexpected end of input")]
    Eof,
    #[error("unexpected {found:?} at offset {at}, expected {expected}")]
    Unexpected { at: usize, found: char, expected: &'static str },
}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Nil,
    Bool(bool),
    /// Raw numeric token as written (`4`, `4.0`, `-1`, `1.5e3`).
    Num(String),
    /// Raw string contents between the quotes, escapes **not** decoded.
    Str(String),
    Table(Table),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Key {
    /// `name = value`
    Name(String),
    /// `[expr] = value` (raw expression kept as a Value)
    Index(Value),
    /// positional list element
    Positional,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub key: Key,
    pub value: Value,
}

#[derive(Debug, Clone, Default)]
pub struct Table {
    fields: Vec<Field>,
    /// Original source text; cleared by any mutation.
    source: Option<String>,
}

impl PartialEq for Table {
    /// Structural equality (ignores original spelling).
    fn eq(&self, other: &Self) -> bool {
        self.fields == other.fields
    }
}

// ---------------------------------------------------------------- values

impl Value {
    pub fn str(s: &str) -> Value {
        Value::Str(encode_str(s))
    }
    pub fn int(i: i64) -> Value {
        Value::Num(i.to_string())
    }
    pub fn num(f: f64) -> Value {
        Value::Num(format_num(f))
    }

    /// Decoded string value.
    pub fn as_str(&self) -> Option<String> {
        match self {
            Value::Str(raw) => Some(decode_str(raw)),
            _ => None,
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Num(n) => n.parse::<i64>().ok().or_else(|| n.parse::<f64>().ok().map(|f| f as i64)),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Num(n) => n.parse().ok(),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn as_table(&self) -> Option<&Table> {
        match self {
            Value::Table(t) => Some(t),
            _ => None,
        }
    }
    pub fn is_nil(&self) -> bool {
        matches!(self, Value::Nil)
    }

    /// Display form: decoded string, number token, true/false, empty for nil, or the Lua text of a table.
    pub fn display(&self) -> String {
        match self {
            Value::Nil => String::new(),
            Value::Bool(b) => b.to_string(),
            Value::Num(n) => n.clone(),
            Value::Str(raw) => decode_str(raw),
            Value::Table(t) => t.to_string(),
        }
    }
}

fn format_num(f: f64) -> String {
    if f.fract() == 0.0 && f.abs() < 1e15 { format!("{}", f as i64) } else { format!("{f}") }
}

/// Decode Lua-style escapes. Unknown escapes (e.g. `\ ` seen in Redbox data) keep the backslash.
pub fn decode_str(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut it = raw.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('"') => out.push('"'),
            Some('\'') => out.push('\''),
            Some('\\') => out.push('\\'),
            Some(o) => {
                out.push('\\');
                out.push(o);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Encode for storage: escapes `\`, `"`, CR, LF, TAB.
pub fn encode_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------- tables

impl Table {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parse a record (`{ ... }`). Surrounding whitespace is allowed.
    pub fn parse(text: &str) -> Result<Table> {
        let mut p = Parser { s: text.as_bytes(), src: text, i: 0 };
        p.ws();
        let mut t = p.table()?;
        p.ws();
        if p.i != p.s.len() {
            return Err(p.unexpected("end of input"));
        }
        // keep surrounding whitespace (some Redbox rows end with "\r\n\r\n") until modified
        t.source = Some(text.to_string());
        Ok(t)
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.fields.iter().find(|f| matches!(&f.key, Key::Name(n) if n == name)).map(|f| &f.value)
    }

    /// Mutable access to a named field (marks the table modified).
    pub fn get_mut(&mut self, name: &str) -> Option<&mut Value> {
        self.source = None;
        self.fields.iter_mut().find(|f| matches!(&f.key, Key::Name(n) if n == name)).map(|f| &mut f.value)
    }

    /// Set (or append) a named field, preserving field order.
    pub fn set(&mut self, name: &str, value: Value) {
        self.source = None;
        match self.get_mut(name) {
            Some(v) => *v = value,
            None => self.fields.push(Field { key: Key::Name(name.to_string()), value }),
        }
    }

    pub fn fields(&self) -> &[Field] {
        &self.fields
    }

    /// Mutable access to all fields (marks the table modified).
    pub fn fields_mut(&mut self) -> &mut Vec<Field> {
        self.source = None;
        &mut self.fields
    }

    /// True if this table will be written back verbatim.
    pub fn is_pristine(&self) -> bool {
        self.source.is_some()
    }

    pub fn remove(&mut self, name: &str) -> Option<Value> {
        self.source = None;
        let i = self.fields.iter().position(|f| matches!(&f.key, Key::Name(n) if n == name))?;
        Some(self.fields.remove(i).value)
    }

    /// Positional elements (`{ "a" , "b" }` / `{ 1878 }`).
    pub fn list(&self) -> impl Iterator<Item = &Value> {
        self.fields.iter().filter(|f| f.key == Key::Positional).map(|f| &f.value)
    }

    /// `[key] = value` entries (e.g. genres `{ [1001] = true }`).
    pub fn indexed(&self) -> impl Iterator<Item = (&Value, &Value)> {
        self.fields.iter().filter_map(|f| match &f.key {
            Key::Index(k) => Some((k, &f.value)),
            _ => None,
        })
    }

    pub fn push(&mut self, value: Value) {
        self.source = None;
        self.fields.push(Field { key: Key::Positional, value });
    }

    pub fn push_indexed(&mut self, key: Value, value: Value) {
        self.source = None;
        self.fields.push(Field { key: Key::Index(key), value });
    }

    pub fn from_list<I: IntoIterator<Item = Value>>(items: I) -> Table {
        Table { fields: items.into_iter().map(|value| Field { key: Key::Positional, value }).collect(), source: None }
    }
}

impl fmt::Display for Table {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(src) = &self.source {
            return f.write_str(src);
        }
        if self.fields.is_empty() {
            return f.write_str("{  }");
        }
        f.write_str("{ ")?;
        for (i, fld) in self.fields.iter().enumerate() {
            if i > 0 {
                f.write_str(" , ")?;
            }
            match &fld.key {
                Key::Name(n) => write!(f, "{n} = ")?,
                Key::Index(k) => {
                    f.write_char('[')?;
                    write_value(f, k)?;
                    f.write_str("] = ")?;
                }
                Key::Positional => {}
            }
            write_value(f, &fld.value)?;
        }
        f.write_str(" }")
    }
}

fn write_value(f: &mut fmt::Formatter<'_>, v: &Value) -> fmt::Result {
    match v {
        Value::Nil => f.write_str("nil"),
        Value::Bool(b) => f.write_str(if *b { "true" } else { "false" }),
        Value::Num(n) => f.write_str(n),
        Value::Str(raw) => write!(f, "\"{raw}\""),
        Value::Table(t) => write!(f, "{t}"),
    }
}

// ---------------------------------------------------------------- parser

struct Parser<'a> {
    s: &'a [u8],
    src: &'a str,
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }
    fn unexpected(&self, expected: &'static str) -> Error {
        match self.src[self.i..].chars().next() {
            Some(found) => Error::Unexpected { at: self.i, found, expected },
            None => Error::Eof,
        }
    }
    fn expect(&mut self, c: u8, what: &'static str) -> Result<()> {
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(self.unexpected(what))
        }
    }

    fn table(&mut self) -> Result<Table> {
        let start = self.i;
        self.expect(b'{', "'{'")?;
        let mut t = Table::new();
        loop {
            self.ws();
            match self.peek() {
                None => return Err(Error::Eof),
                Some(b'}') => {
                    self.i += 1;
                    t.source = Some(self.src[start..self.i].to_string());
                    return Ok(t);
                }
                _ => {}
            }
            t.fields.push(self.field()?);
            self.ws();
            match self.peek() {
                Some(b',') | Some(b';') => self.i += 1,
                Some(b'}') => {}
                None => return Err(Error::Eof),
                _ => return Err(self.unexpected("',' or '}'")),
            }
        }
    }

    fn field(&mut self) -> Result<Field> {
        if self.peek() == Some(b'[') {
            self.i += 1;
            self.ws();
            let k = self.value()?;
            self.ws();
            self.expect(b']', "']'")?;
            self.ws();
            self.expect(b'=', "'='")?;
            self.ws();
            return Ok(Field { key: Key::Index(k), value: self.value()? });
        }
        // name = value ?
        let save = self.i;
        if let Some(name) = self.ident() {
            self.ws();
            if self.peek() == Some(b'=') {
                self.i += 1;
                self.ws();
                return Ok(Field { key: Key::Name(name), value: self.value()? });
            }
        }
        self.i = save;
        Ok(Field { key: Key::Positional, value: self.value()? })
    }

    fn ident(&mut self) -> Option<String> {
        let start = self.i;
        match self.peek() {
            Some(c) if c.is_ascii_alphabetic() || c == b'_' => self.i += 1,
            _ => return None,
        }
        while matches!(self.peek(), Some(c) if c.is_ascii_alphanumeric() || c == b'_') {
            self.i += 1;
        }
        Some(self.src[start..self.i].to_string())
    }

    fn value(&mut self) -> Result<Value> {
        match self.peek() {
            None => Err(Error::Eof),
            Some(b'{') => Ok(Value::Table(self.table()?)),
            Some(b'"') => self.string(),
            Some(c) if c == b'-' || c == b'.' || c.is_ascii_digit() => self.number(),
            Some(_) => {
                let save = self.i;
                match self.ident().as_deref() {
                    Some("nil") => Ok(Value::Nil),
                    Some("true") => Ok(Value::Bool(true)),
                    Some("false") => Ok(Value::Bool(false)),
                    _ => {
                        self.i = save;
                        Err(self.unexpected("value"))
                    }
                }
            }
        }
    }

    fn number(&mut self) -> Result<Value> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        while matches!(self.peek(), Some(c) if c.is_ascii_alphanumeric() || c == b'.' || c == b'+' || c == b'-') {
            // allow exponents like 1e-5 / 1E+3 but stop at a separator
            let c = self.s[self.i];
            if (c == b'+' || c == b'-') && !matches!(self.s.get(self.i - 1), Some(b'e') | Some(b'E')) {
                break;
            }
            self.i += 1;
        }
        let tok = &self.src[start..self.i];
        if tok.parse::<f64>().is_err() && !tok.starts_with("0x") {
            self.i = start;
            return Err(self.unexpected("number"));
        }
        Ok(Value::Num(tok.to_string()))
    }

    /// Lenient string. Redbox data contains unescaped and double-escaped quotes inside strings,
    /// so an unescaped `"` only closes the string if what follows is structurally plausible:
    /// end of input, `}` / `]`, or a separator (`,` / `;`) followed by something that can start
    /// the next field or close the table.
    fn string(&mut self) -> Result<Value> {
        self.i += 1; // opening quote
        let start = self.i;
        loop {
            match self.peek() {
                None => return Err(Error::Eof),
                Some(b'\\') => self.i += 2,
                Some(b'"') if self.closes_here(self.i + 1) => {
                    let raw = self.src[start..self.i].to_string();
                    self.i += 1;
                    return Ok(Value::Str(raw));
                }
                Some(_) => self.i += 1,
            }
        }
    }

    fn skip_ws_from(&self, mut j: usize) -> usize {
        while j < self.s.len() && self.s[j].is_ascii_whitespace() {
            j += 1;
        }
        j
    }

    fn closes_here(&self, after: usize) -> bool {
        let j = self.skip_ws_from(after);
        match self.s.get(j) {
            None | Some(b'}') | Some(b']') => true,
            Some(b',') | Some(b';') => self.starts_field(self.skip_ws_from(j + 1)),
            _ => false,
        }
    }

    /// Could a field (or the closing brace) start at `j`?
    fn starts_field(&self, j: usize) -> bool {
        let Some(&c) = self.s.get(j) else { return false };
        match c {
            b'}' | b'"' | b'{' | b'[' => true,
            b'-' | b'0'..=b'9' => {
                // number followed by a separator/close
                let mut k = j + 1;
                while k < self.s.len() && (self.s[k].is_ascii_alphanumeric() || self.s[k] == b'.') {
                    k += 1;
                }
                matches!(self.s.get(self.skip_ws_from(k)), None | Some(b',') | Some(b'}') | Some(b';'))
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let mut k = j;
                while k < self.s.len() && (self.s[k].is_ascii_alphanumeric() || self.s[k] == b'_') {
                    k += 1;
                }
                let word = &self.s[j..k];
                let next = self.s.get(self.skip_ws_from(k)).copied();
                next == Some(b'=')
                    || (matches!(word, b"nil" | b"true" | b"false") && matches!(next, None | Some(b',') | Some(b'}') | Some(b';')))
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_access() {
        let src = r#"{ product_id = 1000 , stars = 1 , starring = { "Animated" , "B \"x\"" } , genres = { [1001] = true , [1004] = true } , box_office_gross = 0.5 , banner_id = nil , directors = {  } , d = "a\r\nb" }"#;
        let t = Table::parse(src).unwrap();
        assert_eq!(t.to_string(), src);
        assert_eq!(t.get("product_id").unwrap().as_i64(), Some(1000));
        assert_eq!(t.get("box_office_gross").unwrap().as_f64(), Some(0.5));
        assert!(t.get("banner_id").unwrap().is_nil());
        let starring: Vec<_> = t.get("starring").unwrap().as_table().unwrap().list().map(|v| v.as_str().unwrap()).collect();
        assert_eq!(starring, ["Animated", "B \"x\""]);
        let genres: Vec<_> = t.get("genres").unwrap().as_table().unwrap().indexed().map(|(k, _)| k.as_i64().unwrap()).collect();
        assert_eq!(genres, [1001, 1004]);
        assert_eq!(t.get("d").unwrap().as_str().unwrap(), "a\r\nb");
    }

    #[test]
    fn lenient_unescaped_quotes() {
        let src = r#"{ a = "" , description = ""both hilarious; and" more" , b = 1 , c = "the \\"3:10\\", a train" , d = "x" }"#;
        let t = Table::parse(src).unwrap();
        assert_eq!(t.to_string(), src);
        assert_eq!(t.get("description").unwrap().as_str().unwrap(), r#""both hilarious; and" more"#);
        assert_eq!(t.get("b").unwrap().as_i64(), Some(1));
        assert_eq!(t.get("d").unwrap().as_str().unwrap(), "x");
    }

    #[test]
    fn edit_and_encode() {
        let mut t = Table::parse("{}").unwrap();
        assert_eq!(t.to_string(), "{}");
        let mut odd = Table::parse("{ a = 1 , b =2 }").unwrap();
        assert_eq!(odd.to_string(), "{ a = 1 , b =2 }");
        odd.set("a", Value::int(3));
        assert_eq!(odd.to_string(), "{ a = 3 , b = 2 }");
        t.set("long_name", Value::str("Tab\tQuote\" Back\\"));
        t.set("n", Value::int(5));
        assert_eq!(t.to_string(), r#"{ long_name = "Tab\tQuote\" Back\\" , n = 5 }"#);
        assert_eq!(Table::new().to_string(), "{  }");
        assert_eq!(decode_str(r"monsters\ and"), r"monsters\ and");
    }
}
