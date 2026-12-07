//! Fight replays in core's replay format (`game_combat::replay`): record a
//! fight with orders, write it as text, read it back, verify it; any change
//! to an order, the starting fight, or the state layout is caught.

use crate::common::{ailment_fight, rich_orders};
use game_combat::replay::{record, verify};
use game_combat::{Action, Fight, Order};
use game_contracts::EntityId;
use game_core::Rng;
use game_core::hash::Checksum;
use game_core::replay::{Replay, ReplayError};

/// A recorded fight: the starting fight, and every round's orders.
fn script(seed: u64) -> (Fight, Vec<Vec<Order>>) {
    let initial = ailment_fight(seed);
    let mut f = initial.clone();
    let mut g = Rng::from_state(seed);
    let mut rounds = Vec::new();
    while !f.is_over() {
        let orders = rich_orders(&f, &mut g, true);
        f.play_round(&orders).unwrap();
        rounds.push(orders);
    }
    (initial, rounds)
}

#[test]
fn a_recorded_fight_verifies_and_round_trips_as_text() {
    for seed in 0..5 {
        let (initial, rounds) = script(seed);
        let (end, rep) = record(seed, initial.clone(), &rounds);
        assert!(end.is_over());
        assert_eq!(rep.ticks.len(), rounds.len());
        assert_eq!(rep.start, Checksum::of(&initial));
        let text = rep.to_text();
        let back: Replay<Order> = Replay::from_text(&text).unwrap();
        assert_eq!(back, rep);
        assert_eq!(verify(initial, &back).unwrap(), end);
    }
}

#[test]
fn a_changed_order_is_caught_at_its_round() {
    let (initial, rounds) = script(2);
    let (_, mut rep) = record(2, initial.clone(), &rounds);
    let n = rep.ticks.iter().position(|t| !t.actions.is_empty()).expect("some round has orders");
    // Replace that round's first order by a Defend.
    let actor = rep.ticks[n].actions[0].actor;
    rep.ticks[n].actions[0] = Order::new(actor, Action::Defend);
    match verify(initial, &rep) {
        Err(ReplayError::Divergence { tick, .. }) => assert_eq!(tick, n as u64 + 1),
        other => panic!("expected a divergence at round {}, got {other:?}", n + 1),
    }
}

#[test]
fn another_starting_fight_is_caught_at_round_zero() {
    let (initial, rounds) = script(3);
    let (_, rep) = record(3, initial.clone(), &rounds);
    let mut other = initial;
    other.players[0].hp -= 1;
    assert!(matches!(verify(other, &rep), Err(ReplayError::Divergence { tick: 0, .. })));
}

#[test]
fn a_tampered_checksum_and_a_wrong_schema_are_caught() {
    let (initial, rounds) = script(4);
    let (_, mut rep) = record(4, initial.clone(), &rounds);
    let last = rep.ticks.len();
    rep.ticks[last - 1].checksum = Checksum(rep.ticks[last - 1].checksum.0 ^ 1);
    assert!(matches!(verify(initial.clone(), &rep), Err(ReplayError::Divergence { tick, .. }) if tick == last as u64));
    let (_, mut rep) = record(4, initial.clone(), &rounds);
    rep.schema ^= 1;
    assert!(matches!(verify(initial, &rep), Err(ReplayError::SchemaMismatch { .. })));
}

#[test]
fn a_refused_round_replays_identically() {
    // A round with a bad order changes nothing, in the recording and the replay.
    let (initial, _) = script(1);
    let bad = vec![Order::new(EntityId(999), Action::Defend)];
    let rounds = vec![Vec::new(), bad, Vec::new()];
    let (end, rep) = record(1, initial.clone(), &rounds);
    assert_eq!(rep.ticks[0].checksum, rep.ticks[1].checksum, "the refused round changed nothing");
    assert_eq!(end.round, 2);
    assert_eq!(verify(initial, &rep).unwrap(), end);
}

#[test]
fn an_empty_replay_still_checks_the_starting_fight() {
    // No rounds to diverge in: only the start checksum can tell the fights apart.
    let (initial, _) = script(6);
    let (end, rep) = record(6, initial.clone(), &[]);
    assert_eq!(end, initial);
    assert_eq!(verify(initial.clone(), &rep).unwrap(), initial);
    let other = ailment_fight(7);
    assert!(matches!(verify(other, &rep), Err(ReplayError::Divergence { tick: 0, .. })));
}
