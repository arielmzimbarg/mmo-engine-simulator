//! The actions, one at a time, on hand-built fights. Stats are chosen so that
//! no random draw matters unless the test is about one: no crits, distinct
//! speeds, a single opponent.
//!
//! Expected numbers are written in terms of the placeholder constants
//! (`GUARD_DIVISOR`, `POWER_STRIKE_*`, `SWEEP_*`), so tuning them does not
//! break these tests; only the pinned goldens in `determinism.rs` change.

use crate::common::{duel, fighter, item, item_id, potion, rng, stats};
use game_combat::{
    Action, CombatEvent, Fight, GUARD_DIVISOR, Order, Outcome, POWER_STRIKE_COOLDOWN, POWER_STRIKE_MULTIPLIER,
    Rejection, RoundError, SWEEP_COOLDOWN, SWEEP_DIVISOR, Side, Skill, guarded_damage, skill_damage,
};
use game_contracts::{EntityId, GameEvent, ItemKind};
use game_core::text::{from_text, to_text};

const P: EntityId = EntityId(1);
const E: EntityId = EntityId(2);

fn order(actor: EntityId, action: Action) -> Order {
    Order::new(actor, action)
}

fn dmg(attacker: EntityId, target: EntityId, amount: u32) -> CombatEvent {
    CombatEvent::Damage { attacker, target, amount, crit: false }
}

/// Plays a round that must be accepted.
fn play(f: &mut Fight, orders: &[Order]) {
    f.play_round(orders).unwrap();
}

/// The round is rejected with `reason` for `orders[index]`, and nothing changes.
fn rejected(f: &mut Fight, orders: &[Order], index: usize, reason: Rejection) {
    let before = f.clone();
    assert_eq!(f.play_round(orders), Err(RoundError::BadOrder { index, reason }));
    assert_eq!(*f, before, "a rejected round changes nothing, not even the stream");
}

// --- Defend ----------------------------------------------------------------

#[test]
fn guard_divides_damage_at_least_one() {
    let g = GUARD_DIVISOR;
    assert_eq!(guarded_damage(7 * g), 7);
    assert_eq!(guarded_damage(7 * g + g - 1), 7, "rounded down");
    assert_eq!(guarded_damage(g), 1);
    assert_eq!(guarded_damage(g - 1), 1, "never below 1");
    assert_eq!(guarded_damage(1), 1);
    assert_eq!(guarded_damage(u32::MAX), u32::MAX / g);
}

#[test]
fn defend_lasts_until_the_defenders_next_turn() {
    // P is faster: its guard covers the enemy's hit in the same round only.
    let mut f = duel(fighter(1, &stats(100, 3, 0, 5, 0)), fighter(2, &stats(100, 11, 0, 1, 0)), 0);
    play(&mut f, &[order(P, Action::Defend)]);
    assert!(f.players[0].guarding);
    play(&mut f, &[]);
    assert!(!f.players[0].guarding, "the guard ends when P's next turn starts");
    assert_eq!(
        f.events,
        vec![CombatEvent::Defended { entity: P }, dmg(E, P, guarded_damage(11)), dmg(P, E, 3), dmg(E, P, 11)]
    );

    // P is slower: it defends after the enemy's hit, and the guard covers the
    // enemy's hit in the next round.
    let mut f = duel(fighter(1, &stats(100, 3, 0, 1, 0)), fighter(2, &stats(100, 11, 0, 5, 0)), 0);
    play(&mut f, &[order(P, Action::Defend)]);
    play(&mut f, &[]);
    play(&mut f, &[]);
    assert_eq!(
        f.events,
        vec![
            dmg(E, P, 11),
            CombatEvent::Defended { entity: P },
            dmg(E, P, guarded_damage(11)),
            dmg(P, E, 3),
            dmg(E, P, 11),
            dmg(P, E, 3),
        ]
    );
    assert_eq!(f.players[0].hp, 100 - 11 - guarded_damage(11) - 11);
}

