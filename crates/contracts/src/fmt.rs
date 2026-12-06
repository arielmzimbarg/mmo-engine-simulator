//! `fmt`: rewrite a loosely written contract file into the strict canonical form.
//!
//! The strict loader ([`crate::format`], [`crate::dataset`], [`crate::events`])
//! is unchanged: fmt is a separate, forgiving front end whose output must then
//! pass the strict loader. What fmt accepts and fixes:
//!
//! - CRLF line endings, a missing final newline, a UTF-8 byte order mark, tabs,
//!   trailing spaces, missing or repeated blank lines;
//! - a missing `contracts <version> <kind>` header (inferred from the file name)
//!   and extra spaces in it;
//! - `[ id ]`, `key=value`, `key   =  value`, repeated spaces inside values;
//! - keys in any order within a record (repeated keys such as `entry` keep their
//!   relative order, which is significant), records in any order (sorted by id);
//! - non-canonical numbers: `+5`, `007`, `-0`, `0.50`, `.5`; `True`/`WEAPON` in
//!   fields whose values are a fixed word list;
//! - event lines with extra spaces, `key = value`, keys in any order;
//! - comments anywhere: they are moved to the top of the file, in order (the
//!   strict format allows comments only there), and fmt says so in a note.
//!
//! What fmt does not guess: ids (case and spelling are kept, so references
//! stay what they were), text values other than spacing, unknown keys, a
//! different contracts version, duplicate records. Those are errors, reported at
//! the line of the original file.

use crate::CONTRACTS_VERSION;
use crate::dataset::DataSet;
use crate::error::ContractError;
use crate::events::parse_events;
use crate::format::parse_blocks;
use crate::spec::{EVENT_SPECS, EVENTS_FILE, EVENTS_KIND, FieldSpec, RECORD_SPECS, RecordSpec};
use game_core::Fixed;
use std::collections::BTreeMap;

/// The canonical text of one file, and how to get back to the original.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Formatted {
    pub text: String,
    /// `origin[i]` is the original line of line `i + 1` of `text`.
    pub origin: Vec<usize>,
    /// What fmt changed that is worth telling the author (moved comments,
    /// inferred header). Whitespace and ordering fixes are not listed.
    pub notes: Vec<String>,
}

impl Formatted {
    /// Re-point an error found in `text` at the original file's line.
    pub fn map_error(&self, mut e: ContractError) -> ContractError {
        if e.line >= 1
            && let Some(&orig) = self.origin.get(e.line - 1)
        {
            e.line = orig;
        }
        e
    }
}

/// What kind of contract file a file name is.
#[derive(Copy, Clone, Debug)]
pub enum FileKind {
    Records(&'static RecordSpec),
    Events,
}

impl FileKind {
    pub fn kind(self) -> &'static str {
        match self {
            FileKind::Records(s) => s.kind,
            FileKind::Events => EVENTS_KIND,
        }
    }

    pub fn from_kind(kind: &str) -> Option<FileKind> {
        if kind == EVENTS_KIND {
            return Some(FileKind::Events);
        }
        RECORD_SPECS.iter().find(|s| s.kind == kind).map(|s| FileKind::Records(s))
    }

    /// By base name (`items.txt`, ...).
    pub fn from_file_name(name: &str) -> Option<FileKind> {
        if name == EVENTS_FILE {
            return Some(FileKind::Events);
        }
        RECORD_SPECS.iter().find(|s| s.file == name).map(|s| FileKind::Records(s))
    }
}

/// One cleaned line: original 1-based number and text without trailing space.
struct Line {
    n: usize,
    text: String,
}

fn clean_lines(text: &str) -> Vec<Line> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut v: Vec<Line> = text
        .split('\n')
        .enumerate()
        .map(|(i, l)| Line { n: i + 1, text: l.replace('\t', " ").trim_end().to_string() })
        .collect();
    if text.ends_with('\n') {
        v.pop();
    }
    v
}

/// `#foo` -> `# foo`; `#` stays.
fn clean_comment(t: &str) -> String {
    let body = t.trim_start().trim_start_matches('#').trim();
    if body.is_empty() { "#".to_string() } else { format!("# {body}") }
}

