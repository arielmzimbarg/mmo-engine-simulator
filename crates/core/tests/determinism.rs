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

#[test]
fn replay_text_errors_carry_line_numbers() {
    let (_, rep) = replay::record::<ToySim>(SEED, &inputs(3, 6));
    let good = rep.to_text();
    let lines: Vec<&str> = good.lines().collect();
    let with = |n: usize, new: &str| {
        let mut l = lines.clone();
        l[n - 1] = new;
        l.join("\n") + "\n"
    };
    let cases = [
        (with(1, "replay 2"), 1),
        (with(2, "seed 01"), 2),
        (with(3, "schema XYZ"), 3),
        (with(4, "begin 0"), 4),
        (with(5, "tick 2 0000000000000000"), 5),
        (with(6, "tick 2 00"), 6),
        (with(7, "tick 3 0000000000000000 zz"), 7),
        (with(7, "tick 3 0000000000000000 07"), 7),
    ];
    for (text, line) in &cases {
        let e = Replay::<ToyAction>::from_text(text).unwrap_err();
        assert_eq!(e.line, *line, "{e}");
    }
    assert!(Replay::<ToyAction>::from_text(good.trim_end()).is_err(), "missing final newline");
}
