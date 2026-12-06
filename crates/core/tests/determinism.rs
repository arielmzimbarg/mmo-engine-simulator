//! Determinism, snapshot/restore and replay, on the test-only ToySim.

mod common;

use common::{ToyAction, ToySim, inputs};
use game_core::canon::{schema_hash, schema_of};
use game_core::replay::{self, ReplayError};
use game_core::snapshot::SnapshotError;
use game_core::{Checksum, Money, Replay, Sim, Snapshot};

const TICKS: usize = 500;
const SEED: u64 = 20_261_206;

fn run(seed: u64, inp: &[Vec<ToyAction>]) -> (ToySim, Vec<Checksum>) {
    let mut s = ToySim::new(seed);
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
    let mut sim = ToySim::new(SEED);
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
    let (end, rep) = replay::record::<ToySim>(SEED, &inp);
    assert_eq!(rep.ticks.len(), TICKS);
    assert_eq!(rep.ticks.last().unwrap().checksum, Checksum::of(&end));
    let text = rep.to_text();
    let parsed = Replay::<ToyAction>::from_text(&text).unwrap();
    assert_eq!(parsed, rep);
    assert_eq!(parsed.to_text(), text, "text round trip is byte-identical");
    assert_eq!(replay::verify::<ToySim>(&parsed).unwrap(), end);
}

#[test]
fn replay_detects_divergence_at_the_exact_tick() {
    let inp = inputs(100, 5);
    let (_, rep) = replay::record::<ToySim>(SEED, &inp);
    for t in [1usize, 37, 100] {
        // Tampered action.
        let mut bad = rep.clone();
        bad.ticks[t - 1].actions.push(ToyAction::Shock { n: 1 });
        match replay::verify::<ToySim>(&bad) {
            Err(ReplayError::Divergence { tick, .. }) => assert_eq!(tick, t as u64),
            other => panic!("tick {t}: {other:?}"),
        }
        // Tampered checksum.
        let mut bad = rep.clone();
        bad.ticks[t - 1].checksum.0 ^= 1;
        assert!(matches!(replay::verify::<ToySim>(&bad), Err(ReplayError::Divergence { tick, .. }) if tick == t as u64));
    }
    let mut bad = rep.clone();
    bad.seed += 1;
    assert!(matches!(replay::verify::<ToySim>(&bad), Err(ReplayError::Divergence { tick: 0, .. })));
    let mut bad = rep;
    bad.schema ^= 1;
    assert!(matches!(replay::verify::<ToySim>(&bad), Err(ReplayError::SchemaMismatch { .. })));
}

/// Fixed inputs so the line layout of the replay text is known.
fn small_replay() -> Replay<ToyAction> {
    let inp = vec![
        vec![],
        vec![ToyAction::Transfer { from: 1, to: 2, amount: Money::from_cents(500) }, ToyAction::Shock { n: 1 }],
        vec![ToyAction::Shock { n: 2 }],
    ];
    replay::record::<ToySim>(SEED, &inp).1
}

#[test]
fn replay_actions_are_readable_text() {
    let rep = small_replay();
    let text = rep.to_text();
    let c = |t: usize| rep.ticks[t - 1].checksum.to_string();
    let expected = format!(
        "replay 2\nseed {SEED}\nschema {GOLDEN_SCHEMA}\nstart {}\n\
         tick 1 {}\n\
         tick 2 {}\n  Transfer{{from=1 to=2 amount=500}}\n  Shock{{n=1}}\n\
         tick 3 {}\n  Shock{{n=2}}\n",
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
    assert_eq!(lines.len(), 10);
    let with = |n: usize, new: &str| {
        let mut l = lines.clone();
        l[n - 1] = new;
        l.join("\n") + "\n"
    };
    let cases = [
        (with(1, "replay 1"), 1, "unsupported replay version"),
        (with(2, "seed 01"), 2, "bad seed"),
        (with(3, "schema XYZ"), 3, "schema"),
        (with(4, "begin 0"), 4, "expected `start"),
        (with(5, "tick 2 0000000000000000"), 5, "expected tick number 1"),
        (with(5, "  Shock{n=1}"), 5, "action before the first `tick`"),
        (with(6, "tick 2 00"), 6, "checksum"),
        (with(6, &format!("{} Shock{{n=1}}", lines[5])), 6, "actions go on their own lines"),
        (with(7, "   Shock{n=1}"), 7, "col 3"),
        (with(7, "  Shock{n=01}"), 7, "col 11: `01` is not canonical; write `1`"),
        (with(7, "  Shock {n=1}"), 7, "col 8"),
        (with(7, "  Shock{n=1 }"), 7, "col 12"),
        (with(7, "  Explode"), 7, "unknown ToyAction variant `Explode` (expected one of: Transfer, Shock)"),
        (with(7, "  Transfer{from=1 amount=500 to=2}"), 7, "expected `to=`"),
        (with(7, "  Transfer{from=1 to=2 amount=5.00}"), 7, "whole cents"),
        (with(10, "Shock{n=2}"), 10, "expected `tick 4"),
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