#[test]
fn guard_applies_after_the_crit() {
    // 10 - 3 = 7, crit 14, then guarded: 14 / GUARD_DIVISOR (with 2: 7;
    // guarding before the crit would give 2 * (7 / 2) = 6).
    let mut f = duel(fighter(1, &stats(100, 0, 3, 5, 0)), fighter(2, &stats(100, 10, 0, 1, 10_000)), 0);
    play(&mut f, &[order(P, Action::Defend)]);
    let amount = (14 / GUARD_DIVISOR).max(1);
    assert_eq!(f.events[1], CombatEvent::Damage { attacker: E, target: P, amount, crit: true });
}

// --- UseItem ---------------------------------------------------------------

#[test]
fn an_item_heals_up_to_max_hp_and_is_used_up() {
    let mut p = fighter(1, &stats(100, 1, 0, 5, 0)).with_item(&potion(), 2);
    p.hp = 50;
    let mut f = duel(p, fighter(2, &stats(100, 1, 0, 1, 0)), 0);
    let potion_id = item_id("health_potion");
    let use_potion = || order(P, Action::UseItem { item: item_id("health_potion"), target: None });

    play(&mut f, &[use_potion()]); // 50 + 30, then hit for 1
    assert_eq!((f.players[0].hp, f.players[0].item_qty(&potion_id)), (79, 1));
    play(&mut f, &[use_potion()]); // 79 + 21 (capped), then hit for 1
    assert_eq!(f.players[0].hp, 99);
    assert!(f.players[0].items.is_empty(), "a used-up item leaves the pouch");
    assert_eq!(
        f.events,
        vec![
            CombatEvent::ItemUsed { user: P, target: P, item: potion_id.clone(), healed: 30 },
            dmg(E, P, 1),
            CombatEvent::ItemUsed { user: P, target: P, item: potion_id, healed: 21 },
            dmg(E, P, 1),
        ]
    );
    rejected(&mut f, &[use_potion()], 0, Rejection::NoSuchItem);
}

#[test]
fn an_item_can_heal_an_ally_but_not_an_enemy() {
    let medic = fighter(1, &stats(100, 1, 0, 5, 0)).with_item(&potion(), 3);
    let mut hurt = fighter(3, &stats(100, 1, 0, 4, 0));
    hurt.hp = 10;
    let mut f = Fight::new(vec![medic, hurt], vec![fighter(2, &stats(100, 1, 0, 1, 0))], rng(0));
    let heal = |target| order(P, Action::UseItem { item: item_id("health_potion"), target: Some(target) });
    rejected(&mut f, &[heal(E)], 0, Rejection::WrongSide);
    rejected(&mut f, &[heal(EntityId(99))], 0, Rejection::UnknownTarget);
    play(&mut f, &[heal(EntityId(3))]);
    assert_eq!(f.players[1].hp, 40 - hit_taken(&f, EntityId(3)));
    assert_eq!(f.players[0].item_qty(&item_id("health_potion")), 2);
}

/// Damage taken by `id` so far.
fn hit_taken(f: &Fight, id: EntityId) -> u32 {
    f.events
        .iter()
        .map(|e| match *e {
            CombatEvent::Damage { target, amount, .. } if target == id => amount,
            _ => 0,
        })
        .sum()
}

#[test]
fn an_item_for_an_ally_who_fell_this_round_heals_the_user() {
    // The enemy acts first and finishes ally 3; the medic's potion then goes to
    // the medic itself.
    let mut medic = fighter(1, &stats(100, 1, 0, 5, 0)).with_item(&potion(), 1);
    medic.hp = 40;
    let mut ally = fighter(3, &stats(100, 1, 0, 4, 0));
    ally.hp = 1;
    let mut f = Fight::new(vec![medic, ally], vec![fighter(2, &stats(100, 9, 0, 9, 0))], rng(0));
    let orders = [
        order(E, Action::Attack { target: Some(EntityId(3)) }),
        order(P, Action::UseItem { item: item_id("health_potion"), target: Some(EntityId(3)) }),
    ];
    play(&mut f, &orders);
    assert_eq!(
        f.events[..3],
        [
            dmg(E, EntityId(3), 9),
            CombatEvent::Defeated { entity: EntityId(3), by: E },
            CombatEvent::ItemUsed { user: P, target: P, item: item_id("health_potion"), healed: 30 },
        ]
    );
    assert_eq!(f.players[0].hp, 70);
}

