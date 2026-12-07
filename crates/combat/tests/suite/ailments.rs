//! Ailments (poison, stun, sleep), resistances, and items with effects, on
//! hand-built fights. Players are fast and enemies slow (no speed ties), crit
//! chance is 0 (the crit draw is still made), and inflictions use chance 1
//! unless the test is about the chance.

use crate::common::{duel, fighter, item, item_id, kit, rng, stats};
use game_combat::{
    Action, Ailment, AilmentsAfterFight, CombatEvent, Fight, Fighter, Infliction, ItemEffect, Order, Outcome, Rejection,
    RoundError, Side,
    infliction_chance,
};
use game_contracts::{EntityId, GameEvent, ItemId, ItemKind};
use game_core::Fixed;

const P: EntityId = EntityId(1);
const Q: EntityId = EntityId(3);
const E: EntityId = EntityId(2);

fn fx(raw: i64) -> Fixed {
    Fixed::from_raw(raw)
}

/// An offensive item that always lands (before resistance).
fn sure(id: &str, ailment: Ailment, turns: u32, power: u32) -> (ItemId, ItemEffect) {
    let it = item(id, ItemKind::Consumable, 0);
    let inf = Infliction { ailment, chance: Fixed::ONE, turns, power };
    (it.id.clone(), ItemEffect::from_item(&it).inflicting(inf))
}

fn with(f: Fighter, (id, effect): (ItemId, ItemEffect), qty: u32) -> Fighter {
    f.with_item_effect(id, effect, qty)
}

fn throw(actor: EntityId, id: &str, target: EntityId) -> Order {
    Order::new(actor, Action::UseItem { item: item_id(id), target: Some(target) })
}

fn use_on(actor: EntityId, id: &str, target: Option<EntityId>) -> Order {
    Order::new(actor, Action::UseItem { item: item_id(id), target })
}

fn dmg(attacker: EntityId, target: EntityId, amount: u32) -> CombatEvent {
    CombatEvent::Damage { attacker, target, amount, crit: false }
}

fn play(f: &mut Fight, orders: &[Order]) {
    f.play_round(orders).unwrap();
}

/// Events of the last round played (from `mark`).
fn since(f: &Fight, mark: usize) -> Vec<CombatEvent> {
    f.events[mark..].to_vec()
}

// --- The chance -------------------------------------------------------------

#[test]
fn infliction_chance_is_chance_times_one_minus_resistance() {
    assert_eq!(infliction_chance(fx(6_000), Fixed::ZERO), fx(6_000));
    assert_eq!(infliction_chance(fx(6_000), fx(5_000)), fx(3_000));
    assert_eq!(infliction_chance(fx(5_000), fx(2_500)), fx(3_750));
    assert_eq!(infliction_chance(Fixed::ONE, Fixed::ONE), Fixed::ZERO, "resistance 1 is immunity");
    assert_eq!(infliction_chance(Fixed::ONE, Fixed::ZERO), Fixed::ONE);
    // 4 decimals, rounded half away from zero: 0.3333 * 0.6667 = 0.22221... -> 0.2222;
    // 0.0001 * 0.5 = 0.00005 -> 0.0001.
    assert_eq!(infliction_chance(fx(3_333), fx(3_333)), fx(2_222));
    assert_eq!(infliction_chance(fx(1), fx(5_000)), fx(1));
    // Out-of-range inputs are clamped.
    assert_eq!(infliction_chance(fx(20_000), fx(-5_000)), Fixed::ONE);
}

#[test]
fn the_roll_is_one_draw_against_the_resisted_chance() {
    // A 100% sleep powder against resistance 0.5: lands iff below(10000) < 5000.
    let mut landed = 0;
    for seed in 0..400 {
        let p = with(fighter(1, &stats(100, 1, 0, 9, 0)), sure("sleep_powder", Ailment::Sleep, 2, 0), 1);
        let e = fighter(2, &stats(100, 1, 0, 1, 0)).with_resistance(Ailment::Sleep, fx(5_000));
        let mut f = duel(p, e, seed);
        let mut expect = f.rng.clone();
        let hit = expect.below(10_000) < 5_000;
        play(&mut f, &[throw(P, "sleep_powder", E)]);
        let want = if hit {
            CombatEvent::AilmentApplied { source: P, target: E, ailment: Ailment::Sleep, turns: 2 }
        } else {
            CombatEvent::AilmentResisted { source: P, target: E, ailment: Ailment::Sleep }
        };
        assert_eq!(f.events[1], want, "seed {seed}");
        landed += u32::from(hit);
    }
    assert!((160..=240).contains(&landed), "landed {landed}/400 at 50%");
}

