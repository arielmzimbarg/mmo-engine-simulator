//! Guard: state types get `Canon` and `Text` only from `canon_struct!` / `canon_enum!`.
//!
//! A hand-written impl can forget a variant or a field, and nothing would notice
//! until two machines disagree. So this test scans every `.rs` file in the
//! workspace and fails on any hand-written `Canon` or `Text` impl that is not on the
//! allowlist below. The allowlist holds only leaf types (newtypes over an integer
//! or a string) whose impls are covered by their own tests. Adding to it needs
//! the owner's approval.

use std::path::{Path, PathBuf};

/// (file, type) pairs allowed to implement the encoding traits by hand.
const ALLOWED: &[(&str, &str)] = &[
    ("crates/core/src/fixed.rs", "Fixed"),
    ("crates/core/src/money.rs", "Money"),
    ("crates/core/src/rng.rs", "StreamId"),
    ("crates/core/src/rng.rs", "Rng"),
    // `define_id!` slugs (one impl, expanded per id type) and the entity number.
    ("crates/contracts/src/ids.rs", "$name"),
    ("crates/contracts/src/ids.rs", "EntityId"),
];

/// Files that define the traits and their primitive impls.
const TRAIT_HOMES: &[&str] = &["crates/core/src/canon.rs", "crates/core/src/text.rs"];

const TRAITS: &[&str] = &["Canon", "Text"];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if p.is_dir() {
            if name != "target" && !name.starts_with('.') {
                rust_files(&p, out);
            }
        } else if name.ends_with(".rs") {
            out.push(p);
        }
    }
}

/// The type a line implements one of [`TRAITS`] for, if it is such an impl.
/// Matches `impl Canon for X`, `impl game_core::canon::Canon for X<T>`, etc.
fn implemented_type(line: &str) -> Option<(String, String)> {
    let t = line.trim_start();
    if !t.starts_with("impl") {
        return None;
    }
    for tr in TRAITS {
        let pat = format!("{tr} for ");
        if let Some(i) = t.find(&pat) {
            let before = &t[..i];
            if !(before.ends_with(' ') || before.ends_with("::") || before.ends_with('>')) {
                continue;
            }
            let ty: String = t[i + pat.len()..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$')
                .collect();
            return Some((tr.to_string(), ty));
        }
    }
    None
}

/// Every hand-written impl in the workspace: (relative file, line, trait, type).
fn hand_impls() -> Vec<(String, usize, String, String)> {
    let root = workspace_root();
    let mut files = Vec::new();
    rust_files(&root.join("crates"), &mut files);
    let mut found = Vec::new();
    for f in files {
        let rel = f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        if TRAIT_HOMES.contains(&rel.as_str()) {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap();
        for (i, line) in text.lines().enumerate() {
            if let Some((tr, ty)) = implemented_type(line) {
                found.push((rel.clone(), i + 1, tr, ty));
            }
        }
    }
    found
}

#[test]
fn no_hand_written_encoding_impls_outside_the_allowlist() {
    let found = hand_impls();
    let bad: Vec<String> = found
        .iter()
        .filter(|(file, _, _, ty)| !ALLOWED.contains(&(file.as_str(), ty.as_str())))
        .map(|(file, line, tr, ty)| format!("{file}:{line}: hand-written `impl {tr} for {ty}`; use canon_struct!/canon_enum!"))
        .collect();
    assert!(bad.is_empty(), "\n{}\n", bad.join("\n"));
    // The scan must actually see the allowed impls, or it is scanning nothing.
    for (file, ty) in ALLOWED {
        assert!(
            found.iter().any(|(f, _, _, t)| f == file && t == ty),
            "allowlisted `{ty}` not found in {file}: stale allowlist or broken scan"
        );
    }
}

#[test]
fn scanner_recognises_impl_spellings() {
    let cases = [
        ("impl Canon for Foo {", Some("Foo")),
        ("    impl game_core::canon::Canon for Bar {", Some("Bar")),
        ("impl $crate::canon::Canon for $name {", Some("$name")),
        ("impl<T: Canon> Canon for Wrap<T> {", Some("Wrap")),
        ("impl Text for Foo {", Some("Foo")),
        ("impl NotCanon for Foo {", None),
        ("impl fmt::Display for Foo {", None),
        ("// impl Canon for Foo", None),
        ("let x = 1; // Canon for Foo", None),
    ];
    for (line, want) in cases {
        assert_eq!(implemented_type(line).map(|(_, t)| t), want.map(str::to_string), "{line}");
    }
}
