//! Determinism, snapshot/restore and replay, on the test-only ToySim.


use crate::common::{START, ToyAction, ToySim, inputs, start_hash};
use game_core::canon::{schema_hash, schema_of};
use game_core::replay::{self, ReplayError, SetupDiff, SetupPart};
use game_core::snapshot::SnapshotError;
use game_core::{Checksum, Money, Replay, Sim, Snapshot};

const TICKS: usize = 500;
const SEED: u64 = 20_261_206;

fn run(seed: u64, inp: &[Vec<ToyAction>]) -> (ToySim, Vec<Checksum>) {
    let mut s = ToySim::new(seed, &START);
    let mut sums = Vec::new();
    for a in inp {
        s.tick(a);
        sums.push(Checksum::of(&s));
    }
    (s, sums)
}

// Pinned golden values. They prove the same seed gives the same checksum in
// every run (and on every machine). Change only with a deliberate format change.
const GOLDEN_FINAL: &str = "0ccfcbad304d3276";
const GOLDEN_SCHEMA: &str = "3a5a93ac1396621a";

#[test]
fn same_seed_same_checksum_golden() {
    let (s, _) = run(SEED, &inputs(TICKS, 1));
    assert_eq!(Checksum::of(&s).to_string(), GOLDEN_FINAL);
    assert_eq!(format!("{:016x}", schema_hash::<ToySim>()), GOLDEN_SCHEMA, "{}", schema_of::<ToySim>());
}

#[test]
fn same_seed_same_checksums_every_tick_and_money_conserved() {
    let inp = inputs(TICKS, 1);
    let (a, sa) = run(SEED, &inp);
    let (b, sb) = run(SEED, &inp);
    assert_eq!(sa, sb);
    assert_eq!(a, b);
    assert_eq!(a.total_money(), 5 * 100_000, "money created or destroyed");
    let (c, _) = run(SEED + 1, &inp);
    assert_ne!(Checksum::of(&a), Checksum::of(&c), "seed must matter");
}

#[test]
fn every_state_field_feeds_the_checksum() {
    let (base, _) = run(SEED, &inputs(50, 1));
    let c = Checksum::of(&base);
    let mut changed = 0;
    type Mutation = Box<dyn Fn(&mut ToySim)>;
    let variants: Vec<Mutation> = vec![
        Box::new(|s| s.tick += 1),
        Box::new(|s| {
            s.streams.get(game_core::StreamId::WORLD).next_u64();
        }),
        Box::new(|s| {
            s.streams.get(game_core::StreamId(999));
        }),
        Box::new(|s| *s.balances.get_mut(&0).unwrap() = s.balances[&0] + Money::from_cents(1)),
        Box::new(|s| s.price = s.price + game_core::Fixed::from_raw(1)),
        Box::new(|s| s.log.push((0, 0))),
    ];
    for v in &variants {
        let mut s = base.clone();
        v(&mut s);
        assert_ne!(Checksum::of(&s), c);
        changed += 1;
    }
    assert_eq!(changed, 6);
}

#[test]
fn snapshot_restore_rerun_equals_uninterrupted_at_every_tick() {
    let inp = inputs(200, 2);
    let (full, full_sums) = run(SEED, &inp);
    let mut sim = ToySim::new(SEED, &START);
    let mut cuts = 0;
    for k in 0..=inp.len() {
        // Snapshot after k ticks, restore, run the rest, compare every checksum.
        let snap = Snapshot::take(&sim);
        assert_eq!(snap.checksum(), Checksum::of(&sim));
        let mut restored: ToySim = snap.restore().unwrap();
        assert_eq!(restored, sim);
        for (i, a) in inp[k..].iter().enumerate() {
            restored.tick(a);
            assert_eq!(Checksum::of(&restored), full_sums[k + i], "cut {k}, tick {}", k + i + 1);
        }
        assert_eq!(restored, full);
        cuts += 1;
        if k < inp.len() {
            sim.tick(&inp[k]);
        }
    }
    assert_eq!(cuts, 201);
}

#[test]
fn snapshot_rejects_every_corruption() {
    let (s, _) = run(SEED, &inputs(30, 3));
    let snap = Snapshot::take(&s);
    let bytes = snap.as_bytes().to_vec();
    let mut rejected = 0;
    for i in 0..bytes.len() {
        let mut b = bytes.clone();
        b[i] ^= 0x01;
        assert!(Snapshot::from_bytes(b).restore::<ToySim>().is_err(), "flip at byte {i} accepted");
        rejected += 1;
    }
    for cut in 0..bytes.len() {
        assert!(Snapshot::from_bytes(bytes[..cut].to_vec()).restore::<ToySim>().is_err());
    }
    let mut extra = bytes.clone();
    extra.push(0);
    assert_eq!(Snapshot::from_bytes(extra).restore::<ToySim>(), Err(SnapshotError::TrailingBytes));
    assert!(matches!(snap.restore::<u64>(), Err(SnapshotError::SchemaMismatch { .. })));
    assert_eq!(rejected, bytes.len());
}