#[test]
#[should_panic(expected = "not a consumable")]
fn only_consumables_go_in_the_pouch() {
    let _ = fighter(1, &stats(10, 1, 0, 1, 0)).with_item(&item("iron_sword", ItemKind::Weapon, 0), 1);
}

#[test]
fn the_pouch_adds_up() {
    let f = fighter(1, &stats(10, 1, 0, 1, 0)).with_item(&potion(), 2).with_item(&potion(), 3);
    assert_eq!(f.item_qty(&item_id("health_potion")), 5);
    assert_eq!(f.item_qty(&item_id("wolf_pelt")), 0);
}

// --- Flee ------------------------------------------------------------------

#[test]
fn flee_is_one_draw_against_the_fastest_opponent() {
    // P (speed 9) acts first; fastest active enemy has speed 7: escape iff below(16) < 9.
    let mut escapes = 0;
    for seed in 0..400 {
        let enemies = vec![fighter(2, &stats(50, 1, 0, 2, 0)), fighter(3, &stats(50, 1, 0, 7, 0))];
        let mut f = Fight::new(vec![fighter(1, &stats(50, 1, 0, 9, 0))], enemies, rng(seed));
        let mut expect = f.rng.clone();
        let escaped = expect.below(16) < 9;
        play(&mut f, &[order(P, Action::Flee)]);
        assert_eq!(f.events[0], CombatEvent::FleeAttempted { entity: P, escaped });
        assert_eq!(f.players[0].fled, escaped);
        if escaped {
            assert_eq!(f.rng, expect, "exactly one draw");
            assert_eq!(f.outcome, Outcome::Fled { side: Side::Players });
            assert_eq!(f.events.len(), 1, "the fight ends before the enemies act");
            escapes += 1;
        } else {
            assert!(!f.is_over());
        }
    }
    // 9/16 = 56%.
    assert!((190..=260).contains(&escapes), "escaped {escapes}/400");
}

#[test]
fn a_fled_fighter_is_out_of_the_fight() {
    // Player 1 (speed 1000) against an enemy of speed 0, which counts as 1:
    // escapes iff below(1001) < 1000, so nearly always; take the first seed
    // where it does.
    let s_fast = stats(50, 1, 0, 1_000, 0);
    let (mut f, seed) = (0..50)
        .map(|seed| {
            let players = vec![fighter(1, &s_fast), fighter(3, &stats(5, 1, 0, 2, 0))];
            let mut f = Fight::new(players, vec![fighter(2, &stats(500, 1, 0, 0, 0))], rng(seed));
            play(&mut f, &[order(P, Action::Flee)]);
            (f, seed)
        })
        .find(|(f, _)| f.players[0].fled)
        .expect("escapes nearly always");
    assert!(!f.is_over(), "player 3 is still in the fight (seed {seed})");
    assert_eq!(f.players[0].hp, 50);
    rejected(&mut f, &[order(P, Action::Defend)], 0, Rejection::ActorNotActive);
    // From now on the enemy can only hit player 3, with no target draw.
    f.run();
    assert!(f.events.iter().skip(1).all(|e| match e {
        CombatEvent::Damage { target, .. } => *target != P,
        _ => true,
    }));
    assert_eq!(f.players[0].hp, 50);
    // Player 3 was defeated and player 1 fled: the players' side fled.
    assert_eq!(f.outcome, Outcome::Fled { side: Side::Players });
    assert_eq!(f.winner(), None);
}

