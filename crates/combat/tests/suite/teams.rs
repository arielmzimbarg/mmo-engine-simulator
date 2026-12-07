//! Team fights: sizes, turn order, random targets, how a fight ends.

use crate::common::{fighter, rng, stats};
use game_combat::{
    Action, CombatEvent, Fight, Fighter, MAX_ENEMIES, MAX_PLAYERS, MAX_ROUNDS, Order, Outcome, Side, a_acts_first,
    run_fight, turn_order,
};
use game_contracts::EntityId;
use game_core::Rng;
use std::collections::BTreeMap;

fn team(first_id: u64, n: u64) -> Vec<Fighter> {
    (0..n).map(|i| fighter(first_id + i, &stats(30, 5, 1, 3, 1_000))).collect()
}

#[test]
fn three_players_against_five_enemies_is_the_largest_fight() {
    assert_eq!((MAX_PLAYERS, MAX_ENEMIES), (3, 5));
    for (p, e) in [(1, 1), (3, 1), (1, 5), (3, 5), (2, 3)] {
        let r = run_fight(team(1, p), team(100, e), rng(p * 10 + e));
        assert!(r.winner.is_some(), "{p} vs {e}");
    }
}

#[test]
#[should_panic(expected = "1..=3 players, got 4")]
fn four_players_is_too_many() {
    Fight::new(team(1, 4), team(100, 1), rng(0));
}

#[test]
#[should_panic(expected = "1..=5 enemies, got 6")]
fn six_enemies_is_too_many() {
    Fight::new(team(1, 1), team(100, 6), rng(0));
}

#[test]
#[should_panic(expected = "1..=3 players, got 0")]
fn a_fight_needs_players() {
    Fight::new(Vec::new(), team(100, 1), rng(0));
}

#[test]
#[should_panic(expected = "1..=5 enemies, got 0")]
fn a_fight_needs_enemies() {
    Fight::new(team(1, 1), Vec::new(), rng(0));
}

#[test]
#[should_panic(expected = "appear twice")]
fn ids_are_unique_within_a_side() {
    Fight::new(vec![fighter(1, &stats(5, 1, 0, 1, 0)), fighter(1, &stats(5, 1, 0, 1, 0))], team(100, 1), rng(0));
}

#[test]
#[should_panic(expected = "must start with hp > 0")]
fn everyone_starts_standing() {
    let mut down = fighter(2, &stats(5, 1, 0, 1, 0));
    down.hp = 0;
    Fight::new(team(1, 1), vec![fighter(100, &stats(5, 1, 0, 1, 0)), down], rng(0));
}

#[test]
fn turn_order_is_by_speed_without_draws() {
    let mut r = rng(0);
    let before = r.clone();
    assert_eq!(turn_order(&[3, 9, 1, 5], &mut r), vec![1, 3, 0, 2]);
    assert_eq!(turn_order(&[], &mut r), Vec::<usize>::new());
    assert_eq!(r, before, "no draw without a tie");
}

#[test]
fn two_way_tie_matches_a_acts_first() {
    for seed in 0..200 {
        for speeds in [[4, 4], [4, 2], [2, 4]] {
            let (mut x, mut y) = (rng(seed), rng(seed));
            let a_first = turn_order(&speeds, &mut x)[0] == 0;
            assert_eq!(a_first, a_acts_first(speeds[0], speeds[1], &mut y));
            assert_eq!(x, y, "same draws");
        }
    }
}

#[test]
fn a_tie_of_k_is_k_minus_1_draws_and_every_order_is_possible() {
    // Speeds: 7 (alone), three tied at 5, 2 (alone).
    let speeds = [5, 7, 5, 2, 5];
    let mut seen = BTreeMap::new();
    for seed in 0..600 {
        let mut r = rng(seed);
        let mut expect = r.clone();
        let order = turn_order(&speeds, &mut r);
        assert_eq!((order[0], order[4]), (1, 3));
        // The documented draws: below(3) picks the first of [0, 2, 4], below(2) the next.
        let mut tied = vec![0, 2, 4];
        let first = tied.remove(expect.below(3) as usize);
        let second = tied.remove(expect.below(2) as usize);
        assert_eq!(order[1..4], [first, second, tied[0]], "seed {seed}");
        assert_eq!(r, expect, "exactly two draws");
        *seen.entry(order).or_insert(0) += 1;
    }
    assert_eq!(seen.len(), 6);
    assert!(seen.values().all(|&n| (60..=140).contains(&n)), "{seen:?}");
}

#[test]
fn random_targets_are_uniform_over_active_opponents() {
    // One `Wild` enemy attacks three players: one draw below(3) per attack
    // (and no tie draws: all speeds differ).
    let mut hits = BTreeMap::new();
    for seed in 0..300 {
        let players = vec![
            fighter(1, &stats(100, 0, 0, 1, 0)),
            fighter(2, &stats(100, 0, 0, 2, 0)),
            fighter(3, &stats(100, 0, 0, 3, 0)),
        ];
        let wild = fighter(9, &stats(100, 1, 0, 5, 0)).with_tactics(game_combat::Tactics::Wild);
        let mut f = Fight::new(players, vec![wild], rng(seed));
        let mut expect = f.rng.clone();
        let target = [1, 2, 3][expect.below(3) as usize];
        f.play_round(&[]).unwrap();
        let hit = CombatEvent::Damage { attacker: EntityId(9), target: EntityId(target), amount: 1, crit: false };
        assert_eq!(f.events[0], hit);
        *hits.entry(target).or_insert(0) += 1;
    }
    assert!(hits.values().all(|&n| (70..=130).contains(&n)), "{hits:?}");
}