#[test]
fn replay_records_verifies_and_round_trips_as_text() {
    let inp = inputs(TICKS, 4);
    let (end, rep) = replay::record::<ToySim>(SEED, &START, &inp);
    assert_eq!(rep.ticks.len(), TICKS);
    assert_eq!(rep.ticks.last().unwrap().checksum, Checksum::of(&end));
    let text = rep.to_text();
    let parsed = Replay::<ToyAction>::from_text(&text).unwrap();
    assert_eq!(parsed, rep);
    assert_eq!(parsed.to_text(), text, "text round trip is byte-identical");
    assert_eq!(replay::verify::<ToySim>(&parsed, &START).unwrap(), end);
    // Any setup parts survive the text form, in order; none at all is just `setup`.
    let part = |name: &str, hash: u64| SetupPart { name: name.into(), hash };
    let mut other = rep.clone();
    other.setup = vec![part("data", 0x0123_4567_89ab_cdef), part("rules_v2", 0xfedc_ba98_7654_3210)];
    let text = other.to_text();
    assert!(text.contains("\nsetup data=0123456789abcdef rules_v2=fedcba9876543210\n"), "{text}");
    assert_eq!(Replay::<ToyAction>::from_text(&text).unwrap(), other);
    other.setup.clear();
    let text = other.to_text();
    assert!(text.contains("\nsetup\nstart "), "{text}");
    assert_eq!(Replay::<ToyAction>::from_text(&text).unwrap(), other);
}

#[test]
fn replay_detects_divergence_at_the_exact_tick() {
    let inp = inputs(100, 5);
    let (_, rep) = replay::record::<ToySim>(SEED, &START, &inp);
    for t in [1usize, 37, 100] {
        // Tampered action.
        let mut bad = rep.clone();
        bad.ticks[t - 1].actions.push(ToyAction::Shock { n: 1 });
        match replay::verify::<ToySim>(&bad, &START) {
            Err(ReplayError::Divergence { tick, .. }) => assert_eq!(tick, t as u64),
            other => panic!("tick {t}: {other:?}"),
        }
        // Tampered checksum.
        let mut bad = rep.clone();
        bad.ticks[t - 1].checksum.0 ^= 1;
        assert!(matches!(replay::verify::<ToySim>(&bad, &START), Err(ReplayError::Divergence { tick, .. }) if tick == t as u64));
    }
    let mut bad = rep.clone();
    bad.seed += 1;
    assert!(matches!(replay::verify::<ToySim>(&bad, &START), Err(ReplayError::Divergence { tick: 0, .. })));
    let mut bad = rep.clone();
    bad.schema ^= 1;
    assert!(matches!(replay::verify::<ToySim>(&bad, &START), Err(ReplayError::SchemaMismatch { .. })));
    // A tampered setup fingerprint is refused before running, naming the part.
    let start = start_hash(&START);
    let mut bad = rep;
    bad.setup[0].hash ^= 1;
    assert_eq!(
        replay::verify::<ToySim>(&bad, &START).unwrap_err(),
        ReplayError::SetupMismatch {
            parts: vec![SetupDiff { name: "start".into(), recorded: Some(start ^ 1), given: Some(start) }]
        }
    );
}

#[test]
fn replay_records_its_setup_and_refuses_another() {
    let inp = inputs(50, 3);
    let (end, rep) = replay::record::<ToySim>(SEED, &START, &inp);
    assert_eq!(rep.setup, vec![SetupPart { name: "start".into(), hash: start_hash(&START) }]);
    // Another setup (another starting balance) is refused before running.
    let other = Money::from_cents(1);
    assert_ne!(start_hash(&other), start_hash(&START));
    let e = replay::verify::<ToySim>(&rep, &other).unwrap_err();
    assert_eq!(
        e,
        ReplayError::SetupMismatch {
            parts: vec![SetupDiff {
                name: "start".into(),
                recorded: Some(start_hash(&START)),
                given: Some(start_hash(&other)),
            }]
        }
    );
    assert_eq!(
        e.to_string(),
        format!(
            "the setup differs from the replay's: start (replay {:016x}, given {:016x})",
            start_hash(&START),
            start_hash(&other)
        )
    );
    // Recorded with that setup, it verifies with it and only with it.
    let (other_end, other_rep) = replay::record::<ToySim>(SEED, &other, &inp);
    assert_eq!(other_rep.setup[0].hash, start_hash(&other));
    assert_ne!(other_rep.start, rep.start, "the setup changes the initial state");
    assert_eq!(replay::verify::<ToySim>(&other_rep, &other).unwrap(), other_end);
    assert!(matches!(replay::verify::<ToySim>(&other_rep, &START), Err(ReplayError::SetupMismatch { .. })));
    assert_eq!(replay::verify::<ToySim>(&rep, &START).unwrap(), end);
}

