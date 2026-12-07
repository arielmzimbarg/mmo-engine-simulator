//! Determinism: replays, snapshots, golden checksum, event log contract.

use crate::common::{market_script, run_logged, script};
use game_contracts::{EntityId, RegionId};
use game_contracts::events::{EventLog, parse_events, write_events};
use game_core::canon::{schema_hash, schema_of};
use game_core::replay::{self, ReplayError};
use game_core::{Checksum, Replay, Sim, Snapshot};
use game_world::WorldSetup;
use game_world::sim::sample_data;
use game_world::{WorldAction, WorldEvent, WorldState};

const SEED: u64 = 20_261_206;
const TICKS: usize = 300;

#[test]
fn replay_records_and_verifies_through_text() {
    let (end, rep) = replay::record::<WorldState>(SEED, &WorldSetup::sample(), &script(SEED, TICKS));
    let text = rep.to_text();
    let back = Replay::<WorldAction>::from_text(&text).unwrap();
    assert_eq!(back, rep);
    assert_eq!(replay::verify::<WorldState>(&back, &WorldSetup::sample()).unwrap(), end);
}

#[test]
fn market_replay_records_and_verifies_through_text() {
    let (end, rep) = replay::record::<WorldState>(SEED, &WorldSetup::sample(), &market_script(SEED, TICKS));
    let (played, log) = run_logged(SEED, &market_script(SEED, TICKS));
    assert_eq!(played, end, "a game reading events every tick ends in the recorded state");
    assert!(log.iter().any(|r| matches!(r.event, WorldEvent::Trade { .. })), "script too weak");
    let text = rep.to_text();
    for action in ["Buy", "List", "Cancel", "SellToTrader", "Deposit", "Grant"] {
        assert!(text.contains(&format!("  {action}{{entity=")), "{action} is in the replay text");
    }
    let back = Replay::<WorldAction>::from_text(&text).unwrap();
    assert_eq!(back, rep);
    assert_eq!(replay::verify::<WorldState>(&back, &WorldSetup::sample()).unwrap(), end);
}

#[test]
fn tampered_replay_reports_the_tick() {
    let (_, mut rep) = replay::record::<WorldState>(SEED, &WorldSetup::sample(), &script(SEED, TICKS));
    // Entity 99 never appears in the script, so this spawn is always accepted.
    rep.ticks[149].actions.push(WorldAction::Spawn { entity: EntityId(99), region: RegionId::new("ashford").unwrap() });
    match replay::verify::<WorldState>(&rep, &WorldSetup::sample()) {
        Err(ReplayError::Divergence { tick, .. }) => assert_eq!(tick, 150),
        other => panic!("expected divergence, got {other:?}"),
    }
}

#[test]
fn seed_is_part_of_state() {
    assert_ne!(Checksum::of(&<WorldState as Sim>::new(1, &WorldSetup::sample())), Checksum::of(&<WorldState as Sim>::new(2, &WorldSetup::sample())));
}

#[test]
fn snapshot_round_trips_mid_journey() {
    let mut w = <WorldState as Sim>::new(SEED, &WorldSetup::sample());
    for a in script(SEED, 50) {
        w.step(&a);
    }
    let snap = Snapshot::take(&w);
    let back: WorldState = snap.restore().unwrap();
    assert_eq!(back, w);
}

#[test]
fn snapshot_round_trips_with_open_listings() {
    let mut w = <WorldState as Sim>::new(SEED, &WorldSetup::sample());
    let mut checked = 0;
    for a in market_script(SEED, TICKS) {
        w.step(&a);
        // Every tick with open listings, a fee collected and money in a wallet.
        let busy = !w.listings.is_empty()
            && w.regions.values().any(|n| n.treasury.cents() > 0)
            && w.entities.values().any(|e| e.wallet.cents() > 0 && !e.items.is_empty());
        if busy {
            let back: WorldState = Snapshot::take(&w).restore().unwrap();
            assert_eq!(back, w, "tick {}", w.tick);
            checked += 1;
        }
    }
    assert!(checked > 50, "script too weak: {checked} busy ticks");
}

// Pinned: the same seed and script give this checksum on every run and machine.
// Re-pinned when markets, then enemy spawning, were added (new state fields and
// spawn draws change every checksum), when the state started keeping only
// the current tick's events (`tick_events`), and when traders started selling
// (stock, buybacks, the buyback window).
const GOLDEN_FINAL: &str = "998fc85a6e8a767b";
const GOLDEN_MARKET_FINAL: &str = "6c510e1ac50af31a";
const GOLDEN_SCHEMA: &str = "e0fa7c729e0809c4";

#[test]
fn golden_checksums() {
    let (end, _) = replay::record::<WorldState>(SEED, &WorldSetup::sample(), &script(SEED, TICKS));
    assert_eq!(Checksum::of(&end).to_string(), GOLDEN_FINAL);
    let (end, _) = replay::record::<WorldState>(SEED, &WorldSetup::sample(), &market_script(SEED, TICKS));
    assert_eq!(Checksum::of(&end).to_string(), GOLDEN_MARKET_FINAL);
    assert_eq!(format!("{:016x}", schema_hash::<WorldState>()), GOLDEN_SCHEMA, "{}", schema_of::<WorldState>());
}

#[test]
fn event_log_is_a_valid_contract_file() {
    for actions in [script(SEED, TICKS), market_script(SEED, TICKS)] {
        // The whole game's events, collected tick by tick like a game does.
        let (end, log) = run_logged(SEED, &actions);
        assert_eq!(end, replay::record::<WorldState>(SEED, &WorldSetup::sample(), &actions).0);
        assert!(!log.is_empty());
        // Enemy events have no contracts kind: exactly those are left out.
        for r in &log {
            let enemy = matches!(r.event, WorldEvent::EnemySpawned { .. } | WorldEvent::EnemyDespawned { .. });
            assert_eq!(r.to_event_record().is_none(), enemy, "{r:?}");
        }
        let records: Vec<_> = log.iter().filter_map(|r| r.to_event_record()).collect();
        assert!(!records.is_empty() && records.len() < log.len(), "script too weak");
        let log = EventLog { comments: vec![], events: records };
        let text = write_events(&log);
        let parsed = parse_events("events.txt", &text, &sample_data()).unwrap();
        assert_eq!(parsed, log);
    }
}