#[test]
fn defeated_and_fled_fighters_are_never_targeted() {
    let mut g = Rng::from_state(5);
    let mut fled = 0;
    for seed in 0..200 {
        let mut f = Fight::new(team(1, 3), team(100, 5), rng(seed));
        while !f.is_over() {
            // Players 1 and 2 often try to flee.
            let orders: Vec<Order> = [EntityId(1), EntityId(2)]
                .into_iter()
                .filter(|&id| f.fighter(id).unwrap().is_active() && g.below(2) == 0)
                .map(|id| Order::new(id, Action::Flee))
                .collect();
            f.play_round(&orders).unwrap();
        }
        let mut out = std::collections::BTreeSet::new();
        for e in &f.events {
            match *e {
                CombatEvent::Damage { target, .. } => assert!(!out.contains(&target), "seed {seed}: hit on {target:?}"),
                CombatEvent::Defeated { entity, .. } | CombatEvent::FleeAttempted { entity, escaped: true } => {
                    out.insert(entity);
                }
                _ => {}
            }
        }
        fled += f.players.iter().filter(|p| p.fled).count();
    }
    assert!(fled > 100, "only {fled} escapes: the test means little");
}

#[test]
fn fighters_defeated_mid_round_lose_their_turn() {
    // Two fast enemies finish the slow player 2 before it acts.
    let players = vec![fighter(1, &stats(100, 1, 0, 1, 0)), fighter(2, &stats(2, 50, 0, 1, 0))];
    let enemies = vec![fighter(101, &stats(100, 1, 0, 9, 0)), fighter(102, &stats(100, 1, 0, 8, 0))];
    let mut f = Fight::new(players, enemies, rng(0));
    let at = |e| Order::new(EntityId(e), Action::Attack { target: Some(EntityId(2)) });
    f.play_round(&[at(101), at(102)]).unwrap();
    let attackers: Vec<u64> = f
        .events
        .iter()
        .filter_map(|e| match e {
            CombatEvent::Damage { attacker, .. } => Some(attacker.0),
            _ => None,
        })
        .collect();
    assert_eq!(attackers, vec![101, 102, 1]);
    assert!(f.players[1].is_defeated());
}

#[test]
fn the_last_defeat_ends_the_round_at_once() {
    // Both players fall to the first two (fast) enemies; the other three never act.
    let players = vec![fighter(1, &stats(1, 1, 0, 1, 0)), fighter(2, &stats(1, 1, 0, 1, 0))];
    let enemies: Vec<Fighter> = (0..5).map(|n| fighter(100 + n, &stats(10, 5, 0, 9 - n as u32, 0))).collect();
    let orders = [
        Order::new(EntityId(100), Action::Attack { target: Some(EntityId(1)) }),
        Order::new(EntityId(101), Action::Attack { target: Some(EntityId(2)) }),
    ];
    let mut f = Fight::new(players, enemies, rng(0));
    f.play_round(&orders).unwrap();
    assert_eq!(f.outcome, Outcome::Won { side: Side::Enemies });
    assert_eq!(f.winner(), Some(Side::Enemies));
    assert_eq!(f.events.len(), 4);
}

#[test]
fn fights_without_orders_end_with_a_winner_when_a_side_has_little_hp() {
    // The MAX_ROUNDS promise: a side with at most MAX_ROUNDS hp in total falls
    // before the cap if nobody gives orders, however tanky the other side is.
    let mut g = Rng::from_state(17);
    for seed in 0..200 {
        let players: Vec<Fighter> = (0..1 + g.below(3))
            .map(|n| fighter(1 + n, &stats(1 + g.below(300) as u32, 0, 9, 1 + g.below(3) as u32, 0)))
            .collect();
        let enemies: Vec<Fighter> = (0..1 + g.below(5))
            .map(|n| fighter(100 + n, &stats(100_000, 0, 9, 1 + g.below(3) as u32, 0)))
            .collect();
        let r = run_fight(players, enemies, rng(seed));
        assert_eq!(r.winner, Some(Side::Enemies), "seed {seed}");
        assert!(r.rounds <= MAX_ROUNDS);
    }
}

#[test]
fn fighter_and_side_lookup() {
    let f = Fight::new(team(1, 2), team(100, 3), rng(0));
    assert_eq!(f.side_of(EntityId(2)), Some(Side::Players));
    assert_eq!(f.side_of(EntityId(102)), Some(Side::Enemies));
    assert_eq!(f.side_of(EntityId(3)), None);
    assert_eq!(f.fighter(EntityId(101)).map(|x| x.id), Some(EntityId(101)));
    assert_eq!(f.team(Side::Enemies).len(), 3);
    assert_eq!(Side::Players.other(), Side::Enemies);
}