fn collapse_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Canonical spelling of one value token, if it is a number written loosely.
/// Anything that is not a number is returned unchanged (the strict loader judges it).
pub fn canonical_number(tok: &str) -> String {
    let (neg, body) = match tok.as_bytes().first() {
        Some(b'-') => (true, &tok[1..]),
        Some(b'+') => (false, &tok[1..]),
        _ => (false, tok),
    };
    let is_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if is_digits(body) {
        let digits = body.trim_start_matches('0');
        let digits = if digits.is_empty() { "0" } else { digits };
        return if neg && digits != "0" { format!("-{digits}") } else { digits.to_string() };
    }
    if let Some((i, f)) = body.split_once('.') {
        let int_ok = i.is_empty() || is_digits(i);
        let frac_ok = f.is_empty() || is_digits(f);
        if int_ok && frac_ok && !(i.is_empty() && f.is_empty()) {
            let i = if i.is_empty() { "0" } else { i };
            // Trailing zeros carry no value, even past the scale's 4 decimals.
            let f = f.trim_end_matches('0');
            let f = if f.is_empty() { "0" } else { f };
            let sign = if neg { "-" } else { "" };
            if let Ok(v) = Fixed::parse(&format!("{sign}{i}.{f}")) {
                return v.to_string();
            }
        }
    }
    tok.to_string()
}