#[test]
fn full_resistance_is_immunity_and_still_draws() {
    for seed in 0..50 {
        let p = with(fighter(1, &stats(100, 1, 0, 9, 0)), sure("stun_grenade", Ailment::Stun, 1, 0), 1);
        let e = fighter(2, &stats(100, 1, 0, 1, 0)).with_resistance(Ailment::Stun, Fixed::ONE);
        let mut f = duel(p, e, seed);
        let mut expect = f.rng.clone();
        expect.below(10_000); // the stun roll
        expect.below(10_000); // the enemy's crit
        play(&mut f, &[throw(P, "stun_grenade", E)]);
        assert_eq!(f.events[1], CombatEvent::AilmentResisted { source: P, target: E, ailment: Ailment::Stun });
        assert_eq!(f.rng, expect, "the roll is made even at chance 0");
        assert!(!f.enemies[0].has(Ailment::Stun));
    }
}

// --- Poison -----------------------------------------------------------------

#[test]
fn poison_hits_at_the_start_of_each_turn_then_runs_out() {
    let p = with(fighter(1, &stats(100, 0, 0, 9, 0)), sure("poison_bomb", Ailment::Poison, 3, 4), 1);
    let mut f = duel(p, fighter(2, &stats(100, 1, 0, 1, 0)), 0);
    play(&mut f, &[throw(P, "poison_bomb", E)]);
    assert_eq!(
        f.events,
        vec![
            CombatEvent::ItemUsed { user: P, target: E, item: item_id("poison_bomb"), healed: 0 },
            CombatEvent::AilmentApplied { source: P, target: E, ailment: Ailment::Poison, turns: 3 },
            CombatEvent::PoisonDamage { source: P, target: E, amount: 4 },
            dmg(E, P, 1),
        ]
    );
    assert_eq!(f.enemies[0].ailments[&Ailment::Poison].turns, 2);
    let mark = f.events.len();
    play(&mut f, &[]);
    play(&mut f, &[]);
    assert_eq!(
        since(&f, mark),
        vec![
            dmg(P, E, 1),
            CombatEvent::PoisonDamage { source: P, target: E, amount: 4 },
            dmg(E, P, 1),
            dmg(P, E, 1),
            CombatEvent::PoisonDamage { source: P, target: E, amount: 4 },
            CombatEvent::AilmentEnded { entity: E, ailment: Ailment::Poison },
            dmg(E, P, 1),
        ]
    );
    let mark = f.events.len();
    play(&mut f, &[]);
    assert_eq!(since(&f, mark), vec![dmg(P, E, 1), dmg(E, P, 1)], "no poison after it ran out");
    assert_eq!(f.enemies[0].hp, 100 - 3 * 4 - 3);
    assert_eq!(f.players[0].damage_dealt, 3 * 4 + 3, "poison damage is credited to the thrower");
}

#[test]
fn poison_ignores_defense_and_guard() {
    let p = with(fighter(1, &stats(100, 0, 0, 9, 0)), sure("poison_bomb", Ailment::Poison, 3, 4), 1);
    let mut f = duel(p, fighter(2, &stats(100, 1, 50, 1, 0)), 0);
    play(&mut f, &[throw(P, "poison_bomb", E), Order::new(E, Action::Defend)]);
    play(&mut f, &[]);
    // Round 2: the guard ends at the start of E's turn, but poison comes first anyway.
    assert!(f.events.contains(&CombatEvent::PoisonDamage { source: P, target: E, amount: 4 }));
    assert_eq!(f.enemies[0].hp, 100 - 4 - 4 - 1, "two full ticks, one hit of 1 through defense 50");
}

#[test]
fn poison_can_defeat_and_the_poisoner_gets_the_kill() {
    let p = with(fighter(1, &stats(100, 0, 0, 9, 0)), sure("poison_bomb", Ailment::Poison, 3, 4), 1);
    let mut f = duel(p, fighter(2, &stats(3, 50, 0, 1, 0)).with_xp(20), 0);
    play(&mut f, &[throw(P, "poison_bomb", E)]);
    assert_eq!(
        f.events[2..],
        [
            CombatEvent::PoisonDamage { source: P, target: E, amount: 4 },
            CombatEvent::Defeated { entity: E, by: P },
            CombatEvent::XpAwarded { entity: P, xp: 20 },
        ]
    );
    assert_eq!(f.outcome, Outcome::Won { side: Side::Players });
    assert_eq!(f.players[0].hp, 100, "the enemy fell before it could act");
    assert_eq!(f.players[0].damage_dealt, 3, "only the hp actually removed counts");
    assert!(f.enemies[0].ailments.is_empty(), "ailments are cleared when the fight ends");
    // Contract view: a Damage (from the poisoner, not a crit), then the Defeated.
    assert_eq!(
        f.game_events(),
        vec![
            GameEvent::Damage { attacker: P, target: E, amount: 4, crit: false },
            GameEvent::Defeated { entity: E, by: P },
        ]
    );
}