/// Parts are compared by name: a part only the replay has, or only the given
/// setup has, is reported with `None` on the other side; matching parts are not
/// reported; the order of the parts doesn't matter.
#[test]
fn setup_parts_are_compared_by_name() {
    let (end, rep) = replay::record::<ToySim>(SEED, &START, &inputs(10, 2));
    let h = start_hash(&START);
    let part = |name: &str, hash: u64| SetupPart { name: name.into(), hash };
    // The replay has a part ToySim doesn't give.
    let mut extra = rep.clone();
    extra.setup = vec![part("older", 7), part("start", h)];
    assert_eq!(
        replay::verify::<ToySim>(&extra, &START).unwrap_err(),
        ReplayError::SetupMismatch { parts: vec![SetupDiff { name: "older".into(), recorded: Some(7), given: None }] }
    );
    // The replay lacks a part ToySim gives.
    let mut missing = rep.clone();
    missing.setup.clear();
    assert_eq!(
        replay::verify::<ToySim>(&missing, &START).unwrap_err(),
        ReplayError::SetupMismatch { parts: vec![SetupDiff { name: "start".into(), recorded: None, given: Some(h) }] }
    );
    assert!(replay::verify::<ToySim>(&missing, &START).unwrap_err().to_string().contains("start (replay none, given "));
    assert_eq!(replay::verify::<ToySim>(&rep, &START).unwrap(), end);
}

#[test]
fn replay_from_a_given_state_is_the_same_replay() {
    // `record_from`/`verify_from` with the state and setup parts `Sim::new`
    // and `Sim::setup_parts` would give produce the very same replay as
    // `record`/`verify`: the same bytes, the same checks.
    let inp = inputs(200, 6);
    let parts = ToySim::setup_parts(&START);
    let (end, rep) = replay::record::<ToySim>(SEED, &START, &inp);
    let (end2, rep2) = replay::record_from(SEED, &parts, ToySim::new(SEED, &START), &inp, ToySim::tick);
    assert_eq!((&end2, rep2.to_text()), (&end, rep.to_text()));
    assert_eq!(replay::verify_from(ToySim::new(SEED, &START), &rep, &parts, ToySim::tick).unwrap(), end);
    // Another starting state is caught at tick 0, as a wrong seed is.
    let other = ToySim::new(SEED + 1, &START);
    assert!(matches!(
        replay::verify_from(other, &rep, &parts, ToySim::tick),
        Err(ReplayError::Divergence { tick: 0, .. })
    ));
    // Other setup parts are refused before running, naming the part.
    let e = replay::verify_from(ToySim::new(SEED, &START), &rep, &[("start", 1)], ToySim::tick).unwrap_err();
    assert!(matches!(&e, ReplayError::SetupMismatch { parts } if parts.len() == 1 && parts[0].name == "start"), "{e:?}");
    // No parts given for a replay that recorded some: refused too.
    assert!(matches!(
        replay::verify_from(ToySim::new(SEED, &START), &rep, &[], ToySim::tick),
        Err(ReplayError::SetupMismatch { .. })
    ));
}

#[test]
#[should_panic(expected = "setup parts: setup part `rules` appears twice")]
fn record_from_refuses_repeated_part_names() {
    let _ = replay::record_from(SEED, &[("rules", 1), ("rules", 2)], ToySim::new(SEED, &START), &inputs(1, 1), ToySim::tick);
}

/// Fixed inputs so the line layout of the replay text is known.
fn small_replay() -> Replay<ToyAction> {
    let inp = vec![
        vec![],
        vec![ToyAction::Transfer { from: 1, to: 2, amount: Money::from_cents(500) }, ToyAction::Shock { n: 1 }],
        vec![ToyAction::Shock { n: 2 }],
    ];
    replay::record::<ToySim>(SEED, &START, &inp).1
}