#[test]
fn a_failed_flee_costs_the_turn() {
    let (f, _) = (0..50)
        .map(|seed| {
            // below(1 + 1000) < 1: rarely escapes.
            let mut f = duel(fighter(1, &stats(50, 1, 0, 1, 0)), fighter(2, &stats(50, 1, 0, 1_000, 0)), seed);
            play(&mut f, &[order(P, Action::Flee)]);
            (f, seed)
        })
        .find(|(f, _)| !f.players[0].fled)
        .unwrap();
    assert_eq!(f.events[1], CombatEvent::FleeAttempted { entity: P, escaped: false });
    assert_eq!(f.events.len(), 2, "enemy hit, failed flee, no attack by P");
    assert!(!f.is_over());
}

#[test]
fn enemies_can_flee_too() {
    let mut outcomes = 0;
    for seed in 0..20 {
        let mut f = duel(fighter(1, &stats(50, 1, 0, 1, 0)), fighter(2, &stats(50, 1, 0, 1_000, 0)), seed);
        play(&mut f, &[order(E, Action::Flee)]);
        if f.enemies[0].fled {
            assert_eq!(f.outcome, Outcome::Fled { side: Side::Enemies });
            outcomes += 1;
        }
    }
    assert!(outcomes > 15);
}

// --- UseSkill --------------------------------------------------------------

#[test]
fn skill_damage_by_skill() {
    let (m, d) = (POWER_STRIKE_MULTIPLIER, SWEEP_DIVISOR);
    // base 7 (with the placeholder values: 14, 28, 3, 6)
    assert_eq!(skill_damage(Skill::PowerStrike, 10, 3, false), 7 * m);
    assert_eq!(skill_damage(Skill::PowerStrike, 10, 3, true), 7 * m * 2, "crit doubles after the multiplier");
    assert_eq!(skill_damage(Skill::Sweep, 10, 3, false), (7 / d).max(1));
    assert_eq!(skill_damage(Skill::Sweep, 10, 3, true), (7 / d).max(1) * 2, "crit doubles after the divisor");
    // base 1: the sweep never goes below 1 before the crit
    assert_eq!(skill_damage(Skill::Sweep, 1, 3, false), 1);
    assert_eq!(skill_damage(Skill::Sweep, 1, 3, true), 2);
    assert_eq!(skill_damage(Skill::PowerStrike, u32::MAX, 0, true), u32::MAX, "saturating");
    assert_eq!((Skill::PowerStrike.cooldown(), Skill::Sweep.cooldown()), (POWER_STRIKE_COOLDOWN, SWEEP_COOLDOWN));
}

#[test]
fn power_strike_multiplies_damage_and_cools_down() {
    // Base damage 7; the enemy has plenty of hp.
    let p = fighter(1, &stats(100, 10, 0, 5, 0)).with_skill(Skill::PowerStrike);
    let mut f = duel(p, fighter(2, &stats(10_000, 1, 3, 1, 0)), 0);
    let strike = || order(P, Action::UseSkill { skill: Skill::PowerStrike, target: None });
    let strong = 7 * POWER_STRIKE_MULTIPLIER;
    play(&mut f, &[strike()]);
    assert_eq!(
        f.events[..2],
        [CombatEvent::SkillUsed { user: P, skill: Skill::PowerStrike }, dmg(P, E, strong)]
    );
    // Used in round 1: ready again in round 1 + cooldown, refused before.
    let ready_round = 1 + POWER_STRIKE_COOLDOWN;
    assert_eq!(f.players[0].skills[&Skill::PowerStrike], ready_round);
    for _ in 2..ready_round {
        rejected(&mut f, &[strike()], 0, Rejection::SkillNotReady { ready_round });
        play(&mut f, &[]);
    }
    play(&mut f, &[strike()]);
    assert_eq!(f.round, ready_round);
    assert_eq!(f.enemies[0].hp, 10_000 - 2 * strong - 7 * (ready_round - 2));
}

