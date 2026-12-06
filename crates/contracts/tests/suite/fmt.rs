//! `fmt`: loose files come back exactly as the canonical samples; the strict
//! loader still rejects the loose files; errors point at original lines.

use game_contracts::fmt::{canonical_number, format_set, format_text};
use game_contracts::fmt_cli;
use game_contracts::spec::{EVENTS_FILE, RECORD_SPECS};
use game_core::Rng;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn sample_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/sample")
}

fn file_names() -> Vec<&'static str> {
    RECORD_SPECS.iter().map(|s| s.file).chain([EVENTS_FILE]).collect()
}

fn samples() -> BTreeMap<String, String> {
    file_names().into_iter().map(|n| (n.to_string(), std::fs::read_to_string(sample_dir().join(n)).unwrap())).collect()
}

#[test]
fn canonical_files_are_fixed_points() {
    let s = samples();
    assert_eq!(s.len(), 8);
    for (name, text) in &s {
        let f = format_text(name, text).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(&f.text, text, "{name}");
        assert!(f.notes.is_empty(), "{name}: {:?}", f.notes);
        assert_eq!(f.origin, (1..=text.lines().count()).collect::<Vec<_>>(), "{name}: identity line map");
    }
    let all = format_set(&s).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(all.iter().all(|(n, f)| f.text == s[n]));
}

#[test]
fn numbers_are_canonicalised() {
    let cases = [
        ("007", "7"),
        ("+5", "5"),
        ("-0", "0"),
        ("-000", "0"),
        ("-012", "-12"),
        ("0", "0"),
        ("0.50", "0.5"),
        (".5", "0.5"),
        ("5.", "5"),
        ("+0.0500", "0.05"),
        ("-.25", "-0.25"),
        ("1.00000", "1"),
        ("0.07500", "0.075"),
        ("1.00001", "1.00001"), // more decimals than the scale: left for the strict loader
        ("iron_sword", "iron_sword"),
        ("12a", "12a"),
        (".", "."),
        ("-", "-"),
    ];
    for (loose, canon) in cases {
        assert_eq!(canonical_number(loose), canon, "{loose}");
    }
}

/// Loosen a canonical file in random ways that fmt promises to undo.
fn loosen(name: &str, text: &str, g: &mut Rng) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let header_at = lines.iter().position(|l| l.starts_with("contracts ")).unwrap();
    let comments = &lines[..header_at];
    let mut out: Vec<String> = comments.iter().map(|c| c.to_string()).collect();
    // Header: extra spaces, or dropped (inferred from the file name).
    match g.below(3) {
        0 => {}
        1 => out.push(lines[header_at].replace(' ', "   ")),
        _ => {}
    }
    if out.len() == comments.len() && g.below(2) == 0 {
        out.push(lines[header_at].to_string());
    }
    let body = &lines[header_at + 1..];
    let loose_num = |tok: &str, g: &mut Rng| -> String {
        if tok.bytes().all(|b| b.is_ascii_digit()) && !tok.is_empty() {
            match g.below(4) {
                0 => format!("00{tok}"),
                1 => format!("+{tok}"),
                _ => tok.to_string(),
            }
        } else if tok.contains('.') && tok.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            match g.below(3) {
                0 => format!("{tok}00"),
                1 if tok.starts_with("0.") => tok[1..].to_string(),
                _ => tok.to_string(),
            }
        } else {
            tok.to_string()
        }
    };
    if name == EVENTS_FILE {
        for l in body.iter().filter(|l| !l.is_empty()) {
            let toks: Vec<&str> = l.split(' ').collect();
            let mut kv: Vec<String> = toks[2..]
                .iter()
                .map(|t| {
                    let (k, v) = t.split_once('=').unwrap();
                    let eq = ["=", " = ", "= ", " ="][g.below(4) as usize];
                    format!("{k}{eq}{}", loose_num(v, g))
                })
                .collect();
            shuffle(&mut kv, g);
            out.push(format!("{}  {} {}", loose_num(toks[0], g), toks[1], kv.join("  ")));
            if g.below(4) == 0 {
                out.push(String::new());
            }
        }
    } else {
        // Records: shuffled; keys shuffled except that repeated keys keep their order.
        let text_keys: Vec<&str> = RECORD_SPECS
            .iter()
            .find(|s| s.file == name)
            .unwrap()
            .fields
            .iter()
            .filter(|f| f.value == "text")
            .map(|f| f.key)
            .collect();
        let mut records: Vec<Vec<String>> = body
            .split(|l| l.is_empty())
            .filter(|r| !r.is_empty())
            .map(|r| r.iter().map(|l| l.to_string()).collect())
            .collect();
        shuffle(&mut records, g);
        for rec in records {
            for _ in 0..g.below(3) {
                out.push(String::new());
            }
            let id = rec[0].trim_start_matches('[').trim_end_matches(']');
            out.push(if g.below(2) == 0 { format!("[ {id} ]") } else { rec[0].clone() });
            // Group fields by key, shuffle groups, keep order inside a group.
            let mut groups: Vec<(String, Vec<String>)> = Vec::new();
            for f in &rec[1..] {
                let (k, v) = f.split_once(" = ").unwrap();
                let v = if text_keys.contains(&k) {
                    v.replace(' ', "  ")
                } else {
                    v.split(' ').map(|t| loose_num(t, g)).collect::<Vec<_>>().join("  ")
                };
                let eq = ["=", " = ", "  =   ", "= "][g.below(4) as usize];
                let line = format!("{k}{eq}{v}");
                match groups.iter_mut().find(|(gk, _)| gk == k) {
                    Some((_, v)) => v.push(line),
                    None => groups.push((k.to_string(), vec![line])),
                }
            }
            shuffle(&mut groups, g);
            for (_, ls) in groups {
                out.extend(ls);
            }
        }
    }
    // Line-level noise: indentation, trailing whitespace, CRLF.
    let crlf = g.below(2) == 0;
    let mut s = String::new();
    for l in out {
        let lead = if !l.starts_with('#') && !l.is_empty() && g.below(5) == 0 { "\t" } else { "" };
        let trail = ["", "", " ", "\t", "  "][g.below(5) as usize];
        s.push_str(&format!("{lead}{l}{trail}{}", if crlf { "\r\n" } else { "\n" }));
    }
    if g.below(3) == 0 {
        s.truncate(s.trim_end().len());
    }
    s
}

