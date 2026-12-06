//! The `game-client` command, as a library function so tests can run it
//! in-process (`src/main.rs` only forwards to [`run`]).
//!
//! ```text
//! game-client <data-dir> [events-file]
//! ```
//!
//! Loads `<data-dir>` with the strict loader, then renders the event log
//! (default `<data-dir>/events.txt`) to `out`, one line per event.
//! Errors go to `err` as `path/file:line: message`.
//! Exit codes: 0 ok, 2 usage or load error.

use crate::render::render_log;
use game_contracts::dataset::DataSet;
use game_contracts::events::parse_events;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const USAGE: &str = "usage: game-client <data-dir> [events-file]";

/// Run the command with `args` (without the program name). Returns the exit code.
pub fn run(args: &[String], out: &mut impl Write, err: &mut impl Write) -> u8 {
    let (dir, events_path) = match args {
        [d] if !d.starts_with('-') => (PathBuf::from(d), Path::new(d).join("events.txt")),
        [d, e] if !d.starts_with('-') && !e.starts_with('-') => (PathBuf::from(d), PathBuf::from(e)),
        _ => {
            let _ = writeln!(err, "{USAGE}");
            return 2;
        }
    };
    let data = match DataSet::load_dir(&dir) {
        Ok(d) => d,
        Err(errors) => {
            for e in errors {
                let _ = writeln!(err, "{}:{}: {}", dir.join(&e.file).display(), e.line, e.message);
            }
            return 2;
        }
    };
    let file = events_path.display().to_string();
    let text = match std::fs::read(&events_path).map(String::from_utf8) {
        Ok(Ok(t)) => t,
        Ok(Err(_)) => {
            let _ = writeln!(err, "{file}:1: file is not UTF-8");
            return 2;
        }
        Err(e) => {
            let _ = writeln!(err, "{file}:0: cannot read: {e}");
            return 2;
        }
    };
    let log = match parse_events(&file, &text, &data) {
        Ok(l) => l,
        Err(e) => {
            let _ = writeln!(err, "{e}");
            return 2;
        }
    };
    if out.write_all(render_log(&data, &log).as_bytes()).is_err() {
        return 2;
    }
    0
}