#[test]
fn reapplying_refreshes_instead_of_stacking() {
    // P poisons for 3 turns at 4; Q, before E's turn, poisons for 2 at 6:
    // 3 turns (the longer), 6 a turn (the stronger), now from Q.
    let p = with(fighter(1, &stats(100, 0, 0, 9, 0)), sure("poison_bomb", Ailment::Poison, 3, 4), 1);
    let q = with(fighter(3, &stats(100, 0, 0, 8, 0)), sure("venom_vial", Ailment::Poison, 2, 6), 1);
    let mut f = Fight::new(vec![p, q], vec![fighter(2, &stats(100, 1, 0, 1, 0))], rng(0));
    play(&mut f, &[throw(P, "poison_bomb", E), throw(Q, "venom_vial", E)]);
    assert_eq!(
        f.events[1..5],
        [
            CombatEvent::AilmentApplied { source: P, target: E, ailment: Ailment::Poison, turns: 3 },
            CombatEvent::ItemUsed { user: Q, target: E, item: item_id("venom_vial"), healed: 0 },
            CombatEvent::AilmentApplied { source: Q, target: E, ailment: Ailment::Poison, turns: 3 },
            CombatEvent::PoisonDamage { source: Q, target: E, amount: 6 },
        ]
    );
    assert_eq!((f.players[0].damage_dealt, f.players[1].damage_dealt), (0, 6));
}

// --- Stun and sleep ---------------------------------------------------------

#[test]
fn a_stunned_fighter_loses_its_turns_then_acts_again() {
    let p = with(fighter(1, &stats(100, 0, 0, 9, 0)), sure("stun_grenade", Ailment::Stun, 2, 0), 1);
    let mut f = duel(p, fighter(2, &stats(100, 5, 0, 1, 0)), 0);
    play(&mut f, &[throw(P, "stun_grenade", E)]);
    play(&mut f, &[]);
    let mark = f.events.len();
    play(&mut f, &[]);
    assert_eq!(
        f.events[..mark],
        [
            CombatEvent::ItemUsed { user: P, target: E, item: item_id("stun_grenade"), healed: 0 },
            CombatEvent::AilmentApplied { source: P, target: E, ailment: Ailment::Stun, turns: 2 },
            CombatEvent::TurnLost { entity: E },
            dmg(P, E, 1),
            CombatEvent::TurnLost { entity: E },
            CombatEvent::AilmentEnded { entity: E, ailment: Ailment::Stun },
        ]
    );
    assert_eq!(since(&f, mark), vec![dmg(P, E, 1), dmg(E, P, 5)], "acts again in round 3");
    assert_eq!(f.players[0].hp, 95);
}

#[test]
fn hits_do_not_end_a_stun() {
    let p = with(fighter(1, &stats(100, 3, 0, 9, 0)), sure("stun_grenade", Ailment::Stun, 2, 0), 1);
    let mut f = duel(p, fighter(2, &stats(100, 5, 0, 1, 0)), 0);
    play(&mut f, &[throw(P, "stun_grenade", E)]);
    play(&mut f, &[]); // P hits the stunned enemy
    assert!(f.events.contains(&dmg(P, E, 3)));
    assert_eq!(f.events.iter().filter(|e| matches!(e, CombatEvent::TurnLost { .. })).count(), 2);
}

#[test]
fn sleep_lasts_until_a_hit_wakes_the_sleeper() {
    // P puts E to sleep for 3 turns, then defends for a round (E sleeps on),
    // then hits it: E wakes and acts in the same round.
    let p = with(fighter(1, &stats(100, 3, 0, 9, 0)), sure("sleep_powder", Ailment::Sleep, 3, 0), 1);
    let mut f = duel(p, fighter(2, &stats(100, 5, 0, 1, 0)), 0);
    play(&mut f, &[throw(P, "sleep_powder", E)]);
    play(&mut f, &[Order::new(P, Action::Defend)]);
    assert_eq!(f.enemies[0].ailments[&Ailment::Sleep].turns, 1);
    let mark = f.events.len();
    play(&mut f, &[]);
    assert_eq!(
        since(&f, mark),
        vec![dmg(P, E, 3), CombatEvent::AilmentEnded { entity: E, ailment: Ailment::Sleep }, dmg(E, P, 5)]
    );
}

#[test]
fn sleep_runs_out_without_hits() {
    let p = with(fighter(1, &stats(100, 3, 0, 9, 0)), sure("sleep_powder", Ailment::Sleep, 2, 0), 1);
    let mut f = duel(p, fighter(2, &stats(100, 5, 0, 1, 0)), 0);
    play(&mut f, &[throw(P, "sleep_powder", E)]);
    play(&mut f, &[Order::new(P, Action::Defend)]);
    let tail: Vec<CombatEvent> = f.events[f.events.len() - 2..].to_vec();
    assert_eq!(
        tail,
        vec![CombatEvent::TurnLost { entity: E }, CombatEvent::AilmentEnded { entity: E, ailment: Ailment::Sleep }]
    );
    play(&mut f, &[Order::new(P, Action::Defend)]);
    assert!(matches!(f.events.last(), Some(CombatEvent::Damage { attacker: E, .. })), "awake and acting");
}