fn shuffle<T>(v: &mut [T], g: &mut Rng) {
    for i in (1..v.len()).rev() {
        let j = g.below(i as u64 + 1) as usize;
        v.swap(i, j);
    }
}

/// Brute force: 8 files x 60 random loosenings each. fmt must give back the
/// canonical sample byte for byte, the strict loader must reject every loose
/// variant that differs, and formatting twice changes nothing.
#[test]
fn loose_files_format_back_to_the_samples() {
    let s = samples();
    let mut g = Rng::from_state(20_261_206);
    let (mut checked, mut differed) = (0, 0);
    for round in 0..60 {
        let mut loose_set = BTreeMap::new();
        for (name, text) in &s {
            let loose = loosen(name, text, &mut g);
            let f = format_text(name, &loose).unwrap_or_else(|e| panic!("round {round}: {e}\n{loose}"));
            assert_eq!(&f.text, text, "round {round} {name}:\n{loose}");
            assert_eq!(format_text(name, &f.text).unwrap().text, f.text, "idempotent");
            if loose != *text {
                differed += 1;
                let strict_ok = match RECORD_SPECS.iter().find(|sp| sp.file == name) {
                    Some(spec) => game_contracts::format::parse_blocks(name, &loose, spec).is_ok(),
                    None => false, // events: header/blank/spacing rules make any change invalid
                };
                assert!(!strict_ok, "strict loader accepted a loose {name}:\n{loose}");
            }
            loose_set.insert(name.clone(), loose);
            checked += 1;
        }
        let all = format_set(&loose_set).unwrap_or_else(|e| panic!("round {round}: {e:#?}"));
        assert!(all.iter().all(|(n, f)| f.text == s[n]));
    }
    assert_eq!(checked, 480);
    assert!(differed > 470, "{differed}");
}

#[test]
fn comments_anywhere_move_to_the_top_with_a_note() {
    let loose = "# top\ncontracts 0 drops\n[wolf_loot]\n#about rolls\nrolls = 1\nnothing_weight=20\nentry = wolf_pelt 70 1 2\n";
    let f = format_text("drops.txt", loose).unwrap();
    assert_eq!(
        f.text,
        "# top\n# about rolls\ncontracts 0 drops\n\n[wolf_loot]\nrolls = 1\nnothing_weight = 20\nentry = wolf_pelt 70 1 2\n"
    );
    assert_eq!(f.origin, [1, 4, 2, 2, 3, 5, 6, 7]);
    assert_eq!(f.notes.len(), 1);
    assert!(f.notes[0].contains("line 4"), "{:?}", f.notes);
}

#[test]
fn missing_header_is_inferred_from_the_file_name() {
    let f = format_text("data/x/drops.txt", "[wolf_loot]\nrolls=1\nnothing_weight=20\nentry=wolf_pelt 70 1 2\n").unwrap();
    assert!(f.text.starts_with("contracts 0 drops\n\n[wolf_loot]\n"), "{}", f.text);
    assert!(f.notes[0].contains("added the missing header"));
    let e = format_text("stuff.txt", "[a]\n").unwrap_err();
    assert!(e.message.contains("not a known contract file"), "{e}");
}

