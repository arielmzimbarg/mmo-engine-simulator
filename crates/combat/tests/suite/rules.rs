//! Rules, one at a time, on hand-built 1-vs-1 fights (no orders), between
//! `Wild` fighters: the first version's rules.

use crate::common::{duel, rng, stats, wild_fighter as fighter};
use game_combat::{
    CombatEvent, Fight, Outcome, RoundError, Side, a_acts_first, attack_damage, base_damage, run_fight,
};
use game_contracts::{EntityId, GameEvent};
use game_core::Rng;

#[test]
fn base_damage_is_attack_minus_defense_at_least_one() {
    assert_eq!(base_damage(10, 3), 7);
    assert_eq!(base_damage(4, 3), 1);
    assert_eq!(base_damage(3, 3), 1);
    assert_eq!(base_damage(3, 10), 1);
    assert_eq!(base_damage(0, u32::MAX), 1);
    assert_eq!(base_damage(u32::MAX, 0), u32::MAX);
}

#[test]
fn crit_doubles_damage() {
    assert_eq!(attack_damage(10, 3, false), 7);
    assert_eq!(attack_damage(10, 3, true), 14);
    assert_eq!(attack_damage(1, 9, true), 2);
    assert_eq!(attack_damage(u32::MAX, 0, true), u32::MAX);
}

#[test]
fn faster_fighter_acts_first_whatever_the_side() {
    let fast = stats(50, 5, 0, 9, 0);
    let slow = stats(50, 5, 0, 2, 0);
    for seed in 0..50 {
        for (a, b) in [(fighter(1, &fast), fighter(2, &slow)), (fighter(2, &slow), fighter(1, &fast))] {
            let f = run_fight(vec![a], vec![b], rng(seed)).fight;
            // Every round starts with the fast fighter (id 1) attacking.
            for pair in f.events.chunks(2) {
                assert!(matches!(pair[0], CombatEvent::Damage { attacker: EntityId(1), .. }));
            }
        }
    }
    let mut r = rng(0);
    let before = r.clone();
    assert!(a_acts_first(3, 2, &mut r));
    assert!(!a_acts_first(2, 3, &mut r));
    assert_eq!(r, before, "no draw without a tie");
}

#[test]
fn speed_tie_is_one_draw_below_2() {
    let mut a_first = 0;
    for seed in 0..200 {
        let mut r = rng(seed);
        let mut expect = r.clone();
        let got = a_acts_first(4, 4, &mut r);
        assert_eq!(got, expect.below(2) == 0);
        assert_eq!(r, expect, "exactly one draw");
        a_first += got as u32;
    }
    assert!((60..=140).contains(&a_first), "a went first {a_first}/200");
}

#[test]
fn crit_chance_one_always_crits_zero_never() {
    let always = stats(100, 6, 1, 2, 10_000);
    let never = stats(100, 6, 1, 1, 0);
    for seed in 0..20 {
        let f = run_fight(vec![fighter(1, &always)], vec![fighter(2, &never)], rng(seed)).fight;
        for e in &f.events {
            if let CombatEvent::Damage { attacker, amount, crit, .. } = *e {
                assert_eq!(crit, attacker == EntityId(1));
                assert_eq!(amount, if crit { 10 } else { 5 });
            }
        }
    }
}

#[test]
fn crit_rate_follows_crit_chance() {
    let s = stats(1_000_000, 1, 0, 1, 2_500);
    let mut f = duel(fighter(1, &s), fighter(2, &s), 7);
    for _ in 0..1000 {
        f.play_round(&[]).unwrap();
    }
    let crits = f.events.iter().filter(|e| matches!(e, CombatEvent::Damage { crit: true, .. })).count();
    assert_eq!(f.events.len(), 2000);
    assert!((400..=600).contains(&crits), "crits {crits}/2000 at 25%");
}

#[test]
fn defeat_ends_the_fight_at_once() {
    // A one-shots B before B can act.
    let a = stats(10, 50, 0, 5, 0);
    let b = stats(10, 50, 0, 1, 0);
    let r = run_fight(vec![fighter(1, &a)], vec![fighter(2, &b)], rng(3));
    assert_eq!(r.winner, Some(Side::Players));
    assert_eq!(r.rounds, 1);
    assert_eq!(
        r.events,
        vec![
            GameEvent::Damage { attacker: EntityId(1), target: EntityId(2), amount: 50, crit: false },
            GameEvent::Defeated { entity: EntityId(2), by: EntityId(1) },
        ]
    );
    assert_eq!(r.fight.enemies[0].hp, 0);
    assert_eq!(r.fight.players[0].hp, 10);
    assert_eq!(r.fight.outcome, Outcome::Won { side: Side::Players });
}

#[test]
fn hp_tracks_damage_until_defeat() {
    // 10 hp, 3 damage per hit, no crits: B falls on A's 4th hit (round 4).
    let a = stats(20, 5, 0, 2, 0);
    let b = stats(10, 2, 2, 1, 0);
    let mut f = duel(fighter(1, &a), fighter(2, &b), 0);
    for round in 1..=3 {
        f.play_round(&[]).unwrap();
        assert_eq!(f.enemies[0].hp, 10 - 3 * round);
        assert_eq!(f.players[0].hp, 20 - 2 * round);
        assert!(!f.is_over());
    }
    f.play_round(&[]).unwrap();
    assert_eq!(f.winner(), Some(Side::Players));
    assert_eq!((f.players[0].hp, f.enemies[0].hp, f.round), (14, 0, 4));
    let before = f.clone();
    assert_eq!(f.play_round(&[]), Err(RoundError::FightOver));
    assert_eq!(f, before, "no rounds after the end");
}

#[test]
fn small_fights_always_end_in_exactly_one_defeat() {
    let mut g = Rng::from_state(99);
    for seed in 0..500 {
        let a = stats(1 + g.below(40) as u32, g.below(8) as u32, g.below(8) as u32, 1, 3_000);
        let b = stats(1 + g.below(40) as u32, g.below(8) as u32, g.below(8) as u32, 1, 3_000);
        let r = run_fight(vec![fighter(1, &a)], vec![fighter(2, &b)], rng(seed));
        let defeats = r.events.iter().filter(|e| matches!(e, GameEvent::Defeated { .. })).count();
        assert_eq!(defeats, 1, "max_hp <= MAX_ROUNDS always ends in a defeat");
        assert!(matches!(r.events.last(), Some(GameEvent::Defeated { .. })));
        let (winner, loser) = match r.winner.unwrap() {
            Side::Players => (&r.fight.players[0], &r.fight.enemies[0]),
            Side::Enemies => (&r.fight.enemies[0], &r.fight.players[0]),
        };
        assert!(winner.hp > 0 && loser.hp == 0);
    }
}

#[test]
#[should_panic(expected = "cannot fight itself")]
fn a_fighter_cannot_fight_itself() {
    let s = stats(5, 1, 0, 1, 0);
    Fight::new(vec![fighter(1, &s)], vec![fighter(1, &s)], rng(0));
}
