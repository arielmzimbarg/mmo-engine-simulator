//! The text format shared by all contract files.
//!
//! ```text
//! # Optional comment lines, only at the very top.
//! contracts 0 items
//!
//! [iron_ore]
//! name = Iron Ore
//! kind = material
//!
//! [iron_sword]
//! ...
//! ```
//!
//! The format is strict so that every valid file has exactly one spelling and
//! loads then writes back byte-identically: LF line endings, a final newline,
//! no tabs or trailing spaces, exactly one blank line before each `[id]`, records
//! sorted by id, keys in spec order written as `key = value`, canonical numbers.

use crate::CONTRACTS_VERSION;
use crate::error::ContractError;
use crate::ids::validate_slug;
use crate::spec::{FieldSpec, RecordSpec};
use game_core::{Fixed, Money};
use std::collections::BTreeSet;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Field {
    pub key: String,
    pub value: String,
    pub line: usize,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Record {
    pub id: String,
    pub line: usize,
    pub fields: Vec<Field>,
}

impl Record {
    /// The single field with this key (presence already validated against the spec).
    pub fn one(&self, key: &str) -> &Field {
        self.fields.iter().find(|f| f.key == key).unwrap_or_else(|| panic!("validated key `{key}` missing"))
    }

    pub fn many<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a Field> + 'a {
        self.fields.iter().filter(move |f| f.key == key)
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Document {
    pub comments: Vec<String>,
    pub records: Vec<Record>,
}

/// Split into lines, enforcing LF endings, a final newline, no tabs and no
/// trailing whitespace. Line `i` of the result is line `i + 1` of the file.
pub fn split_lines<'a>(file: &str, text: &'a str) -> Result<Vec<&'a str>, ContractError> {
    if text.is_empty() {
        return Err(ContractError::new(file, 1, "empty file; expected a `contracts` header"));
    }
    let Some(body) = text.strip_suffix('\n') else {
        return Err(ContractError::new(file, text.split('\n').count(), "file must end with a newline"));
    };
    let lines: Vec<&str> = body.split('\n').collect();
    for (i, l) in lines.iter().enumerate() {
        let n = i + 1;
        if l.contains('\r') {
            return Err(ContractError::new(file, n, "carriage return found; use LF line endings"));
        }
        if l.contains('\t') {
            return Err(ContractError::new(file, n, "tab character; use spaces"));
        }
        if l.ends_with(' ') {
            return Err(ContractError::new(file, n, "trailing whitespace"));
        }
        if let Some(c) = l.chars().find(|c| c.is_control()) {
            return Err(ContractError::new(file, n, format!("control character {c:?}")));
        }
    }
    Ok(lines)
}

/// Read top comments and the `contracts <version> <kind>` header.
/// Returns the comments and the index of the header line.
pub fn parse_header(file: &str, lines: &[&str], kind: &str) -> Result<(Vec<String>, usize), ContractError> {
    let mut comments = Vec::new();
    let mut i = 0;
    while i < lines.len() && lines[i].starts_with('#') {
        let c = lines[i];
        if c != "#" && !c.starts_with("# ") {
            return Err(ContractError::new(file, i + 1, "comment must be `#` or start with `# `"));
        }
        comments.push(c.to_string());
        i += 1;
    }
    let expected = format!("contracts {CONTRACTS_VERSION} {kind}");
    let Some(&h) = lines.get(i) else {
        return Err(ContractError::new(file, i + 1, format!("missing header `{expected}`")));
    };
    if h != expected {
        let parts: Vec<&str> = h.split(' ').collect();
        let msg = match parts.as_slice() {
            ["contracts", v, _] if *v != CONTRACTS_VERSION.to_string() => {
                format!("file is contracts version `{v}`; this build reads version {CONTRACTS_VERSION}")
            }
            ["contracts", _, k] => format!("file kind is `{k}`, expected `{kind}`"),
            _ => format!("expected header `{expected}`, found `{h}`"),
        };
        return Err(ContractError::new(file, i + 1, msg));
    }
    Ok((comments, i))
}

