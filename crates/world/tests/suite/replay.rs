//! Determinism: replays, snapshots, golden checksum, event log contract.

use crate::common::script;
use game_contracts::{EntityId, RegionId};
use game_contracts::events::{EventLog, parse_events, write_events};
use game_core::canon::{schema_hash, schema_of};
use game_core::replay::{self, ReplayError};
use game_core::{Checksum, Replay, Sim, Snapshot};
use game_world::sim::sample_data;
use game_world::{WorldAction, WorldState};

const SEED: u64 = 20_261_206;
const TICKS: usize = 300;

#[test]
fn replay_records_and_verifies_through_text() {
    let (end, rep) = replay::record::<WorldState>(SEED, &script(SEED, TICKS));
    let text = rep.to_text();
    let back = Replay::<WorldAction>::from_text(&text).unwrap();
    assert_eq!(back, rep);
    assert_eq!(replay::verify::<WorldState>(&back).unwrap(), end);
}

#[test]
fn tampered_replay_reports_the_tick() {
    let (_, mut rep) = replay::record::<WorldState>(SEED, &script(SEED, TICKS));
    // Entity 99 never appears in the script, so this spawn is always accepted.
    rep.ticks[149].actions.push(WorldAction::Spawn { entity: EntityId(99), region: RegionId::new("ashford").unwrap() });
    match replay::verify::<WorldState>(&rep) {
        Err(ReplayError::Divergence { tick, .. }) => assert_eq!(tick, 150),
        other => panic!("expected divergence, got {other:?}"),
    }
}

#[test]
fn seed_is_part_of_state() {
    assert_ne!(Checksum::of(&<WorldState as Sim>::new(1)), Checksum::of(&<WorldState as Sim>::new(2)));
}

#[test]
fn snapshot_round_trips_mid_journey() {
    let mut w = <WorldState as Sim>::new(SEED);
    for a in script(SEED, 50) {
        w.step(&a);
    }
    let snap = Snapshot::take(&w);
    let back: WorldState = snap.restore().unwrap();
    assert_eq!(back, w);
}

// Pinned: the same seed and script give this checksum on every run and machine.
const GOLDEN_FINAL: &str = "35b24729cc504f6a";
const GOLDEN_SCHEMA: &str = "204eccc4cf5a10a2";

#[test]
fn golden_checksums() {
    let (end, _) = replay::record::<WorldState>(SEED, &script(SEED, TICKS));
    assert_eq!(Checksum::of(&end).to_string(), GOLDEN_FINAL);
    assert_eq!(format!("{:016x}", schema_hash::<WorldState>()), GOLDEN_SCHEMA, "{}", schema_of::<WorldState>());
}

#[test]
fn event_log_is_a_valid_contract_file() {
    let (end, _) = replay::record::<WorldState>(SEED, &script(SEED, TICKS));
    assert!(!end.events.is_empty());
    let log = EventLog { comments: vec![], events: end.events.iter().map(|r| r.to_event_record()).collect() };
    let text = write_events(&log);
    let parsed = parse_events("events.txt", &text, &sample_data()).unwrap();
    assert_eq!(parsed, log);
}
