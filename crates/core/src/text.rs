//! Canonical human-readable text for state and action values.
//!
//! [`canon_struct!`](crate::canon_struct) and [`canon_enum!`](crate::canon_enum)
//! generate [`Text`] from the same field and variant lists as the binary
//! encoding, so the text form can't leave a field out either. Every value has
//! exactly one spelling, and the reader accepts only that spelling
//! (`to_text(from_text(s)) == s` whenever `from_text(s)` succeeds).
//!
//! | type | text | example |
//! |---|---|---|
//! | integers, ids of runtime entities | decimal, `-` only for negatives, no leading zeros | `-12` |
//! | `bool` | `true` / `false` | `true` |
//! | `String` | double quotes; escapes `\\` `\"` `\n` `\t` `\r` and `\u{1b}` for other control characters | `"Iron \"Ore\""` |
//! | [`Fixed`] | canonical decimal | `0.25` |
//! | [`Money`] | whole cents | `1250` |
//! | `Vec`, `BTreeSet` | `[a b c]` | `[1 2 3]` |
//! | `BTreeMap` | `{key=value key=value}`, keys ascending | `{1=100 2=0}` |
//! | `Option` | `none` / `some(v)` | `some(3)` |
//! | tuples | `(a b)` | `(4 false)` |
//! | struct | `{field=v field=v}`, declaration order | `{x=3 y=-1}` |
//! | enum | `Variant` or `Variant{field=v ...}` | `Shock{n=2}` |
//!
//! Separators are exactly one space; no other whitespace appears outside strings.

use crate::fixed::Fixed;
use crate::money::Money;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// A type with one canonical text spelling.
pub trait Text: Sized {
    fn write_text(&self, out: &mut String);
    fn read_text(r: &mut TextReader<'_>) -> Result<Self, TextError>;
}

/// Parse failure; `col` is the 1-based character column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextError {
    pub col: usize,
    pub what: String,
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "col {}: {}", self.col, self.what)
    }
}

impl std::error::Error for TextError {}

/// Cursor over text being parsed.
pub struct TextReader<'a> {
    s: &'a str,
    pos: usize,
}

/// Characters that end an atom (a number, word or id).
const DELIMS: &[char] = &[' ', '[', ']', '{', '}', '(', ')', '=', '"'];

impl<'a> TextReader<'a> {
    pub fn new(s: &'a str) -> Self {
        TextReader { s, pos: 0 }
    }

    pub fn error(&self, what: impl Into<String>) -> TextError {
        TextError { col: self.s[..self.pos].chars().count() + 1, what: what.into() }
    }

    /// Error at an earlier byte position (e.g. the start of an atom).
    pub fn error_at(&self, pos: usize, what: impl Into<String>) -> TextError {
        TextError { col: self.s[..pos].chars().count() + 1, what: what.into() }
    }

    /// Current byte position.
    pub fn pos(&self) -> usize {
        self.pos
    }

    pub fn at_end(&self) -> bool {
        self.pos == self.s.len()
    }

    pub fn peek(&self) -> Option<char> {
        self.s[self.pos..].chars().next()
    }

    /// Consume `lit` if it comes next.
    pub fn eat(&mut self, lit: &str) -> bool {
        if self.s[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            true
        } else {
            false
        }
    }

    pub fn expect(&mut self, lit: &str) -> Result<(), TextError> {
        if self.eat(lit) {
            return Ok(());
        }
        let found = match self.peek() {
            None => "end of text".to_string(),
            Some(c) => format!("`{c}`"),
        };
        Err(self.error(format!("expected `{lit}`, found {found}")))
    }

    /// The next atom: a non-empty run of characters up to a delimiter.
    /// Returns its start position and text.
    pub fn atom(&mut self, what: &str) -> Result<(usize, &'a str), TextError> {
        let start = self.pos;
        let rest = &self.s[start..];
        let len = rest.find(DELIMS).unwrap_or(rest.len());
        if len == 0 {
            return Err(self.error(format!("expected {what}")));
        }
        self.pos += len;
        Ok((start, &rest[..len]))
    }

    /// Error unless all text was consumed.
    pub fn finish(&self) -> Result<(), TextError> {
        if !self.at_end() {
            return Err(self.error(format!("unexpected `{}` after the value", &self.s[self.pos..])));
        }
        Ok(())
    }

