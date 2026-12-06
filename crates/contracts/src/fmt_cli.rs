//! The `contracts-fmt` command, as a library function so tests can run it
//! in-process (the binary in `src/bin/contracts-fmt.rs` only forwards to [`run`]).
//!
//! ```text
//! cargo run -p game-contracts --bin contracts-fmt -- [--check] <dir-or-file>...
//! ```
//!
//! For a directory, every contract file in it is rewritten. For a file, only that
//! file is rewritten, but its directory is read so references can be checked.
//! Nothing is written unless the whole directory validates with the strict
//! loader. `--check` writes nothing and exits 1 if any file is not canonical.
//! Exit codes: 0 ok, 1 would change (`--check`), 2 errors.

use crate::fmt::{FileKind, format_set};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const USAGE: &str = "usage: contracts-fmt [--check] <dir-or-file>...";

/// Contract files present in `dir`, by base name.
fn read_dir(dir: &Path) -> Result<BTreeMap<String, String>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| FileKind::from_file_name(n).is_some())
        .collect();
    names.sort();
    let mut texts = BTreeMap::new();
    for n in names {
        let p = dir.join(&n);
        let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let text = String::from_utf8(bytes).map_err(|_| format!("{}: not UTF-8", p.display()))?;
        texts.insert(n, text);
    }
    Ok(texts)
}

/// Run the command with `args` (without the program name). Returns the exit code.
pub fn run(args: &[String], out: &mut impl Write, err: &mut impl Write) -> u8 {
    let mut check = false;
    let mut paths = Vec::new();
    for a in args {
        match a.as_str() {
            "--check" => check = true,
            _ if a.starts_with('-') => {
                let _ = writeln!(err, "{USAGE}");
                return 2;
            }
            _ => paths.push(PathBuf::from(a)),
        }
    }
    if paths.is_empty() {
        let _ = writeln!(err, "{USAGE}");
        return 2;
    }
    // Group targets by directory: dir -> files to rewrite (None = all).
    let mut groups: BTreeMap<PathBuf, Option<Vec<String>>> = BTreeMap::new();
    for p in paths {
        if p.is_dir() {
            groups.insert(p, None);
            continue;
        }
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if FileKind::from_file_name(&name).is_none() {
            let _ = writeln!(err, "{}: not a contract file name", p.display());
            return 2;
        }
        let dir = p.parent().map(Path::to_path_buf).filter(|d| !d.as_os_str().is_empty()).unwrap_or_else(|| ".".into());
        if let Some(v) = groups.entry(dir).or_insert_with(|| Some(Vec::new())) {
            v.push(name);
        }
    }
    let (mut changed, mut failed) = (0, false);
    for (dir, only) in &groups {
        let texts = match read_dir(dir) {
            Ok(t) => t,
            Err(e) => {
                let _ = writeln!(err, "{e}");
                failed = true;
                continue;
            }
        };
        let formatted = match format_set(&texts) {
            Ok(f) => f,
            Err(errors) => {
                for e in errors {
                    let _ = writeln!(err, "{}:{}: {}", dir.join(&e.file).display(), e.line, e.message);
                }
                failed = true;
                continue;
            }
        };
        for (name, f) in &formatted {
            if only.as_ref().is_some_and(|o| !o.contains(name)) {
                continue;
            }
            let path = dir.join(name);
            for note in &f.notes {
                let _ = writeln!(out, "{}: {note}", path.display());
            }
            if f.text == texts[name] {
                continue;
            }
            changed += 1;
            if check {
                let _ = writeln!(out, "{}: not canonical", path.display());
            } else if let Err(e) = std::fs::write(&path, &f.text) {
                let _ = writeln!(err, "{}: {e}", path.display());
                failed = true;
            } else {
                let _ = writeln!(out, "{}: rewritten", path.display());
            }
        }
    }
    if failed {
        2
    } else if check && changed > 0 {
        1
    } else {
        0
    }
}