/// Errors point at the line in the original (loose) file, not the rewritten one.
#[test]
fn errors_point_at_original_lines() {
    let cases: &[(&str, &str, usize, &str)] = &[
        // The bad record sorts first after formatting but is on line 6 of the original.
        ("drops.txt", "contracts 0 drops\n\n[zz]\nrolls=1\nnothing_weight=1\nentry=x 1 1 1\n\n[aa]\nrolls=0\nnothing_weight=1\nentry=y 1 1 1\n", 0, ""),
        ("drops.txt", "contracts 0 drops\n[a]\nrolls = 1\nrolls = 2\nnothing_weight = 1\nentry = x 1 1 1\n", 4, "duplicate key `rolls`"),
        ("drops.txt", "contracts 0 drops\n[a]\nrolls = 1\nnothing_weight = 1\nloot = x\n", 5, "unknown key `loot`"),
        ("drops.txt", "contracts 0 drops\n\n[b]\nrolls = 1\nnothing_weight = 1\nentry = x 1 1 1\n[a]\nrolls = 1\n", 7, "missing key `nothing_weight`"),
        ("drops.txt", "contracts 0 drops\n[A]\n", 2, "must start with a lowercase letter"),
        ("drops.txt", "contracts 0 drops\n[a]\nrolls = 1\n[a]\n", 4, "duplicate record `a` (first at line 2)"),
        ("drops.txt", "contracts 7 drops\n", 1, "does not migrate"),
        ("drops.txt", "contracts 0 items\n", 1, "file name says `drops`"),
        ("drops.txt", "contracts 0 drops\nrolls = 1\n", 2, "expected a `[id]` record header"),
        ("events.txt", "contracts 0 events\n\n1 moved entity=1 from=a to=b\n2 jumped entity=1\n", 4, "unknown event kind `jumped`"),
        ("events.txt", "contracts 0 events\n1 damage attacker=1 attacker=2\n", 2, "duplicate key `attacker`"),
    ];
    for (name, text, line, msg) in cases {
        match format_text(name, text) {
            Ok(_) if *line == 0 => {}
            Ok(f) => panic!("{name} accepted:\n{}", f.text),
            Err(e) => {
                assert_eq!(e.line, *line, "{e}");
                assert!(e.message.contains(msg), "`{}` lacks `{msg}`", e.message);
            }
        }
    }
    // Cross-file error (unknown item) in a reordered loose file: reported at the
    // original line of the bad entry, in the original file.
    let mut s = samples();
    let drops = s["drops.txt"].clone();
    let loose = drops.replace("[wolf_loot]\nrolls = 1\nnothing_weight = 20\nentry = wolf_pelt 70 1 2", "[wolf_loot]\nentry = wolf_pelt 70 1 2\nentry = no_such_item 1 1 1\nrolls=1\nnothing_weight = 20");
    let bad_line = loose.lines().position(|l| l.contains("no_such_item")).unwrap() + 1;
    s.insert("drops.txt".into(), loose);
    let errs = format_set(&s).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:#?}");
    assert_eq!((errs[0].file.as_str(), errs[0].line), ("drops.txt", bad_line), "{}", errs[0]);
    assert!(errs[0].message.contains("unknown item `no_such_item`"), "{}", errs[0]);
}

/// The command (run in-process) on a scratch copy of the samples: --check flags
/// loose files, a run rewrites them to the canonical samples, a second --check is
/// clean, and a broken directory is left untouched.
#[test]
fn command_line_tool() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("fmt_cli");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let s = samples();
    let mut g = Rng::from_state(99);
    for (name, text) in &s {
        std::fs::write(dir.join(name), loosen(name, text, &mut g)).unwrap();
    }
    let run = |args: &[&str]| -> (u8, String, String) {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = fmt_cli::run(&args, &mut out, &mut err);
        (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    };
    let d = dir.to_str().unwrap();
    let (code, out, _) = run(&["--check", d]);
    assert_eq!(code, 1);
    assert_eq!(out.matches("not canonical").count(), 8, "{out}");
    let (code, out, err) = run(&[d]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out.matches("rewritten").count(), 8, "{out}");
    for (name, text) in &s {
        assert_eq!(&std::fs::read_to_string(dir.join(name)).unwrap(), text, "{name}");
    }
    assert_eq!(run(&["--check", d]).0, 0);
    // A broken reference: exit 2, file:line of the original on stderr, nothing rewritten.
    let broken = s["drops.txt"].replace("entry = wolf_pelt 70 1 2", "entry=ghost  70 1 2");
    let ghost_line = broken.lines().position(|l| l.contains("ghost")).unwrap() + 1;
    std::fs::write(dir.join("drops.txt"), &broken).unwrap();
    let (code, _, err) = run(&[dir.join("drops.txt").to_str().unwrap()]);
    assert_eq!(code, 2);
    assert!(err.contains(&format!("drops.txt:{ghost_line}: ")) && err.contains("unknown item `ghost`"), "{err}");
    assert_eq!(std::fs::read_to_string(dir.join("drops.txt")).unwrap(), broken);
    assert_eq!(run(&[]).0, 2);
    assert_eq!(run(&["--bogus", d]).0, 2);
}