#[test]
fn poison_does_not_wake_a_sleeper() {
    // Poisoned and asleep: each turn the poison ticks and the turn is lost.
    let p = with(
        with(fighter(1, &stats(100, 0, 0, 9, 0)), sure("sleep_powder", Ailment::Sleep, 3, 0), 1),
        sure("poison_bomb", Ailment::Poison, 3, 2),
        1,
    );
    let q = fighter(3, &stats(100, 0, 0, 8, 0));
    let mut f = Fight::new(vec![p, q], vec![fighter(2, &stats(100, 5, 0, 1, 0))], rng(0));
    play(&mut f, &[throw(P, "sleep_powder", E), Order::new(Q, Action::Defend)]);
    play(&mut f, &[throw(P, "poison_bomb", E), Order::new(Q, Action::Defend)]);
    let last: Vec<CombatEvent> = f.events[f.events.len() - 2..].to_vec();
    assert_eq!(last, vec![CombatEvent::PoisonDamage { source: P, target: E, amount: 2 }, CombatEvent::TurnLost {
        entity: E
    }]);
    assert!(f.enemies[0].has(Ailment::Sleep), "still asleep");
}

#[test]
fn stunned_and_asleep_both_wear_down_on_one_lost_turn() {
    // P stuns (1 turn) and Q puts to sleep (1 turn) before the enemy's turn:
    // one lost turn, and both ailments end.
    let p = with(fighter(1, &stats(100, 0, 0, 9, 0)), sure("stun_grenade", Ailment::Stun, 1, 0), 1);
    let q = with(fighter(3, &stats(100, 0, 0, 8, 0)), sure("sleep_powder", Ailment::Sleep, 1, 0), 1);
    let mut f = Fight::new(vec![p, q], vec![fighter(2, &stats(100, 5, 0, 1, 0))], rng(0));
    play(&mut f, &[throw(P, "stun_grenade", E), throw(Q, "sleep_powder", E)]);
    assert_eq!(
        f.events[4..],
        [
            CombatEvent::TurnLost { entity: E },
            CombatEvent::AilmentEnded { entity: E, ailment: Ailment::Stun },
            CombatEvent::AilmentEnded { entity: E, ailment: Ailment::Sleep },
        ]
    );
    assert!(f.enemies[0].ailments.is_empty());
}
#[test]
fn orders_for_a_stunned_fighter_are_accepted_and_lost() {
    // Stun for 2 turns: round 1's turn is lost; in round 2 the enemy is still
    // stunned, its order is accepted, and lost with the turn.
    let p = with(fighter(1, &stats(100, 0, 0, 9, 0)), sure("stun_grenade", Ailment::Stun, 2, 0), 1);
    let mut f = duel(p, fighter(2, &stats(100, 5, 0, 1, 0)), 0);
    play(&mut f, &[throw(P, "stun_grenade", E)]);
    let order = Order::new(E, Action::Defend);
    assert_eq!(f.check(&order), Ok(()), "accepted: it might be cured first");
    let mark = f.events.len();
    play(&mut f, &[order]);
    assert_eq!(
        since(&f, mark),
        vec![
            dmg(P, E, 1),
            CombatEvent::TurnLost { entity: E },
            CombatEvent::AilmentEnded { entity: E, ailment: Ailment::Stun },
        ]
    );
    assert!(!f.enemies[0].guarding, "the Defend order was lost");
}
#[test]
fn a_sleeper_woken_before_its_turn_carries_out_its_order() {
    let p = with(fighter(1, &stats(100, 3, 0, 9, 0)), sure("sleep_powder", Ailment::Sleep, 3, 0), 1);
    let mut f = duel(p, fighter(2, &stats(100, 5, 0, 1, 0)), 0);
    play(&mut f, &[throw(P, "sleep_powder", E)]);
    let mark = f.events.len();
    play(&mut f, &[Order::new(E, Action::Defend)]); // P's attack wakes E first
    assert_eq!(
        since(&f, mark),
        vec![
            dmg(P, E, 3),
            CombatEvent::AilmentEnded { entity: E, ailment: Ailment::Sleep },
            CombatEvent::Defended { entity: E },
        ]
    );
}

// --- Cures ------------------------------------------------------------------

