//! Independent check: the first version's 1-vs-1 rules, written plainly
//! without using any of the crate's code, compared with `run_fight` over many
//! seeds and small random stat blocks. A 1-vs-1 fight without orders between
//! `Wild` fighters of equal level must still play exactly like this (same
//! events, same draws). The full team rules have their own reference in
//! `team_reference.rs`.

use crate::common::{stats, wild_fighter as fighter};
use game_combat::{MAX_ROUNDS, Side, run_fight};
use game_contracts::{EntityId, GameEvent, StatBlock};
use game_core::{Rng, StreamId};

struct RefResult {
    winner: Option<u64>,
    rounds: u32,
    events: Vec<GameEvent>,
    rng_state: u64,
}

/// The rules, as plainly as possible: i64 hp, one loop, array indices.
fn reference(seed: u64, s: [&StatBlock; 2], ids: [u64; 2]) -> RefResult {
    let mut rng = Rng::for_stream(seed, StreamId::COMBAT);
    let mut hp = [s[0].max_hp as i64, s[1].max_hp as i64];
    let mut events = Vec::new();
    for round in 1..=1000u32 {
        let order = if s[0].speed > s[1].speed {
            [0, 1]
        } else if s[0].speed < s[1].speed {
            [1, 0]
        } else if rng.below(2) == 0 {
            [0, 1]
        } else {
            [1, 0]
        };
        for i in order {
            let j = 1 - i;
            let crit = (rng.below(10_000) as i64) < s[i].crit_chance.raw();
            let mut dmg = (s[i].attack as i64 - s[j].defense as i64).max(1);
            if crit {
                dmg *= 2;
            }
            events.push(GameEvent::Damage {
                attacker: EntityId(ids[i]),
                target: EntityId(ids[j]),
                amount: dmg as u32,
                crit,
            });
            hp[j] -= dmg;
            if hp[j] <= 0 {
                events.push(GameEvent::Defeated { entity: EntityId(ids[j]), by: EntityId(ids[i]) });
                return RefResult { winner: Some(ids[i]), rounds: round, events, rng_state: rng.state() };
            }
        }
    }
    RefResult { winner: None, rounds: 1000, events, rng_state: rng.state() }
}

pub fn random_stats(g: &mut Rng) -> StatBlock {
    const CRITS: [i64; 5] = [0, 1, 2_500, 5_000, 10_000];
    stats(
        1 + g.below(30) as u32,
        g.below(13) as u32,
        g.below(13) as u32,
        1 + g.below(3) as u32, // speeds 1..=3: many ties
        CRITS[g.below(5) as usize],
    )
}

fn check(seed: u64, sa: &StatBlock, sb: &StatBlock) {
    let r = reference(seed, [sa, sb], [10, 20]);
    let got = run_fight(vec![fighter(10, sa)], vec![fighter(20, sb)], Rng::for_stream(seed, StreamId::COMBAT));
    let ctx = format!("seed {seed}, a {sa:?}, b {sb:?}");
    assert_eq!(got.events, r.events, "events differ: {ctx}");
    let winner = got.winner.map(|side| if side == Side::Players { 10 } else { 20 });
    assert_eq!(winner, r.winner, "winner differs: {ctx}");
    assert_eq!(got.rounds, r.rounds, "rounds differ: {ctx}");
    assert_eq!(got.fight.rng.state(), r.rng_state, "stream position differs: {ctx}");
}

#[test]
fn matches_reference_on_random_small_fights() {
    let mut g = Rng::from_state(0xc0ba7);
    let mut outcomes = [0u32; 3]; // a won, b won, draw
    for seed in 0..3_000u64 {
        let (sa, sb) = (random_stats(&mut g), random_stats(&mut g));
        check(seed, &sa, &sb);
        let w = reference(seed, [&sa, &sb], [10, 20]).winner;
        outcomes[match w { Some(10) => 0, Some(_) => 1, None => 2 }] += 1;
    }
    // The sample is varied enough to mean something: both sides win often.
    assert!(outcomes[0] > 500 && outcomes[1] > 500, "outcomes {outcomes:?}");
}

#[test]
fn matches_reference_exhaustively_on_tiny_fights() {
    // Every combination of tiny stats, a few seeds each.
    let mut n = 0;
    for hp_a in 1..=4 {
        for hp_b in 1..=4 {
            for (atk_a, def_b) in [(0, 0), (3, 1), (1, 3), (5, 5)] {
                for (speed_a, speed_b) in [(1, 1), (1, 2), (2, 1)] {
                    for crit in [0, 5_000, 10_000] {
                        let sa = stats(hp_a, atk_a, 1, speed_a, crit);
                        let sb = stats(hp_b, 2, def_b, speed_b, 10_000 - crit);
                        for seed in 0..4 {
                            check(seed, &sa, &sb);
                            n += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(n, 4 * 4 * 4 * 3 * 3 * 4);
}

#[test]
fn matches_reference_at_the_round_cap() {
    let s = stats(5_000, 0, 0, 2, 0);
    for seed in 0..5 {
        check(seed, &s, &s);
    }
    let got = run_fight(vec![fighter(1, &s)], vec![fighter(2, &s)], Rng::for_stream(0, StreamId::COMBAT));
    assert_eq!((got.winner, got.rounds), (None, MAX_ROUNDS));
    assert_eq!(got.events.len(), 2 * MAX_ROUNDS as usize);
}