/// Normalize one value according to its field spec.
fn clean_value(spec: &FieldSpec, value: &str) -> String {
    if spec.value == "text" {
        return collapse_spaces(value);
    }
    let words: Vec<&str> = if spec.value.contains('|') && !spec.value.contains(' ') {
        spec.value.split('|').collect()
    } else {
        Vec::new()
    };
    value
        .split_whitespace()
        .map(|tok| {
            let lower = tok.to_ascii_lowercase();
            if words.contains(&lower.as_str()) { lower } else { canonical_number(tok) }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parse a loose header line: `contracts <version> <kind>` with any spacing.
fn loose_header(t: &str) -> Option<(String, String)> {
    let toks: Vec<&str> = t.split_whitespace().collect();
    match toks.as_slice() {
        [c, v, k] if c.eq_ignore_ascii_case("contracts") => Some((canonical_number(v), k.to_string())),
        _ => None,
    }
}

/// Comments and header from the front of a cleaned file. Returns the comments
/// (with original lines), the header line number (0 if inferred) and the kind.
struct Front {
    comments: Vec<(usize, String)>,
    header_line: usize,
    kind: FileKind,
    notes: Vec<String>,
}

fn read_front(file: &str, lines: &[Line], by_name: Option<FileKind>) -> Result<(Front, usize), ContractError> {
    let mut comments = Vec::new();
    let mut notes = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].text.trim_start();
        if t.is_empty() {
            i += 1;
        } else if t.starts_with('#') {
            comments.push((lines[i].n, clean_comment(t)));
            i += 1;
        } else {
            break;
        }
    }
    let header = lines.get(i).and_then(|l| loose_header(&l.text).map(|h| (l.n, h)));
    let (kind, header_line, next) = match header {
        Some((n, (v, k))) => {
            if v != CONTRACTS_VERSION.to_string() {
                return Err(ContractError::new(
                    file,
                    n,
                    format!("file is contracts version `{v}`; fmt only rewrites version {CONTRACTS_VERSION} files (it does not migrate)"),
                ));
            }
            let kind = FileKind::from_kind(&k).ok_or_else(|| ContractError::new(file, n, format!("unknown file kind `{k}`")))?;
            if let Some(named) = by_name
                && named.kind() != kind.kind()
            {
                return Err(ContractError::new(file, n, format!("header says `{k}` but the file name says `{}`", named.kind())));
            }
            (kind, n, i + 1)
        }
        None => {
            let kind = by_name.ok_or_else(|| {
                ContractError::new(
                    file,
                    lines.get(i).map_or(1, |l| l.n),
                    "no `contracts <version> <kind>` header, and the file name is not a known contract file",
                )
            })?;
            notes.push(format!("added the missing header `contracts {CONTRACTS_VERSION} {}`", kind.kind()));
            (kind, 0, i)
        }
    };
    Ok((Front { comments, header_line, kind, notes }, next))
}

struct LooseField {
    pos: usize,
    key: &'static str,
    value: String,
    n: usize,
}

struct LooseRecord {
    id: String,
    n: usize,
    fields: Vec<LooseField>,
}

/// Rewrite one file. `file` is used in errors and, if the header is missing,
/// its base name decides the kind. The result is structurally canonical; run
/// [`format_set`] (or the strict loader) for cross-file validation.
pub fn format_text(file: &str, text: &str) -> Result<Formatted, ContractError> {
    let lines = clean_lines(text);
    let base = file.rsplit(['/', '\\']).next().unwrap_or(file);
    let (mut front, next) = read_front(file, &lines, FileKind::from_file_name(base))?;
    let out = match front.kind {
        FileKind::Records(spec) => format_records(file, spec, &lines[next..], &mut front)?,
        FileKind::Events => format_events(file, &lines[next..], &mut front)?,
    };
    // The output must pass the strict structure check; map any error back.
    if let FileKind::Records(spec) = front.kind {
        parse_blocks(file, &out.text, spec).map_err(|e| out.map_error(e))?;
    }
    Ok(out)
}

fn moved_comment(front: &mut Front, n: usize, t: &str) {
    front.comments.push((n, clean_comment(t)));
    front.notes.push(format!("moved the comment on line {n} to the top of the file (comments are only allowed there)"));
}

fn format_records(file: &str, spec: &RecordSpec, lines: &[Line], front: &mut Front) -> Result<Formatted, ContractError> {
    let mut records: Vec<LooseRecord> = Vec::new();
    for l in lines {
        let t = l.text.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with('#') {
            moved_comment(front, l.n, t);
            continue;
        }
        if let Some(inner) = t.strip_prefix('[') {
            let id = inner
                .strip_suffix(']')
                .ok_or_else(|| ContractError::new(file, l.n, format!("`{t}`: record header needs a closing `]`")))?
                .trim();
            crate::ids::validate_slug(id).map_err(|m| ContractError::new(file, l.n, m))?;
            if let Some(prev) = records.iter().find(|r| r.id == id) {
                return Err(ContractError::new(file, l.n, format!("duplicate record `{id}` (first at line {})", prev.n)));
            }
            records.push(LooseRecord { id: id.to_string(), n: l.n, fields: Vec::new() });
            continue;
        }
        if loose_header(t).is_some() {
            return Err(ContractError::new(file, l.n, "a second `contracts` header"));
        }
        let Some(rec) = records.last_mut() else {
            return Err(ContractError::new(file, l.n, format!("expected a `[id]` record header, found `{t}`")));
        };
        let (k, v) = t
            .split_once('=')
            .ok_or_else(|| ContractError::new(file, l.n, format!("expected `key = value`, found `{t}`")))?;
        let k = k.trim();
        let Some(pos) = spec.fields.iter().position(|f| f.key == k) else {
            let allowed: Vec<&str> = spec.fields.iter().map(|f| f.key).collect();
            return Err(ContractError::new(
                file,
                l.n,
                format!("unknown key `{k}` in {} (allowed: {})", spec.kind, allowed.join(", ")),
            ));
        };
        let fs = &spec.fields[pos];
        rec.fields.push(LooseField { pos, key: fs.key, value: clean_value(fs, v), n: l.n });
    }
    // Canonical order: records by id; keys by spec position, stable (keeps the
    // order of repeated keys, which is significant).
    records.sort_by(|a, b| a.id.cmp(&b.id));
    let mut text = String::new();
    let mut origin = Vec::new();
    let mut push = |text: &mut String, line: String, n: usize| {
        text.push_str(&line);
        text.push('\n');
        origin.push(n);
    };
    for (n, c) in &front.comments {
        push(&mut text, c.clone(), *n);
    }
    let header_n = if front.header_line > 0 { front.header_line } else { records.first().map_or(1, |r| r.n) };
    push(&mut text, format!("contracts {CONTRACTS_VERSION} {}", spec.kind), header_n);
    for rec in &mut records {
        rec.fields.sort_by_key(|f| f.pos);
        push(&mut text, String::new(), rec.n.saturating_sub(1).max(1));
        push(&mut text, format!("[{}]", rec.id), rec.n);
        for f in &rec.fields {
            push(&mut text, format!("{} = {}", f.key, f.value), f.n);
        }
    }
    Ok(Formatted { text, origin, notes: std::mem::take(&mut front.notes) })
}

fn format_events(file: &str, lines: &[Line], front: &mut Front) -> Result<Formatted, ContractError> {
    let mut events: Vec<(usize, String)> = Vec::new();
    for l in lines {
        let t = l.text.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with('#') {
            moved_comment(front, l.n, t);
            continue;
        }
        // `k = v` and `k= v` become `k=v`.
        let mut joined = collapse_spaces(t);
        while joined.contains(" =") || joined.contains("= ") {
            joined = joined.replace(" =", "=").replace("= ", "=");
        }
        let toks: Vec<&str> = joined.split(' ').collect();
        let tick = canonical_number(toks[0]);
        let Some(kind) = toks.get(1).map(|k| k.to_ascii_lowercase()) else {
            return Err(ContractError::new(file, l.n, format!("expected `<tick> <kind> key=value ...`, found `{t}`")));
        };
        let Some(spec) = EVENT_SPECS.iter().find(|s| s.kind == kind) else {
            let all: Vec<&str> = EVENT_SPECS.iter().map(|s| s.kind).collect();
            return Err(ContractError::new(file, l.n, format!("unknown event kind `{kind}` (allowed: {})", all.join(", "))));
        };
        let mut fields: Vec<(usize, String)> = Vec::new();
        for tok in &toks[2..] {
            let (k, v) = tok
                .split_once('=')
                .ok_or_else(|| ContractError::new(file, l.n, format!("{kind}: expected `key=value`, found `{tok}`")))?;
            let Some(pos) = spec.fields.iter().position(|f| f.key == k) else {
                return Err(ContractError::new(file, l.n, format!("{kind}: unknown key `{k}`")));
            };
            if fields.iter().any(|(p, _)| *p == pos) {
                return Err(ContractError::new(file, l.n, format!("{kind}: duplicate key `{k}`")));
            }
            fields.push((pos, format!("{k}={}", clean_value(&spec.fields[pos], v))));
        }
        fields.sort_by_key(|(p, _)| *p);
        let mut line = format!("{tick} {kind}");
        for (_, f) in fields {
            line.push(' ');
            line.push_str(&f);
        }
        events.push((l.n, line));
    }
    let mut text = String::new();
    let mut origin = Vec::new();
    for (n, c) in &front.comments {
        text.push_str(c);
        text.push('\n');
        origin.push(*n);
    }
    let header_n = if front.header_line > 0 { front.header_line } else { events.first().map_or(1, |e| e.0) };
    text.push_str(&format!("contracts {CONTRACTS_VERSION} {EVENTS_KIND}\n"));
    origin.push(header_n);
    if let Some((n, _)) = events.first() {
        text.push('\n');
        origin.push(n.saturating_sub(1).max(1));
    }
    for (n, line) in events {
        text.push_str(&line);
        text.push('\n');
        origin.push(n);
    }
    Ok(Formatted { text, origin, notes: std::mem::take(&mut front.notes) })
}

/// Format a whole directory's worth of files (base name -> contents) and
/// validate the result with the strict loader, cross-file references included.
/// Errors point at lines of the original files. The seven record files are
/// required; `events.txt` is optional.
pub fn format_set(texts: &BTreeMap<String, String>) -> Result<BTreeMap<String, Formatted>, Vec<ContractError>> {
    let mut out = BTreeMap::new();
    let mut errors = Vec::new();
    for (name, text) in texts {
        if FileKind::from_file_name(name).is_none() {
            errors.push(ContractError::new(name, 0, "not a contract file name"));
            continue;
        }
        match format_text(name, text) {
            Ok(f) => {
                out.insert(name.clone(), f);
            }
            Err(e) => errors.push(e),
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let strict: BTreeMap<&str, String> = out.iter().map(|(k, f)| (k.as_str(), f.text.clone())).collect();
    let data = DataSet::from_texts(&strict).map_err(|es| {
        es.into_iter()
            .map(|e| match out.get(&e.file) {
                Some(f) => f.map_error(e),
                None => e,
            })
            .collect::<Vec<_>>()
    })?;
    if let Some(f) = out.get(EVENTS_FILE) {
        parse_events(EVENTS_FILE, &f.text, &data).map_err(|e| vec![f.map_error(e)])?;
    }
    Ok(out)
}