    /// Read an atom and convert it; the conversion must round-trip to the same
    /// spelling (that rejects `+1`, `007`, `-0`, `1.50`, ...).
    pub fn canonical_atom<T>(
        &mut self,
        what: &str,
        parse: impl FnOnce(&str) -> Option<T>,
        write: impl FnOnce(&T) -> String,
    ) -> Result<T, TextError> {
        let (at, a) = self.atom(what)?;
        let v = parse(a).ok_or_else(|| self.error_at(at, format!("`{a}` is not {what}")))?;
        let canon = write(&v);
        if canon != a {
            return Err(self.error_at(at, format!("`{a}` is not canonical; write `{canon}`")));
        }
        Ok(v)
    }

    /// `items` separated by single spaces until `close` (the opener is already consumed).
    pub fn list_until(
        &mut self,
        close: &str,
        mut item: impl FnMut(&mut Self) -> Result<(), TextError>,
    ) -> Result<(), TextError> {
        if self.eat(close) {
            return Ok(());
        }
        loop {
            item(self)?;
            if self.eat(close) {
                return Ok(());
            }
            if !self.eat(" ") {
                return Err(self.error(format!("expected ` ` or `{close}`")));
            }
        }
    }
}

/// Text of a value.
pub fn to_text<T: Text>(v: &T) -> String {
    let mut s = String::new();
    v.write_text(&mut s);
    s
}

/// Parse a value that must span the whole string.
pub fn from_text<T: Text>(s: &str) -> Result<T, TextError> {
    let mut r = TextReader::new(s);
    let v = T::read_text(&mut r)?;
    r.finish()?;
    Ok(v)
}

macro_rules! text_int {
    ($($t:ty),*) => {$(
        impl Text for $t {
            fn write_text(&self, out: &mut String) {
                out.push_str(&self.to_string());
            }
            fn read_text(r: &mut TextReader<'_>) -> Result<Self, TextError> {
                r.canonical_atom(concat!("a ", stringify!($t)), |a| a.parse::<$t>().ok(), |v| v.to_string())
            }
        }
    )*};
}
text_int!(u8, u16, u32, u64, i8, i16, i32, i64);

impl Text for bool {
    fn write_text(&self, out: &mut String) {
        out.push_str(if *self { "true" } else { "false" });
    }
    fn read_text(r: &mut TextReader<'_>) -> Result<Self, TextError> {
        r.canonical_atom(
            "`true` or `false`",
            |a| match a {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            },
            |v| v.to_string(),
        )
    }
}

impl Text for String {
    fn write_text(&self, out: &mut String) {
        out.push('"');
        for c in self.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\t' => out.push_str("\\t"),
                '\r' => out.push_str("\\r"),
                c if c.is_control() => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
                c => out.push(c),
            }
        }
        out.push('"');
    }
    fn read_text(r: &mut TextReader<'_>) -> Result<Self, TextError> {
        r.expect("\"")?;
        let mut s = String::new();
        loop {
            let at = r.pos;
            let Some(c) = r.peek() else {
                return Err(r.error("unterminated string"));
            };
            r.pos += c.len_utf8();
            match c {
                '"' => return Ok(s),
                '\\' => {
                    let Some(e) = r.peek() else {
                        return Err(r.error("unterminated string"));
                    };
                    r.pos += e.len_utf8();
                    match e {
                        '"' => s.push('"'),
                        '\\' => s.push('\\'),
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        'r' => s.push('\r'),
                        'u' => {
                            r.expect("{")?;
                            let hex_start = r.pos;
                            let hex: String = r.s[r.pos..].chars().take_while(|c| *c != '}').collect();
                            r.pos += hex.len();
                            r.expect("}")?;
                            let ch = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32);
                            let ok = ch.is_some_and(|ch| {
                                ch.is_control()
                                    && !matches!(ch, '\n' | '\t' | '\r')
                                    && format!("{:x}", ch as u32) == hex
                            });
                            if !ok {
                                return Err(r.error_at(
                                    hex_start,
                                    format!("`\\u{{{hex}}}`: only control characters other than \\n \\t \\r, lowercase hex, no leading zeros"),
                                ));
                            }
                            s.push(ch.expect("checked"));
                        }
                        e => return Err(r.error_at(at, format!("unknown escape `\\{e}`"))),
                    }
                }
                c if c.is_control() => {
                    return Err(r.error_at(at, format!("raw control character {c:?} in string; escape it")));
                }
                c => s.push(c),
            }
        }
    }
}