#[test]
fn sweep_hits_every_active_enemy_in_roster_order() {
    let p = fighter(1, &stats(100, 10, 0, 9, 0)).with_skill(Skill::Sweep);
    let enemies = vec![
        fighter(21, &stats(1, 1, 0, 1, 0)),  // base 10: falls
        fighter(22, &stats(50, 1, 4, 1, 0)), // base 6
        fighter(23, &stats(50, 1, 20, 1, 0)), // base 1: still 1
    ];
    let d = SWEEP_DIVISOR;
    let mut f = Fight::new(vec![p], enemies, rng(0));
    rejected(
        &mut f,
        &[order(P, Action::UseSkill { skill: Skill::Sweep, target: Some(EntityId(22)) })],
        0,
        Rejection::SkillTakesNoTarget,
    );
    play(&mut f, &[order(P, Action::UseSkill { skill: Skill::Sweep, target: None })]);
    assert_eq!(
        f.events[..5],
        [
            CombatEvent::SkillUsed { user: P, skill: Skill::Sweep },
            dmg(P, EntityId(21), (10 / d).max(1)),
            CombatEvent::Defeated { entity: EntityId(21), by: P },
            dmg(P, EntityId(22), (6 / d).max(1)),
            dmg(P, EntityId(23), 1),
        ]
    );
    assert_eq!(f.players[0].skills[&Skill::Sweep], 1 + SWEEP_COOLDOWN);
}

#[test]
fn sweep_that_clears_the_field_wins_at_once() {
    let p = fighter(1, &stats(100, 10, 0, 9, 0)).with_skill(Skill::Sweep);
    let enemies: Vec<_> = (0..5).map(|n| fighter(20 + n, &stats(1, 50, 0, 1, 0))).collect();
    let mut f = Fight::new(vec![p], enemies, rng(0));
    play(&mut f, &[order(P, Action::UseSkill { skill: Skill::Sweep, target: None })]);
    assert_eq!(f.outcome, Outcome::Won { side: Side::Players });
    assert_eq!(f.events.len(), 1 + 5 * 2);
    assert_eq!(f.players[0].hp, 100);
}

#[test]
fn only_known_skills_can_be_used() {
    let mut f = duel(fighter(1, &stats(100, 10, 0, 5, 0)), fighter(2, &stats(100, 1, 3, 1, 0)), 0);
    rejected(
        &mut f,
        &[order(P, Action::UseSkill { skill: Skill::PowerStrike, target: None })],
        0,
        Rejection::UnknownSkill,
    );
}

// --- Orders in general -----------------------------------------------------

#[test]
fn bad_orders_reject_the_whole_round() {
    let mut f = Fight::new(
        vec![fighter(1, &stats(100, 1, 0, 5, 0)), fighter(3, &stats(100, 1, 0, 4, 0))],
        vec![fighter(2, &stats(100, 1, 0, 1, 0))],
        rng(0),
    );
    let attack = |actor, target| order(actor, Action::Attack { target: Some(target) });
    rejected(&mut f, &[order(EntityId(9), Action::Defend)], 0, Rejection::UnknownActor);
    rejected(&mut f, &[order(P, Action::Defend), order(P, Action::Flee)], 1, Rejection::DuplicateOrder);
    rejected(&mut f, &[attack(P, E), attack(EntityId(3), P)], 1, Rejection::WrongSide);
    rejected(&mut f, &[attack(P, EntityId(9))], 0, Rejection::UnknownTarget);
    // Valid orders for both sides are fine.
    play(&mut f, &[attack(P, E), attack(E, EntityId(3)), order(EntityId(3), Action::Defend)]);
    assert_eq!(
        f.events,
        vec![dmg(P, E, 1), CombatEvent::Defended { entity: EntityId(3) }, dmg(E, EntityId(3), 1)]
    );
}