#[test]
fn supportive_items_cure_what_they_cure_and_nothing_else() {
    // The enemy (faster) poisons Q for 5 turns at 1. Q then uses smelling
    // salts (stun and sleep only: the poison stays) and an antidote (ends it).
    let q = with(with(fighter(3, &stats(100, 0, 0, 5, 0)), kit::antidote(), 1), kit::smelling_salts(), 1);
    let e = with(fighter(2, &stats(100, 1, 0, 10, 0)), sure("poison_bomb", Ailment::Poison, 5, 1), 1);
    let mut f = Fight::new(vec![q], vec![e], rng(0));
    play(&mut f, &[throw(E, "poison_bomb", Q)]); // Q: poison tick (99), attacks
    let mark = f.events.len();
    play(&mut f, &[use_on(Q, "smelling_salts", None)]);
    // E hits (98), poison (97), salts heal 3 (capped at 100), no cure.
    assert_eq!(
        since(&f, mark),
        vec![
            dmg(E, Q, 1),
            CombatEvent::PoisonDamage { source: E, target: Q, amount: 1 },
            CombatEvent::ItemUsed { user: Q, target: Q, item: item_id("smelling_salts"), healed: 3 },
        ]
    );
    assert!(f.players[0].has(Ailment::Poison), "salts do not cure poison");
    let mark = f.events.len();
    play(&mut f, &[use_on(Q, "antidote", Some(Q))]);
    assert_eq!(
        since(&f, mark),
        vec![
            dmg(E, Q, 1),
            CombatEvent::PoisonDamage { source: E, target: Q, amount: 1 },
            CombatEvent::ItemUsed { user: Q, target: Q, item: item_id("antidote"), healed: 0 },
            CombatEvent::AilmentEnded { entity: Q, ailment: Ailment::Poison },
        ]
    );
    assert!(!f.players[0].has(Ailment::Poison));
    let mark = f.events.len();
    play(&mut f, &[Order::new(Q, Action::Defend)]);
    assert!(!since(&f, mark).iter().any(|e| matches!(e, CombatEvent::PoisonDamage { .. })), "cured");
}
#[test]
fn an_item_cures_an_ally() {
    // Q is asleep; P's smelling salts wake it, and it acts in the same round.
    let p = with(fighter(1, &stats(100, 0, 0, 9, 0)), kit::smelling_salts(), 1);
    let q = fighter(3, &stats(100, 4, 0, 5, 0));
    let e = with(fighter(2, &stats(100, 0, 0, 7, 0)), sure("sleep_powder", Ailment::Sleep, 3, 0), 1);
    let mut f = Fight::new(vec![p, q], vec![e], rng(0));
    play(&mut f, &[throw(E, "sleep_powder", Q), Order::new(P, Action::Defend), Order::new(Q, Action::Defend)]);
    assert!(f.players[1].has(Ailment::Sleep));
    let mark = f.events.len();
    let orders = [use_on(P, "smelling_salts", Some(Q)), Order::new(E, Action::Attack { target: Some(P) })];
    play(&mut f, &orders);
    assert_eq!(
        since(&f, mark),
        vec![
            CombatEvent::ItemUsed { user: P, target: Q, item: item_id("smelling_salts"), healed: 0 },
            CombatEvent::AilmentEnded { entity: Q, ailment: Ailment::Sleep },
            dmg(E, P, 1),
            dmg(Q, E, 4),
        ]
    );
}
#[test]
fn offensive_items_target_opponents_and_supportive_items_allies() {
    let p = with(with(fighter(1, &stats(100, 0, 0, 9, 0)), kit::poison_bomb(), 2), kit::antidote(), 1);
    let q = fighter(3, &stats(100, 0, 0, 8, 0));
    let mut f = Fight::new(vec![p, q], vec![fighter(2, &stats(100, 0, 0, 1, 0))], rng(0));
    let bad = |f: &Fight, o: Order| f.check(&o);
    assert_eq!(bad(&f, throw(P, "poison_bomb", Q)), Err(Rejection::WrongSide));
    assert_eq!(bad(&f, throw(P, "poison_bomb", P)), Err(Rejection::WrongSide));
    assert_eq!(bad(&f, use_on(P, "antidote", Some(E))), Err(Rejection::WrongSide));
    assert_eq!(bad(&f, throw(P, "poison_bomb", E)), Ok(()));
    assert_eq!(bad(&f, use_on(P, "antidote", Some(Q))), Ok(()));
    // `None` for an offensive item: the only opponent (no draw needed).
    play(&mut f, &[use_on(P, "poison_bomb", None)]);
    assert!(matches!(f.events[0], CombatEvent::ItemUsed { target: E, .. }));
}

#[test]
fn an_offensive_item_at_a_fallen_target_picks_another() {
    // P kills enemy 21 first; Q's bomb aimed at it goes to enemy 22 instead.
    let p = fighter(1, &stats(100, 50, 0, 9, 0));
    let q = with(fighter(3, &stats(100, 0, 0, 8, 0)), sure("poison_bomb", Ailment::Poison, 2, 3), 1);
    let enemies = vec![fighter(21, &stats(1, 0, 0, 1, 0)), fighter(22, &stats(100, 0, 0, 1, 0))];
    let mut f = Fight::new(vec![p, q], enemies, rng(0));
    let orders = [Order::new(P, Action::Attack { target: Some(EntityId(21)) }), throw(Q, "poison_bomb", EntityId(21))];
    play(&mut f, &orders);
    assert_eq!(
        f.events[2],
        CombatEvent::ItemUsed { user: Q, target: EntityId(22), item: item_id("poison_bomb"), healed: 0 }
    );
}

#[test]
#[should_panic(expected = "cannot both hinder and help")]
fn an_item_cannot_both_help_and_hinder() {
    let (id, effect) = kit::poison_bomb();
    let effect = ItemEffect { heal_hp: 10, ..effect };
    let _ = fighter(1, &stats(10, 1, 0, 1, 0)).with_item_effect(id, effect, 1);
}