#[test]
fn replay_actions_are_readable_text() {
    let rep = small_replay();
    let text = rep.to_text();
    let c = |t: usize| rep.ticks[t - 1].checksum.to_string();
    let expected = format!(
        "replay 4\nseed {SEED}\nschema {GOLDEN_SCHEMA}\nsetup start={:016x}\nstart {}\n\
         tick 1 {}\n\
         tick 2 {}\n  Transfer{{from=1 to=2 amount=500}}\n  Shock{{n=1}}\n\
         tick 3 {}\n  Shock{{n=2}}\n",
        start_hash(&START),
        rep.start,
        c(1),
        c(2),
        c(3)
    );
    assert_eq!(text, expected);
    assert_eq!(Replay::<ToyAction>::from_text(&text).unwrap(), rep);
}

#[test]
fn replay_text_errors_carry_line_numbers() {
    let good = small_replay().to_text();
    let lines: Vec<&str> = good.lines().collect();
    assert_eq!(lines.len(), 11);
    let with = |n: usize, new: &str| {
        let mut l = lines.clone();
        l[n - 1] = new;
        l.join("\n") + "\n"
    };
    let cases = [
        (with(1, "replay 2"), 1, "`replay 2` files do not record the setup they were made with"),
        (with(1, "replay 3"), 1, "`replay 3` files record the setup as one unnamed fingerprint"),
        (with(1, "replay 1"), 1, "unsupported replay version `1` (expected `replay 4`)"),
        (with(2, "seed 01"), 2, "bad seed"),
        (with(3, "schema XYZ"), 3, "schema"),
        (with(4, "setup XYZ"), 4, "setup part `XYZ` is not `name=hash`"),
        (with(4, "setup start=XYZ"), 4, "setup part `start`: hash must be 16 lowercase hex digits"),
        (with(4, "setup Start=0000000000000000"), 4, "bad setup part name `Start`"),
        (with(4, "setup a=0000000000000000 a=0000000000000000"), 4, "setup part `a` appears twice"),
        (with(4, "setup "), 4, "setup part `` is not `name=hash`"),
        (with(4, "setupx"), 4, "expected `setup ...`"),
        (with(4, "start 0"), 4, "expected `setup ...`"),
        (with(5, "begin 0"), 5, "expected `start"),
        (with(6, "tick 2 0000000000000000"), 6, "expected tick number 1"),
        (with(6, "  Shock{n=1}"), 6, "action before the first `tick`"),
        (with(7, "tick 2 00"), 7, "checksum"),
        (with(7, &format!("{} Shock{{n=1}}", lines[6])), 7, "actions go on their own lines"),
        (with(8, "   Shock{n=1}"), 8, "col 3"),
        (with(8, "  Shock{n=01}"), 8, "col 11: `01` is not canonical; write `1`"),
        (with(8, "  Shock {n=1}"), 8, "col 8"),
        (with(8, "  Shock{n=1 }"), 8, "col 12"),
        (with(8, "  Teleport"), 8, "unknown ToyAction variant `Teleport` (expected one of: Transfer, Shock)"),
        (with(8, "  Transfer{from=1 amount=500 to=2}"), 8, "expected `to=`"),
        (with(8, "  Transfer{from=1 to=2 amount=5.00}"), 8, "whole cents"),
        (with(11, "Shock{n=2}"), 11, "expected `tick 4"),
    ];
    for (text, line, msg) in &cases {
        let e = Replay::<ToyAction>::from_text(text).unwrap_err();
        assert_eq!(e.line, *line, "{e}");
        assert!(e.message.contains(msg), "line {line}: `{}` lacks `{msg}`", e.message);
    }
    assert!(Replay::<ToyAction>::from_text(good.trim_end()).is_err(), "missing final newline");
}

/// Strictness by brute force: every single-character deletion, duplication or
/// space insertion in the replay text either fails to parse or parses to a
/// replay whose text is exactly the edited text (one spelling per value).
#[test]
fn replay_text_has_one_spelling() {
    let good = small_replay().to_text();
    let chars: Vec<char> = good.chars().collect();
    let (mut rejected, mut total) = (0, 0);
    for i in 0..chars.len() {
        let mut edits = Vec::new();
        let mut del = chars.clone();
        del.remove(i);
        edits.push(del);
        let mut dup = chars.clone();
        dup.insert(i, chars[i]);
        edits.push(dup);
        let mut sp = chars.clone();
        sp.insert(i, ' ');
        edits.push(sp);
        for e in edits {
            let t: String = e.into_iter().collect();
            total += 1;
            match Replay::<ToyAction>::from_text(&t) {
                Err(_) => rejected += 1,
                Ok(r) => assert_eq!(r.to_text(), t, "accepted a second spelling"),
            }
        }
    }
    assert_eq!(total, chars.len() * 3);
    assert!(rejected > total * 9 / 10, "{rejected}/{total} rejected");
}
