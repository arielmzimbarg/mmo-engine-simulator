//! The `game-client` binary: real process runs on the sample and on broken copies.

use crate::common::sample_dir;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn run(args: &[&Path]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_game-client")).args(args).output().expect("run game-client")
}

/// A fresh copy of `data/sample` in the temp dir, unique per test.
fn sample_copy(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("game-client-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for entry in std::fs::read_dir(sample_dir()).unwrap() {
        let p = entry.unwrap().path();
        std::fs::copy(&p, dir.join(p.file_name().unwrap())).unwrap();
    }
    dir
}

fn replace_in(path: &Path, from: &str, to: &str) {
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.contains(from), "{from:?} not in {}", path.display());
    std::fs::write(path, text.replacen(from, to, 1)).unwrap();
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn sample_exits_zero() {
    let o = run(&[&sample_dir()]);
    assert_eq!(o.status.code(), Some(0), "stderr: {}", stderr(&o));
    let out = String::from_utf8(o.stdout).unwrap();
    assert_eq!(out.lines().count(), 9);
    assert!(out.contains("[t12] Millbrook market: #1 sells 2 x Wolf Pelt to #2 at 0.65 each (tax 0.07).\n"));
}

#[test]
fn explicit_events_file() {
    let dir = sample_copy("explicit");
    let ev = dir.join("other.txt");
    std::fs::write(&ev, "contracts 0 events\n\n3 defeated entity=4 by=5\n").unwrap();
    let o = run(&[&dir, &ev]);
    assert_eq!(o.status.code(), Some(0), "stderr: {}", stderr(&o));
    assert_eq!(String::from_utf8(o.stdout).unwrap(), "[t3] #4 is defeated by #5.\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn broken_data_file_reports_file_line() {
    let dir = sample_copy("broken-data");
    // Line 7 of items.txt is `stack_max = 99` in the sample.
    replace_in(&dir.join("items.txt"), "stack_max = 99", "stack_max = lots");
    let o = run(&[&dir]);
    assert_ne!(o.status.code(), Some(0));
    assert!(o.stdout.is_empty());
    let err = stderr(&o);
    assert!(err.contains("items.txt:7: "), "stderr: {err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn broken_events_file_reports_file_line() {
    let dir = sample_copy("broken-events");
    // Line 7 of events.txt: the critical hit.
    replace_in(&dir.join("events.txt"), "crit=true", "crit=maybe");
    let o = run(&[&dir]);
    assert_ne!(o.status.code(), Some(0));
    let err = stderr(&o);
    assert!(err.contains("events.txt:7: "), "stderr: {err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_events_file_and_bad_usage_fail() {
    let dir = sample_copy("no-events");
    std::fs::remove_file(dir.join("events.txt")).unwrap();
    let o = run(&[&dir]);
    assert_ne!(o.status.code(), Some(0));
    assert!(stderr(&o).contains("events.txt:0: cannot read"), "stderr: {}", stderr(&o));
    let _ = std::fs::remove_dir_all(&dir);

    let o = run(&[]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).starts_with("usage: game-client"));
}