#[test]
fn orders_for_defeated_fighters_or_on_defeated_targets_are_rejected() {
    let mut weak = fighter(3, &stats(100, 1, 0, 4, 0));
    weak.hp = 1;
    let players = vec![fighter(1, &stats(100, 1, 0, 5, 0)), weak];
    let mut f = Fight::new(players, vec![fighter(2, &stats(100, 5, 0, 1, 0))], rng(0));
    play(&mut f, &[order(E, Action::Attack { target: Some(EntityId(3)) })]);
    assert!(f.players[1].is_defeated());
    rejected(&mut f, &[order(EntityId(3), Action::Defend)], 0, Rejection::ActorNotActive);
    rejected(&mut f, &[order(E, Action::Attack { target: Some(EntityId(3)) })], 0, Rejection::TargetNotActive);
}

#[test]
fn an_attack_on_a_target_that_fell_this_round_goes_to_another() {
    // Players 1 and 3 both aim at enemy 21; 1 finishes it, so 3 hits enemy 22
    // (the only other one: no draw).
    let players = vec![fighter(1, &stats(100, 10, 0, 9, 0)), fighter(3, &stats(100, 4, 0, 8, 0))];
    let enemies = vec![fighter(21, &stats(5, 1, 0, 1, 0)), fighter(22, &stats(50, 1, 0, 1, 0))];
    let mut f = Fight::new(players, enemies, rng(0));
    let at = |actor| order(actor, Action::Attack { target: Some(EntityId(21)) });
    play(&mut f, &[at(P), at(EntityId(3))]);
    assert_eq!(
        f.events[..3],
        [
            dmg(P, EntityId(21), 10),
            CombatEvent::Defeated { entity: EntityId(21), by: P },
            dmg(EntityId(3), EntityId(22), 4),
        ]
    );
}

#[test]
fn only_damage_and_defeat_are_contract_events() {
    let p = fighter(1, &stats(100, 50, 0, 5, 0)).with_item(&potion(), 1);
    let mut f = duel(p, fighter(2, &stats(60, 1, 0, 1, 0)), 0);
    play(&mut f, &[order(P, Action::Defend)]);
    play(&mut f, &[order(P, Action::UseItem { item: item_id("health_potion"), target: None })]);
    f.run();
    assert_eq!(
        f.events,
        vec![
            CombatEvent::Defended { entity: P },
            dmg(E, P, 1),
            CombatEvent::ItemUsed { user: P, target: P, item: item_id("health_potion"), healed: 1 },
            dmg(E, P, 1),
            dmg(P, E, 50),
            dmg(E, P, 1),
            dmg(P, E, 50),
            CombatEvent::Defeated { entity: E, by: P },
        ]
    );
    let damage = GameEvent::Damage { attacker: E, target: P, amount: 1, crit: false };
    let strike = GameEvent::Damage { attacker: P, target: E, amount: 50, crit: false };
    assert_eq!(
        f.game_events(),
        vec![
            damage.clone(),
            damage.clone(),
            strike.clone(),
            damage,
            strike,
            GameEvent::Defeated { entity: E, by: P },
        ]
    );
}

#[test]
fn orders_have_a_canonical_text_form_for_replays() {
    let orders = [
        order(P, Action::Attack { target: None }),
        order(P, Action::Attack { target: Some(E) }),
        order(P, Action::Defend),
        order(P, Action::UseItem { item: item_id("health_potion"), target: Some(EntityId(3)) }),
        order(P, Action::Flee),
        order(P, Action::UseSkill { skill: Skill::Sweep, target: None }),
    ];
    for o in &orders {
        let text = to_text(o);
        assert_eq!(from_text::<Order>(&text).unwrap(), *o, "{text}");
    }
    assert_eq!(
        to_text(&orders[3]),
        "{actor=1 action=UseItem{item=health_potion target=some(3)}}"
    );
}
