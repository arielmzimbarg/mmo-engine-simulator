//! The event rule (`src/events.rs`): the state holds only the current tick's
//! events, `step` clears and returns them, reading never changes the checksum or
//! a replay, and the state does not grow with the number of ticks.

use crate::common::{buy, deposit, grant, list, market_script, run_logged, script, spawn, world};
use game_core::canon::to_bytes;
use game_core::replay;
use game_core::{Checksum, Sim, Snapshot};
use game_world::WorldSetup;
use game_world::{WorldEvent, WorldEventRecord, WorldState};

/// Phase of a tick that produces an event: arrivals, actions, spawns.
fn phase(ev: &WorldEvent) -> u8 {
    match ev {
        WorldEvent::Moved { .. } => 0,
        WorldEvent::Trade { .. } | WorldEvent::EnemyDespawned { .. } => 1,
        WorldEvent::EnemySpawned { .. } => 2,
    }
}

#[test]
fn events_hold_only_the_current_tick_and_step_returns_them() {
    let (mut events_seen, mut mixed_ticks) = (0, 0);
    for seed in 1..=40 {
        let mut w = <WorldState as Sim>::new(seed, &WorldSetup::sample());
        for actions in market_script(seed, 300) {
            let returned: Vec<WorldEventRecord> = w.step(&actions).to_vec();
            assert_eq!(w.events(), &returned[..], "step returns exactly the stored events");
            assert_eq!(w.tick_events, returned);
            assert!(returned.iter().all(|r| r.tick == w.tick), "seed {seed} tick {}: an older event survived", w.tick);
            // In tick order: arrivals (Moved), then action events, then spawns.
            let phases: Vec<u8> = returned.iter().map(|r| phase(&r.event)).collect();
            assert!(phases.windows(2).all(|p| p[0] <= p[1]), "seed {seed} tick {}: {phases:?}", w.tick);
            events_seen += returned.len();
            mixed_ticks += usize::from(phases.first() != phases.last());
        }
    }
    assert!(events_seen > 1_500 && mixed_ticks > 50, "too weak: {events_seen} events, {mixed_ticks} mixed ticks");
}

/// A live game reads the events after every tick; a replay re-run never does.
/// Both must produce the same checksum at every tick.
#[test]
fn reading_events_changes_neither_the_checksum_nor_the_replay() {
    let seed = 20_261_206;
    let actions = market_script(seed, 300);
    let (recorded_end, rep) = replay::record::<WorldState>(seed, &WorldSetup::sample(), &actions);

    let mut game = <WorldState as Sim>::new(seed, &WorldSetup::sample());
    assert_eq!(Checksum::of(&game), rep.start);
    let mut read = 0;
    for (i, a) in actions.iter().enumerate() {
        let events = game.step(a).to_vec();
        let before = Checksum::of(&game);
        // Read them again, the way a game server might (send, log, inspect).
        read += game.events().len() + events.len();
        let _copy: Vec<WorldEventRecord> = game.events().to_vec();
        assert_eq!(Checksum::of(&game), before, "reading changed the checksum");
        assert_eq!(Checksum::of(&game), rep.ticks[i].checksum, "tick {} differs from the replay", i + 1);
    }
    assert!(read > 0);
    assert_eq!(game, recorded_end);
    assert_eq!(replay::verify::<WorldState>(&rep, &WorldSetup::sample()).unwrap(), game);
}

/// The events are still part of the state each tick, so the checksum (and so
/// every replay) still checks them: a wrong event makes a different checksum.
#[test]
fn the_checksum_still_covers_the_current_tick_events() {
    let (w, _) = run_logged(7, &market_script(7, 60));
    let mut wrong = w.clone();
    let fake = WorldEventRecord {
        tick: w.tick,
        event: WorldEvent::EnemyDespawned { enemy: game_contracts::EntityId(1), region: crate::common::r("ashford") },
    };
    wrong.tick_events.push(fake);
    assert_ne!(Checksum::of(&wrong), Checksum::of(&w));
    // A snapshot keeps the current tick's events.
    let mut busy = <WorldState as Sim>::new(7, &WorldSetup::sample());
    for a in market_script(7, 300) {
        if !busy.step(&a).is_empty() {
            let back: WorldState = Snapshot::take(&busy).restore().unwrap();
            assert_eq!(back.events(), busy.events());
            assert_eq!(back, busy);
        }
    }
}

#[test]
fn events_from_apply_join_the_current_tick_and_are_cleared_by_the_next_step() {
    let mut w = world(); // no spawning
    w.step(&[spawn(1, "millbrook"), spawn(2, "millbrook"), grant(1, "wolf_pelt", 2), deposit(2, 1_000)]);
    assert!(w.events().is_empty());
    // Outside `step` (as tests and tools do): the trade is logged at tick 1.
    w.apply(&list(1, "millbrook", "wolf_pelt", 2, 65)).unwrap();
    w.apply(&buy(2, 1, 1)).unwrap();
    assert_eq!(w.events().len(), 1);
    assert_eq!(w.events()[0].tick, 1);
    assert!(matches!(w.events()[0].event, WorldEvent::Trade { .. }));
    // The next step starts a new tick with an empty list.
    assert!(w.step(&[]).is_empty());
    assert!(w.events().is_empty());
    assert_eq!(w.tick, 2);
}

/// The old design kept every event forever; now the encoded state stays the same
/// size however long the game runs. Travel script (no listings, at most 6
/// players and 6 enemies), 5000 ticks: the largest state in ticks 4501..=5000
/// is at most 128 bytes bigger than in ticks 501..=1000, and no tick holds more
/// than 8 events (6 arrivals + 2 spawns; spawn and travel actions log nothing).
/// (Measured when written: about 1.5 KB throughout, while the events of the
/// game add up to about 82 KB, which the old design kept in the state.)
#[test]
fn state_size_does_not_grow_with_the_number_of_ticks() {
    for seed in 1..=3 {
        let mut w = <WorldState as Sim>::new(seed, &WorldSetup::sample());
        let (mut early, mut late, mut total) = (0, 0, 0);
        for (t, a) in script(seed, 5_000).iter().enumerate() {
            let n = w.step(a).len();
            assert!(n <= 8, "seed {seed} tick {}: {n} events", t + 1);
            total += n;
            let size = to_bytes(&w).len();
            if (500..1_000).contains(&t) {
                early = early.max(size);
            }
            if t >= 4_500 {
                late = late.max(size);
            }
        }
        assert!(late <= early + 128, "seed {seed}: state grew from {early} to {late} bytes");
        assert!(total > 1_500, "seed {seed}: only {total} events; the old design would have kept them all");
    }
}