impl Text for Fixed {
    fn write_text(&self, out: &mut String) {
        out.push_str(&self.to_string());
    }
    fn read_text(r: &mut TextReader<'_>) -> Result<Self, TextError> {
        r.canonical_atom("a fixed-point number", |a| Fixed::parse(a).ok(), |v| v.to_string())
    }
}

impl Text for Money {
    fn write_text(&self, out: &mut String) {
        out.push_str(&self.cents().to_string());
    }
    fn read_text(r: &mut TextReader<'_>) -> Result<Self, TextError> {
        r.canonical_atom(
            "whole cents",
            |a| a.parse::<i64>().ok().map(Money::from_cents),
            |v| v.cents().to_string(),
        )
    }
}

impl<T: Text> Text for Vec<T> {
    fn write_text(&self, out: &mut String) {
        out.push('[');
        for (i, v) in self.iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            v.write_text(out);
        }
        out.push(']');
    }
    fn read_text(r: &mut TextReader<'_>) -> Result<Self, TextError> {
        r.expect("[")?;
        let mut v = Vec::new();
        r.list_until("]", |r| {
            v.push(T::read_text(r)?);
            Ok(())
        })?;
        Ok(v)
    }
}

impl<T: Text + Ord> Text for BTreeSet<T> {
    fn write_text(&self, out: &mut String) {
        out.push('[');
        for (i, v) in self.iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            v.write_text(out);
        }
        out.push(']');
    }
    fn read_text(r: &mut TextReader<'_>) -> Result<Self, TextError> {
        r.expect("[")?;
        let mut s = BTreeSet::new();
        r.list_until("]", |r| {
            let at = r.pos;
            let v = T::read_text(r)?;
            if s.last().is_some_and(|last| v <= *last) {
                return Err(r.error_at(at, "set items must be strictly ascending"));
            }
            s.insert(v);
            Ok(())
        })?;
        Ok(s)
    }
}

impl<K: Text + Ord, V: Text> Text for BTreeMap<K, V> {
    fn write_text(&self, out: &mut String) {
        out.push('{');
        for (i, (k, v)) in self.iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            k.write_text(out);
            out.push('=');
            v.write_text(out);
        }
        out.push('}');
    }
    fn read_text(r: &mut TextReader<'_>) -> Result<Self, TextError> {
        r.expect("{")?;
        let mut m = BTreeMap::new();
        r.list_until("}", |r| {
            let at = r.pos;
            let k = K::read_text(r)?;
            if m.last_key_value().is_some_and(|(last, _)| k <= *last) {
                return Err(r.error_at(at, "map keys must be strictly ascending"));
            }
            r.expect("=")?;
            let v = V::read_text(r)?;
            m.insert(k, v);
            Ok(())
        })?;
        Ok(m)
    }
}

impl<T: Text> Text for Option<T> {
    fn write_text(&self, out: &mut String) {
        match self {
            None => out.push_str("none"),
            Some(v) => {
                out.push_str("some(");
                v.write_text(out);
                out.push(')');
            }
        }
    }
    fn read_text(r: &mut TextReader<'_>) -> Result<Self, TextError> {
        let (at, a) = r.atom("`none` or `some(...)`")?;
        match a {
            "none" => Ok(None),
            "some" => {
                r.expect("(")?;
                let v = T::read_text(r)?;
                r.expect(")")?;
                Ok(Some(v))
            }
            _ => Err(r.error_at(at, format!("expected `none` or `some(...)`, found `{a}`"))),
        }
    }
}

macro_rules! text_tuple {
    ($first:ident $(, $n:ident)*) => {
        impl<$first: Text $(, $n: Text)*> Text for ($first, $($n,)*) {
            #[allow(non_snake_case)]
            fn write_text(&self, out: &mut String) {
                let ($first, $($n,)*) = self;
                out.push('(');
                $first.write_text(out);
                $( out.push(' '); $n.write_text(out); )*
                out.push(')');
            }
            fn read_text(r: &mut TextReader<'_>) -> Result<Self, TextError> {
                r.expect("(")?;
                let v = ($first::read_text(r)?, $({ r.expect(" ")?; $n::read_text(r)? },)*);
                r.expect(")")?;
                Ok(v)
            }
        }
    };
}
text_tuple!(A, B);
text_tuple!(A, B, C);
text_tuple!(A, B, C, D);