#[test]
#[should_panic(expected = "chance must be in 0..=1")]
fn an_infliction_chance_above_one_is_refused() {
    let _ = with(fighter(1, &stats(10, 1, 0, 1, 0)), {
        let (id, mut e) = kit::poison_bomb();
        e.inflicts.as_mut().unwrap().chance = fx(10_001);
        (id, e)
    }, 1);
}

#[test]
#[should_panic(expected = "at least 1 turn")]
fn an_ailment_of_zero_turns_is_refused() {
    let _ = with(fighter(1, &stats(10, 1, 0, 1, 0)), sure("stun_grenade", Ailment::Stun, 0, 0), 1);
}

#[test]
#[should_panic(expected = "poison needs power >= 1")]
fn poison_without_power_is_refused() {
    let _ = with(fighter(1, &stats(10, 1, 0, 1, 0)), sure("poison_bomb", Ailment::Poison, 3, 0), 1);
}

#[test]
#[should_panic(expected = "already carried with another effect")]
fn one_item_id_has_one_effect() {
    let (id, _) = kit::antidote();
    let _ = fighter(1, &stats(10, 1, 0, 1, 0))
        .with_item_effect(id.clone(), kit::antidote().1, 1)
        .with_item_effect(id, kit::smelling_salts().1, 1);
}

#[test]
#[should_panic(expected = "resistance must be in 0..=1")]
fn a_resistance_above_one_is_refused() {
    let _ = fighter(1, &stats(10, 1, 0, 1, 0)).with_resistance(Ailment::Poison, fx(10_001));
}

#[test]
fn resistances_are_kept_and_default_to_zero() {
    let f = fighter(1, &stats(10, 1, 0, 1, 0)).with_resistance(Ailment::Sleep, fx(2_500));
    assert_eq!(f.resistance(Ailment::Sleep), fx(2_500));
    assert_eq!(f.resistance(Ailment::Poison), Fixed::ZERO);
}

// --- Lifetime ---------------------------------------------------------------

#[test]
fn ailments_end_with_the_fight_by_default() {
    // The enemy poisons P for 9 turns, then P wins in the same round: P's
    // poison is gone afterwards, removed without an event.
    let e = with(fighter(2, &stats(5, 0, 0, 9, 0)), sure("poison_bomb", Ailment::Poison, 9, 1), 1);
    let mut f = duel(fighter(1, &stats(100, 10, 0, 1, 0)), e, 0);
    assert_eq!(f.ailments_after_fight, AilmentsAfterFight::Clear, "the default");
    play(&mut f, &[throw(E, "poison_bomb", P)]);
    assert_eq!(f.outcome, Outcome::Won { side: Side::Players });
    assert!(f.events.contains(&CombatEvent::PoisonDamage { source: E, target: P, amount: 1 }), "it was poisoned");
    assert!(f.players.iter().chain(&f.enemies).all(|x| x.ailments.is_empty()));
    assert!(!f.events.iter().any(|e| matches!(e, CombatEvent::AilmentEnded { .. })), "cleared silently");
}

#[test]
fn keep_leaves_ailments_in_the_final_state() {
    // The same fight with `Keep`: P is still poisoned (8 turns left) afterwards.
    let e = with(fighter(2, &stats(5, 0, 0, 9, 0)), sure("poison_bomb", Ailment::Poison, 9, 1), 1);
    let mut f = duel(fighter(1, &stats(100, 10, 0, 1, 0)), e, 0).with_ailments_after_fight(AilmentsAfterFight::Keep);
    play(&mut f, &[throw(E, "poison_bomb", P)]);
    assert!(f.is_over());
    let poison = &f.players[0].ailments[&Ailment::Poison];
    assert_eq!((poison.turns, poison.power, poison.source), (8, 1, E));
    // The events are the same as with `Clear`: keeping adds nothing.
    let mut g = duel(
        fighter(1, &stats(100, 10, 0, 1, 0)),
        with(fighter(2, &stats(5, 0, 0, 9, 0)), sure("poison_bomb", Ailment::Poison, 9, 1), 1),
        0,
    );
    play(&mut g, &[throw(E, "poison_bomb", P)]);
    assert_eq!(f.events, g.events);
}

#[test]
fn carried_ailments_act_in_the_next_fight() {
    // P leaves a `Keep` fight poisoned by enemy 2, then meets enemy 5: the
    // poison ticks at the start of P's turns, credited to nobody here (its
    // source is not in this fight), and a poison defeat is "by" that source.
    let e = with(fighter(2, &stats(5, 0, 0, 9, 0)), sure("poison_bomb", Ailment::Poison, 9, 4), 1);
    let first = duel(fighter(1, &stats(100, 10, 0, 1, 0)), e, 0);
    let mut first = first.with_ailments_after_fight(AilmentsAfterFight::Keep);
    play(&mut first, &[throw(E, "poison_bomb", P)]);
    let mut carried = first.players[0].clone();
    assert!(carried.has(Ailment::Poison));
    carried.hp = 5;
    let mut next = duel(carried, fighter(5, &stats(100, 0, 0, 9, 0)), 1);
    assert!(next.players[0].has(Ailment::Poison), "Fight::new keeps what fighters bring");
    // Enemy 5 (faster) hits for 1 (5 -> 4), then P's poison ticks 4: defeated.
    play(&mut next, &[Order::new(P, Action::Defend)]);
    assert_eq!(
        next.events,
        vec![
            dmg(EntityId(5), P, 1),
            CombatEvent::PoisonDamage { source: E, target: P, amount: 4 },
            CombatEvent::Defeated { entity: P, by: E },
        ]
    );
    assert_eq!(next.enemies[0].damage_dealt, 1, "enemy 5 is credited with its own hit only");
    assert_eq!(next.outcome, Outcome::Won { side: Side::Enemies });
}