/// Parse a block file and check its structure against `spec` (keys, order, counts).
pub fn parse_blocks(file: &str, text: &str, spec: &RecordSpec) -> Result<Document, ContractError> {
    let lines = split_lines(file, text)?;
    let (comments, header) = parse_header(file, &lines, spec.kind)?;
    let err = |n: usize, m: String| ContractError::new(file, n, m);
    let mut records: Vec<Record> = Vec::new();
    let mut i = header + 1;
    while i < lines.len() {
        if !lines[i].is_empty() {
            let msg = if lines[i].starts_with('#') {
                "comments are only allowed at the top of the file".to_string()
            } else {
                format!("expected a blank line before the next `[id]`, found `{}`", lines[i])
            };
            return Err(err(i + 1, msg));
        }
        i += 1;
        let n = i + 1;
        let Some(&h) = lines.get(i) else {
            return Err(err(i, "blank line at end of file".into()));
        };
        if h.is_empty() {
            return Err(err(n, "more than one blank line".into()));
        }
        if h.starts_with('#') {
            return Err(err(n, "comments are only allowed at the top of the file".into()));
        }
        let id = h
            .strip_prefix('[')
            .and_then(|r| r.strip_suffix(']'))
            .ok_or_else(|| err(n, format!("expected a `[id]` record header, found `{h}`")))?;
        validate_slug(id).map_err(|m| err(n, m))?;
        if let Some(prev) = records.last() {
            if id == prev.id {
                return Err(err(n, format!("duplicate record `{id}` (first at line {})", prev.line)));
            }
            if id < prev.id.as_str() {
                return Err(err(n, format!("record `{id}` is out of order: ids must be sorted, and it comes after `{}`", prev.id)));
            }
        }
        let mut rec = Record { id: id.to_string(), line: n, fields: Vec::new() };
        i += 1;
        while i < lines.len() && !lines[i].is_empty() {
            rec.fields.push(parse_field_line(file, i + 1, lines[i])?);
            i += 1;
        }
        check_keys(file, spec, &rec)?;
        records.push(rec);
    }
    Ok(Document { comments, records })
}

fn parse_field_line(file: &str, n: usize, l: &str) -> Result<Field, ContractError> {
    let err = |m: String| ContractError::new(file, n, m);
    if l.starts_with('#') {
        return Err(err("comments are only allowed at the top of the file".into()));
    }
    if l.starts_with('[') {
        return Err(err("expected a blank line before the next `[id]`".into()));
    }
    let (key, value) = l.split_once(" = ").ok_or_else(|| err(format!("expected `key = value`, found `{l}`")))?;
    if key.ends_with(' ') {
        return Err(err(format!("extra space before `=`; write `{} = value`", key.trim_end())));
    }
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
        return Err(err(format!("bad key `{key}`; keys are lowercase a-z and _")));
    }
    if value.starts_with(' ') {
        return Err(err(format!("extra space after `{key} =`")));
    }
    if value.contains("  ") {
        return Err(err(format!("double space in value of `{key}`")));
    }
    Ok(Field { key: key.to_string(), value: value.to_string(), line: n })
}

/// Keys must follow spec order; required keys present; only repeatable keys repeat.
fn check_keys(file: &str, spec: &RecordSpec, rec: &Record) -> Result<(), ContractError> {
    let fields = spec.fields;
    let mut pos: Option<usize> = None;
    for f in &rec.fields {
        let err = |m: String| ContractError::new(file, f.line, m);
        let Some(p) = fields.iter().position(|s| s.key == f.key) else {
            let allowed: Vec<&str> = fields.iter().map(|s| s.key).collect();
            return Err(err(format!("unknown key `{}` in {} (allowed: {})", f.key, spec.kind, allowed.join(", "))));
        };
        match pos {
            Some(q) if p < q => {
                return Err(err(format!("key `{}` must come before `{}`", f.key, fields[q].key)));
            }
            Some(q) if p == q => {
                if !fields[p].count.repeats() {
                    return Err(err(format!("duplicate key `{}`", f.key)));
                }
            }
            _ => {
                let from = pos.map_or(0, |q| q + 1);
                if let Some(missing) = fields[from..p].iter().find(|s| s.count.required()) {
                    if let Some(later) = rec.fields.iter().find(|g| g.key == missing.key) {
                        return Err(err(format!(
                            "key `{}` is out of order: `{}` (line {}) must come before it",
                            f.key, missing.key, later.line
                        )));
                    }
                    return Err(err(format!("missing key `{}` (expected before `{}`)", missing.key, f.key)));
                }
            }
        }
        pos = Some(p);
    }
    let from = pos.map_or(0, |q| q + 1);
    if let Some(missing) = fields[from..].iter().find(|s| s.count.required()) {
        return Err(ContractError::new(file, rec.line, format!("record `{}` is missing key `{}`", rec.id, missing.key)));
    }
    Ok(())
}