#[test]
#[should_panic(expected = "choose before it ends")]
fn the_ailments_choice_is_made_before_the_end() {
    let mut f = duel(fighter(1, &stats(100, 50, 0, 9, 0)), fighter(2, &stats(1, 0, 0, 1, 0)), 0);
    f.run();
    let _ = f.with_ailments_after_fight(AilmentsAfterFight::Keep);
}

#[test]
fn ailment_state_survives_a_snapshot() {
    use game_core::canon::{from_bytes, to_bytes};
    let p = with(fighter(1, &stats(100, 0, 0, 9, 0)), sure("poison_bomb", Ailment::Poison, 3, 4), 1);
    let e = fighter(2, &stats(100, 1, 0, 1, 0)).with_resistance(Ailment::Stun, fx(3_000));
    let mut f = duel(p, e, 0);
    play(&mut f, &[throw(P, "poison_bomb", E)]);
    let back: Fight = from_bytes(&to_bytes(&f)).unwrap();
    assert_eq!(back, f);
    assert_eq!(back.enemies[0].ailments[&Ailment::Poison].power, 4);
    assert_eq!(back.enemies[0].resistance(Ailment::Stun), fx(3_000));
}

#[test]
fn statistics_of_a_partial_resistance() {
    // 60% before resistance 0.25 -> 45%.
    let mut landed = 0;
    for seed in 0..600 {
        let it = item("venom_vial", ItemKind::Consumable, 0);
        let inf = Infliction { ailment: Ailment::Poison, chance: fx(6_000), turns: 1, power: 1 };
        let p = fighter(1, &stats(100, 0, 0, 9, 0))
            .with_item_effect(it.id.clone(), ItemEffect::from_item(&it).inflicting(inf), 1);
        let e = fighter(2, &stats(100, 0, 0, 1, 0)).with_resistance(Ailment::Poison, fx(2_500));
        let mut f = duel(p, e, seed);
        play(&mut f, &[throw(P, "venom_vial", E)]);
        landed += u32::from(matches!(f.events[1], CombatEvent::AilmentApplied { .. }));
    }
    assert!((230..=310).contains(&landed), "landed {landed}/600 at 45%");
}

#[test]
fn a_bad_round_with_ailments_changes_nothing() {
    let p = with(fighter(1, &stats(100, 0, 0, 9, 0)), sure("poison_bomb", Ailment::Poison, 3, 4), 1);
    let mut f = duel(p, fighter(2, &stats(100, 1, 0, 1, 0)), 0);
    play(&mut f, &[throw(P, "poison_bomb", E)]);
    let before = f.clone();
    let r = f.play_round(&[Order::new(P, Action::Defend), throw(P, "poison_bomb", E)]);
    assert_eq!(r, Err(RoundError::BadOrder { index: 1, reason: Rejection::DuplicateOrder }));
    assert_eq!(f, before);
}

// --- Silence --------------------------------------------------------------------

/// P (slow, knows PowerStrike and Mend) against E (fast) who carries sure
/// silence darts of 2 turns.
fn silence_setup() -> Fight {
    let p = fighter(1, &stats(100, 5, 0, 1, 0)).with_skill(game_combat::Skill::PowerStrike).with_skill(
        game_combat::Skill::Mend,
    );
    let e = with(fighter(2, &stats(100, 1, 0, 9, 0)), sure("silence_dart", Ailment::Silence, 2, 0), 3);
    duel(p, e, 0)
}

fn strike(actor: EntityId) -> Order {
    Order::new(actor, Action::UseSkill { skill: game_combat::Skill::PowerStrike, target: None })
}

#[test]
fn a_silence_landing_before_the_turn_blocks_the_ordered_skill() {
    let mut f = silence_setup();
    play(&mut f, &[strike(P), throw(E, "silence_dart", P)]);
    assert_eq!(
        f.events,
        vec![
            CombatEvent::ItemUsed { user: E, target: P, item: item_id("silence_dart"), healed: 0 },
            CombatEvent::AilmentApplied { source: E, target: P, ailment: Ailment::Silence, turns: 2 },
            CombatEvent::SkillBlocked { entity: P, skill: game_combat::Skill::PowerStrike },
        ]
    );
    assert_eq!(f.players[0].skills[&game_combat::Skill::PowerStrike], 0, "no cooldown for a blocked skill");
    assert_eq!(f.players[0].ailments[&Ailment::Silence].turns, 1, "the blocked turn counted");
}