/// Write a block file. Inverse of [`parse_blocks`] for every valid file.
pub fn write_blocks(spec: &RecordSpec, comments: &[String], records: &[(String, Vec<(&'static str, String)>)]) -> String {
    let mut s = String::new();
    for c in comments {
        s.push_str(c);
        s.push('\n');
    }
    s.push_str(&format!("contracts {CONTRACTS_VERSION} {}\n", spec.kind));
    for (id, fields) in records {
        s.push_str(&format!("\n[{id}]\n"));
        for (k, v) in fields {
            debug_assert!(spec.fields.iter().any(|f| f.key == *k), "writer emitted unknown key {k}");
            s.push_str(&format!("{k} = {v}\n"));
        }
    }
    s
}

/// One value (or one part of a multi-part value), with where it came from.
#[derive(Copy, Clone, Debug)]
pub struct Val<'a> {
    pub file: &'a str,
    pub line: usize,
    /// `key` or `key.part` for error messages.
    pub what: &'a str,
    pub text: &'a str,
}

/// IDs known to exist, for reference checks.
#[derive(Clone, Default, Debug)]
pub struct Known {
    pub characters: BTreeSet<String>,
    pub items: BTreeSet<String>,
    pub enemies: BTreeSet<String>,
    pub drops: BTreeSet<String>,
    pub recipes: BTreeSet<String>,
    pub regions: BTreeSet<String>,
}

fn canonical_uint(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && (s == "0" || !s.starts_with('0'))
}

impl<'a> Val<'a> {
    pub fn of(file: &'a str, f: &'a Field) -> Val<'a> {
        Val { file, line: f.line, what: &f.key, text: &f.value }
    }

    pub fn err(&self, m: impl Into<String>) -> ContractError {
        ContractError::new(self.file, self.line, format!("{}: {}", self.what, m.into()))
    }

    /// Split into exactly `names.len()` space-separated parts.
    pub fn parts(&self, names: &'a [&'a str]) -> Result<Vec<Val<'a>>, ContractError> {
        let toks: Vec<&str> = self.text.split(' ').collect();
        if toks.len() != names.len() {
            return Err(self.err(format!("expected {} parts `<{}>`, found {}", names.len(), names.join("> <"), toks.len())));
        }
        Ok(toks.into_iter().zip(names).map(|(t, n)| Val { what: n, text: t, ..*self }).collect())
    }

    pub fn text(&self) -> Result<String, ContractError> {
        if self.text.is_empty() {
            return Err(self.err("empty text"));
        }
        Ok(self.text.to_string())
    }

    pub fn u64(&self) -> Result<u64, ContractError> {
        if !canonical_uint(self.text) {
            return Err(self.err(format!("`{}` is not a whole number (digits only, no leading zeros)", self.text)));
        }
        self.text.parse().map_err(|_| self.err(format!("`{}` is too large", self.text)))
    }

    pub fn u32_in(&self, lo: u32, hi: u32) -> Result<u32, ContractError> {
        let v = self.u64()?;
        if v < lo as u64 || v > hi as u64 {
            let range = if hi == u32::MAX { format!(">= {lo}") } else { format!("{lo}..={hi}") };
            return Err(self.err(format!("{v} is out of range (must be {range})")));
        }
        Ok(v as u32)
    }

    pub fn u32(&self) -> Result<u32, ContractError> {
        self.u32_in(0, u32::MAX)
    }

    pub fn i64(&self) -> Result<i64, ContractError> {
        let (neg, digits) = match self.text.strip_prefix('-') {
            Some(d) => (true, d),
            None => (false, self.text),
        };
        if !canonical_uint(digits) || (neg && digits == "0") {
            return Err(self.err(format!("`{}` is not a canonical integer (digits, optional leading `-`, no leading zeros, no `+`)", self.text)));
        }
        self.text.parse().map_err(|_| self.err(format!("`{}` is out of range", self.text)))
    }

    pub fn i32(&self) -> Result<i32, ContractError> {
        let v = self.i64()?;
        i32::try_from(v).map_err(|_| self.err(format!("{v} is out of range for i32")))
    }

    /// Money in cents, >= 0.
    pub fn cents(&self) -> Result<Money, ContractError> {
        let v = self.i64()?;
        if v < 0 {
            return Err(self.err(format!("{v} cents is negative")));
        }
        Ok(Money::from_cents(v))
    }

    /// Fixed-point fraction in 0..=1, canonical text.
    pub fn fraction(&self) -> Result<Fixed, ContractError> {
        let v = Fixed::parse(self.text).map_err(|m| self.err(m))?;
        if v.to_string() != self.text {
            return Err(self.err(format!("`{}` is not canonical; write `{v}`", self.text)));
        }
        if v < Fixed::ZERO || v > Fixed::ONE {
            return Err(self.err(format!("{v} is out of range (must be 0..=1)")));
        }
        Ok(v)
    }

    pub fn bool(&self) -> Result<bool, ContractError> {
        match self.text {
            "true" => Ok(true),
            "false" => Ok(false),
            t => Err(self.err(format!("`{t}` is not `true` or `false`"))),
        }
    }

    /// A reference to an id that must exist in `known` (a set of `what` ids).
    pub fn reference<T>(
        &self,
        new: fn(&str) -> Result<T, String>,
        known: &BTreeSet<String>,
        kind: &str,
    ) -> Result<T, ContractError> {
        let id = new(self.text).map_err(|m| self.err(m))?;
        if !known.contains(self.text) {
            return Err(self.err(format!("unknown {kind} `{}`", self.text)));
        }
        Ok(id)
    }
}

/// Markdown reference table for a set of fields (used by docs/contracts.md).
pub fn fields_markdown(fields: &[FieldSpec]) -> String {
    let mut s = String::from("| key | value | count | meaning (unit) |\n|---|---|---|---|\n");
    for f in fields {
        s.push_str(&format!("| `{}` | `{}` | {} | {} |\n", f.key, f.value, f.count.label(), f.doc));
    }
    s
}