#[test]
fn a_silenced_fighter_cannot_order_skills_but_can_do_the_rest() {
    let mut f = silence_setup();
    play(&mut f, &[throw(E, "silence_dart", P)]);
    assert_eq!(f.check(&strike(P)), Err(Rejection::Silenced));
    let sweep = Order::new(P, Action::UseSkill { skill: game_combat::Skill::Sweep, target: None });
    assert_eq!(f.check(&sweep), Err(Rejection::UnknownSkill), "an unknown skill is reported first");
    f.players[0].skills.insert(game_combat::Skill::PowerStrike, 50);
    assert_eq!(f.check(&strike(P)), Err(Rejection::Silenced), "silence is reported before the cooldown");
    assert_eq!(f.check(&Order::new(P, Action::Defend)), Ok(()));
    assert_eq!(f.check(&Order::new(P, Action::Attack { target: None })), Ok(()));
}

#[test]
fn silence_covers_the_next_turns_and_ends_after_the_last() {
    // Applied before P's round-1 turn: covers rounds 1 and 2.
    let mut f = silence_setup();
    play(&mut f, &[throw(E, "silence_dart", P)]);
    let mark = f.events.len();
    play(&mut f, &[Order::new(P, Action::Defend), Order::new(E, Action::Defend)]);
    assert_eq!(
        since(&f, mark),
        vec![
            CombatEvent::Defended { entity: E },
            CombatEvent::Defended { entity: P },
            CombatEvent::AilmentEnded { entity: P, ailment: Ailment::Silence },
        ]
    );
    assert_eq!(f.check(&strike(P)), Ok(()), "free again in round 3");

    // Applied after P's turn (P is faster here): covers rounds 2 and 3.
    let p = fighter(1, &stats(100, 5, 0, 9, 0)).with_skill(game_combat::Skill::PowerStrike);
    let e = with(fighter(2, &stats(100, 1, 0, 1, 0)), sure("silence_dart", Ailment::Silence, 2, 0), 1);
    let mut g = duel(p, e, 0);
    play(&mut g, &[Order::new(P, Action::Defend), throw(E, "silence_dart", P)]);
    assert_eq!(g.players[0].ailments[&Ailment::Silence].turns, 2);
    play(&mut g, &[Order::new(P, Action::Defend), Order::new(E, Action::Defend)]);
    assert_eq!(g.players[0].ailments[&Ailment::Silence].turns, 1);
    assert_eq!(g.check(&strike(P)), Err(Rejection::Silenced));
}

#[test]
fn a_lost_turn_also_wears_silence_down() {
    // E silences P (2 turns), E2 stuns it (1 turn): P's turn is lost, the stun
    // ends, and the silence loses a turn as well.
    let p = fighter(1, &stats(100, 5, 0, 1, 0)).with_skill(game_combat::Skill::PowerStrike);
    let e = with(fighter(2, &stats(100, 1, 0, 9, 0)), sure("silence_dart", Ailment::Silence, 2, 0), 1);
    let e2 = with(fighter(6, &stats(100, 1, 0, 8, 0)), sure("stun_grenade", Ailment::Stun, 1, 0), 1);
    let mut f = Fight::new(vec![p], vec![e, e2], rng(0));
    play(&mut f, &[throw(E, "silence_dart", P), throw(EntityId(6), "stun_grenade", P)]);
    assert_eq!(
        f.events[4..],
        [CombatEvent::TurnLost { entity: P }, CombatEvent::AilmentEnded { entity: P, ailment: Ailment::Stun }]
    );
    assert_eq!(f.players[0].ailments[&Ailment::Silence].turns, 1);
}

#[test]
fn an_echo_herb_ends_a_silence_before_the_turn() {
    // Q (faster than P) uses an echo herb on P after E silenced it: P's
    // ordered skill goes through.
    let p = fighter(1, &stats(100, 5, 0, 1, 0)).with_skill(game_combat::Skill::PowerStrike);
    let q = with(fighter(3, &stats(100, 0, 0, 5, 0)), kit::echo_herb(), 1);
    let e = with(fighter(2, &stats(100, 0, 0, 9, 0)), sure("silence_dart", Ailment::Silence, 2, 0), 1);
    let mut f = Fight::new(vec![p, q], vec![e], rng(0));
    play(&mut f, &[throw(E, "silence_dart", P), use_on(Q, "echo_herb", Some(P)), strike(P)]);
    assert_eq!(
        f.events[2..5],
        [
            CombatEvent::ItemUsed { user: Q, target: P, item: item_id("echo_herb"), healed: 0 },
            CombatEvent::AilmentEnded { entity: P, ailment: Ailment::Silence },
            CombatEvent::SkillUsed { user: P, skill: game_combat::Skill::PowerStrike },
        ]
    );
}
