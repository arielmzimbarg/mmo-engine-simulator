//! Tactics (the AI), one rule at a time. The enemy `E` (id 2) decides; players
//! 1, 3 and 4 are its possible targets; enemies 6 and 7 are its allies. Each
//! test asks `Fight::decide` what E would do now, for a hand-built state.

use crate::common::{fighter, item, item_id, kit, rng, stats};
use game_combat::{
    Action, Affliction, Ailment, CombatEvent, Fight, Fighter, ItemEffect, Order, Skill, Tactics, HEAL_BELOW_PERCENT,
};
use game_contracts::{EntityId, ItemKind};
use game_core::Fixed;

const E: EntityId = EntityId(2);
const P1: EntityId = EntityId(1);
const P3: EntityId = EntityId(3);
const P4: EntityId = EntityId(4);
const A6: EntityId = EntityId(6);
const A7: EntityId = EntityId(7);

/// A target with `hp` (max 100) and `defense`.
fn target(id: u64, hp: u32, defense: u32) -> Fighter {
    let mut f = fighter(id, &stats(100, 1, defense, 1, 0));
    f.hp = hp;
    f
}

/// A target at full health with only `hp` max hp (one hit kills it at 12).
fn full(id: u64, hp: u32) -> Fighter {
    fighter(id, &stats(hp, 1, 0, 1, 0))
}

/// The deciding enemy: attack 12, full health.
fn enemy(tactics: Tactics) -> Fighter {
    fighter(2, &stats(100, 12, 0, 5, 0)).with_tactics(tactics)
}

fn fight(players: Vec<Fighter>, enemies: Vec<Fighter>) -> Fight {
    Fight::new(players, enemies, rng(0))
}

fn attack(t: EntityId) -> Option<Action> {
    Some(Action::Attack { target: Some(t) })
}

fn skill(s: Skill, t: Option<EntityId>) -> Option<Action> {
    Some(Action::UseSkill { skill: s, target: t })
}

fn afflict(f: &mut Fighter, a: Ailment) {
    f.ailments.insert(a, Affliction { turns: 3, power: 1, source: EntityId(99) });
}

// --- Levels -------------------------------------------------------------------

#[test]
fn normal_is_the_default_and_decide_needs_an_active_fighter() {
    assert_eq!(fighter(1, &stats(10, 1, 0, 1, 0)).tactics, Tactics::Normal);
    let mut f = fight(vec![target(1, 100, 0)], vec![enemy(Tactics::Normal)]);
    assert_eq!(f.decide(EntityId(42)), None, "not in the fight");
    f.players[0].hp = 0;
    assert_eq!(f.decide(P1), None, "defeated");
}

#[test]
fn wild_attacks_a_random_opponent() {
    let f = fight(vec![target(1, 100, 0), target(3, 100, 0)], vec![enemy(Tactics::Wild)]);
    assert_eq!(f.decide(E), Some(Action::Attack { target: None }));
}

#[test]
fn easy_attacks_the_weakest_and_never_uses_skills_or_items() {
    let e = enemy(Tactics::Easy).with_skill(Skill::PowerStrike).with_skill(Skill::Sweep).with_item_effect(
        kit::pitch_flask().0,
        kit::pitch_flask().1,
        1,
    );
    // P3 and P4 tie on hp: roster order.
    let f = fight(vec![target(1, 50, 0), target(3, 20, 50), target(4, 20, 0)], vec![e]);
    assert_eq!(f.decide(E), attack(P3));
}

// --- Rule 6: the target ---------------------------------------------------------

#[test]
fn normal_targets_the_fewest_hits_not_the_weakest() {
    // P1: 10 hp behind defense 20 -> 1 damage a hit, 10 hits.
    // P3: 30 hp, no defense -> 12 a hit, 3 hits.
    let players = vec![target(1, 10, 20), target(3, 30, 0)];
    let f = fight(players.clone(), vec![enemy(Tactics::Normal)]);
    assert_eq!(f.decide(E), attack(P3), "Normal: fewest hits");
    let f = fight(players, vec![enemy(Tactics::Easy)]);
    assert_eq!(f.decide(E), attack(P1), "Easy: weakest");
}

#[test]
fn normal_prefers_a_kill() {
    // P1 dies to one hit (12 hp); P3 has 5 hp but defense 11 (1 a hit, 5 hits).
    let f = fight(vec![target(1, 12, 0), target(3, 5, 11)], vec![enemy(Tactics::Normal)]);
    assert_eq!(f.decide(E), attack(P1));
}

#[test]
fn normal_breaks_ties_by_damage_then_hp_then_roster() {
    // Two hits each: P1 takes 12 a hit, P3 takes 10 -> P1 (more damage).
    let f = fight(vec![target(3, 20, 2), target(1, 24, 0)], vec![enemy(Tactics::Normal)]);
    assert_eq!(f.decide(E), attack(P1));
    // Two hits, 12 damage each: P4 has fewer hp -> P4.
    let f = fight(vec![target(1, 24, 0), target(4, 20, 0)], vec![enemy(Tactics::Normal)]);
    assert_eq!(f.decide(E), attack(P4));
    // All equal: roster order.
    let f = fight(vec![target(3, 24, 0), target(1, 24, 0)], vec![enemy(Tactics::Normal)]);
    assert_eq!(f.decide(E), attack(P3));
}

#[test]
fn a_defending_opponent_is_less_attractive() {
    // P1 (12 hp) would die to one hit, but it defends: 6 a hit, 2 hits, like
    // P3 (20 hp, 12 a hit) who takes more damage -> P3.
    let mut f = fight(vec![target(1, 12, 0), target(3, 20, 0)], vec![enemy(Tactics::Normal)]);
    assert_eq!(f.decide(E), attack(P1), "not defending: one hit");
    f.players[0].guarding = true; // as after its Defend (Fight::new resets guards)
    assert_eq!(f.decide(E), attack(P3));
}

#[test]
fn hard_does_not_wake_sleepers_unless_it_can_finish_them() {
    let mut sleeper = target(1, 20, 0);
    afflict(&mut sleeper, Ailment::Sleep);
    let awake = target(3, 100, 0);
    let f = fight(vec![sleeper.clone(), awake.clone()], vec![enemy(Tactics::Hard)]);
    assert_eq!(f.decide(E), attack(P3), "Hard leaves the sleeper asleep");
    let f = fight(vec![sleeper.clone(), awake.clone()], vec![enemy(Tactics::Normal)]);
    assert_eq!(f.decide(E), attack(P1), "Normal goes for fewest hits");
    sleeper.hp = 12;
    let f = fight(vec![sleeper, awake], vec![enemy(Tactics::Hard)]);
    assert_eq!(f.decide(E), attack(P1), "one hit defeats it: no waking");
}

#[test]
fn hard_hunts_healers_first() {
    // Same hits for both; P3 knows Mend.
    let healer = target(3, 50, 0).with_skill(Skill::Mend);
    let f = fight(vec![target(1, 50, 0), healer.clone()], vec![enemy(Tactics::Hard)]);
    assert_eq!(f.decide(E), attack(P3));
    let f = fight(vec![target(1, 50, 0), healer], vec![enemy(Tactics::Normal)]);
    assert_eq!(f.decide(E), attack(P1), "Normal: roster order");
    // A healer needing more hits than another opponent is not preferred.
    let healer = target(3, 100, 0).with_skill(Skill::Purify);
    let f = fight(vec![target(1, 50, 0), healer], vec![enemy(Tactics::Hard)]);
    assert_eq!(f.decide(E), attack(P1));
}

// --- Rule 1: heal ---------------------------------------------------------------------

#[test]
fn heal_the_lowest_ally_at_or_below_the_threshold() {
    let at = |hp: u32| {
        let mut a = fighter(6, &stats(100, 1, 0, 1, 0));
        a.hp = hp;
        a
    };
    let e = enemy(Tactics::Normal).with_skill(Skill::Mend);
    let f = fight(vec![target(1, 100, 0)], vec![e.clone(), at(HEAL_BELOW_PERCENT)]);
    assert_eq!(f.decide(E), skill(Skill::Mend, Some(A6)), "exactly at the threshold");
    let f = fight(vec![target(1, 100, 0)], vec![e.clone(), at(HEAL_BELOW_PERCENT + 1)]);
    assert_eq!(f.decide(E), attack(P1), "above it: no heal");
    // Two low allies: the lowest share (A7: 10/50 = 20% < A6: 30%).
    let mut a7 = fighter(7, &stats(50, 1, 0, 1, 0));
    a7.hp = 10;
    let f = fight(vec![target(1, 100, 0)], vec![e.clone(), at(30), a7]);
    assert_eq!(f.decide(E), skill(Skill::Mend, Some(A7)));
    // Itself.
    let mut me = e;
    me.hp = 20;
    let f = fight(vec![target(1, 100, 0)], vec![me]);
    assert_eq!(f.decide(E), skill(Skill::Mend, Some(E)));
}

#[test]
fn heal_with_the_strongest_potion_when_mend_is_not_ready() {
    let big = item("elixir", ItemKind::Consumable, 50);
    let small = item("health_potion", ItemKind::Consumable, 30);
    let mut e = enemy(Tactics::Normal)
        .with_skill(Skill::Mend)
        .with_item_effect(small.id.clone(), ItemEffect::from_item(&small), 1)
        .with_item_effect(big.id.clone(), ItemEffect::from_item(&big), 1);
    e.hp = 10;
    e.skills.insert(Skill::Mend, 5); // cooling down
    let f = fight(vec![target(1, 100, 0)], vec![e.clone()]);
    assert_eq!(f.decide(E), Some(Action::UseItem { item: item_id("elixir"), target: Some(E) }));
    // Silenced: Mend is not ready either.
    e.skills.insert(Skill::Mend, 0);
    afflict(&mut e, Ailment::Silence);
    let f = fight(vec![target(1, 100, 0)], vec![e]);
    assert_eq!(f.decide(E), Some(Action::UseItem { item: item_id("elixir"), target: Some(E) }));
}

#[test]
fn no_tool_no_heal() {
    let mut e = enemy(Tactics::Normal);
    e.hp = 5;
    let f = fight(vec![target(1, 100, 0)], vec![e]);
    assert_eq!(f.decide(E), attack(P1));
}

// --- Rule 2: free an ally (Hard) ---------------------------------------------------

#[test]
fn hard_frees_the_most_urgent_ally_it_can_help() {
    let mut sleeper = fighter(6, &stats(100, 1, 0, 1, 0));
    afflict(&mut sleeper, Ailment::Sleep);
    let mut burning = fighter(7, &stats(100, 1, 0, 1, 0));
    afflict(&mut burning, Ailment::Burn);
    let allies = |e: Fighter| vec![e, burning.clone(), sleeper.clone()];
    // Purify: the sleeper first (it loses turns), although listed last.
    let f = fight(vec![target(1, 100, 0)], allies(enemy(Tactics::Hard).with_skill(Skill::Purify)));
    assert_eq!(f.decide(E), skill(Skill::Purify, Some(A6)));
    // Normal does not free allies.
    let f = fight(vec![target(1, 100, 0)], allies(enemy(Tactics::Normal).with_skill(Skill::Purify)));
    assert_eq!(f.decide(E), attack(P1));
    // Only an aloe salve: it cannot wake the sleeper, and burn is not worth
    // a turn (see the tactics docs), so it attacks.
    let (id, e) = kit::aloe_salve();
    let f = fight(vec![target(1, 100, 0)], allies(enemy(Tactics::Hard).with_item_effect(id, e, 1)));
    assert_eq!(f.decide(E), attack(P1));
    // Smelling salts: the sleeper.
    let (id, e) = kit::smelling_salts();
    let f = fight(vec![target(1, 100, 0)], allies(enemy(Tactics::Hard).with_item_effect(id, e, 1)));
    assert_eq!(f.decide(E), Some(Action::UseItem { item: item_id("smelling_salts"), target: Some(A6) }));
}

#[test]
fn a_silenced_ally_without_skills_needs_no_help() {
    let mut mute = fighter(6, &stats(100, 1, 0, 1, 0));
    afflict(&mut mute, Ailment::Silence);
    let e = enemy(Tactics::Hard).with_skill(Skill::Purify);
    let f = fight(vec![target(1, 100, 0)], vec![e.clone(), mute.clone()]);
    assert_eq!(f.decide(E), attack(P1));
    let f = fight(vec![target(1, 100, 0)], vec![e, mute.with_skill(Skill::Mend)]);
    assert_eq!(f.decide(E), skill(Skill::Purify, Some(A6)));
}

// --- Rule 7: interrupt -----------------------------------------------------------------

#[test]
fn silence_the_target_when_it_is_about_to_heal() {
    // P1 is the target (2 hits; P3 behind defense 50 needs 20); it knows Mend
    // and its ally P3 is low, so its own tactics would Mend next turn: E
    // silences it. With P3 healthy, P1 would just attack: no silence.
    for t in [Tactics::Normal, Tactics::Hard] {
        let e = enemy(t).with_skill(Skill::Silence);
        let healer = full(1, 13).with_skill(Skill::Mend);
        let f = fight(vec![healer.clone(), target(3, 20, 50)], vec![e.clone()]);
        assert_eq!(f.decide(P1), skill(Skill::Mend, Some(P3)), "{t:?}: P1 would mend P3");
        assert_eq!(f.decide(E), skill(Skill::Silence, Some(P1)), "{t:?}");
        let f = fight(vec![healer, target(3, 100, 50)], vec![e]);
        assert_eq!(f.decide(E), attack(P1), "{t:?}: nobody to heal, nothing to interrupt");
    }
    // A healer that one hit defeats: Hard finishes it (rule 6 before rule 7),
    // Normal still silences it.
    let healer = full(1, 12).with_skill(Skill::Mend);
    let f = fight(vec![healer.clone(), target(3, 20, 50)], vec![enemy(Tactics::Hard).with_skill(Skill::Silence)]);
    assert_eq!(f.decide(E), attack(P1));
    let f = fight(vec![healer, target(3, 20, 50)], vec![enemy(Tactics::Normal).with_skill(Skill::Silence)]);
    assert_eq!(f.decide(E), skill(Skill::Silence, Some(P1)));
}

#[test]
fn only_the_skills_worth_it_are_interrupted() {
    // P1 would PowerStrike next turn: not one of INTERRUPT_SKILLS.
    let e = enemy(Tactics::Normal).with_skill(Skill::Silence);
    let striker = target(1, 12, 0).with_skill(Skill::PowerStrike);
    let f = fight(vec![striker], vec![e.clone()]);
    assert_eq!(f.decide(P1), skill(Skill::PowerStrike, Some(E)));
    assert!(!game_combat::INTERRUPT_SKILLS.contains(&Skill::PowerStrike));
    assert_eq!(f.decide(E), attack(P1));
    // P1 would Sweep (two enemies): interrupted.
    let sweeper = target(1, 12, 0).with_skill(Skill::Sweep);
    let f = fight(vec![sweeper], vec![e, fighter(6, &stats(100, 1, 0, 1, 0))]);
    assert_eq!(f.decide(E), skill(Skill::Silence, Some(P1)));
}

#[test]
fn wild_and_easy_fighters_never_cast_so_are_never_interrupted() {
    for t in [Tactics::Wild, Tactics::Easy] {
        let e = enemy(Tactics::Hard).with_skill(Skill::Silence);
        let healer = target(1, 12, 0).with_skill(Skill::Mend).with_tactics(t);
        let f = fight(vec![healer, target(3, 20, 50)], vec![e]);
        assert_eq!(f.decide(E), attack(P1), "{t:?}");
    }
}

#[test]
fn no_silence_on_a_silenced_or_immune_target() {
    let e = enemy(Tactics::Normal).with_skill(Skill::Silence);
    let mut quiet = target(1, 12, 0).with_skill(Skill::Mend);
    afflict(&mut quiet, Ailment::Silence);
    let f = fight(vec![quiet, target(3, 20, 50)], vec![e.clone()]);
    assert_eq!(f.decide(E), attack(P1), "already silenced (and so not about to cast)");
    let immune = target(1, 12, 0).with_skill(Skill::Mend).with_resistance(Ailment::Silence, Fixed::ONE);
    let f = fight(vec![immune, target(3, 20, 50)], vec![e]);
    assert_eq!(f.decide(E), attack(P1), "immune");
}
#[test]
fn the_prediction_is_judged_for_the_next_round() {
    // Before round 1, E's turn would be in round 1 and P1's next turn is
    // judged for round 2: a Mend ready in round 2 counts, one ready in round 3
    // does not.
    let e = enemy(Tactics::Normal).with_skill(Skill::Silence);
    let mut healer = target(1, 12, 0).with_skill(Skill::Mend);
    healer.skills.insert(Skill::Mend, 2);
    let f = fight(vec![healer.clone(), target(3, 20, 50)], vec![e.clone()]);
    assert_eq!(f.round, 0);
    assert_eq!(f.decide(E), skill(Skill::Silence, Some(P1)));
    healer.skills.insert(Skill::Mend, 3);
    let f = fight(vec![healer, target(3, 20, 50)], vec![e]);
    assert_eq!(f.decide(E), attack(P1));
}
#[test]
fn only_the_target_is_interrupted() {
    // E targets P3 (one hit); P1, about to mend, is not its target: no silence.
    let e = enemy(Tactics::Normal).with_skill(Skill::Silence);
    let healer = target(1, 100, 0).with_skill(Skill::Mend);
    let f = fight(vec![healer, full(3, 12), target(4, 20, 50)], vec![e]);
    assert_eq!(f.decide(P1), skill(Skill::Mend, Some(P4)));
    assert_eq!(f.decide(E), attack(P3));
}

#[test]
fn hard_hunts_the_healer_and_silences_it_before_it_heals() {
    // Same hits for P1 and the healer P3: Hard targets the healer, and since
    // P3 is about to mend P4, silences it. Normal attacks P1 (roster order).
    let healer = target(3, 50, 0).with_skill(Skill::Mend);
    let players = vec![target(1, 50, 0), healer, target(4, 20, 50)];
    let f = fight(players.clone(), vec![enemy(Tactics::Hard).with_skill(Skill::Silence)]);
    assert_eq!(f.decide(E), skill(Skill::Silence, Some(P3)));
    let f = fight(players, vec![enemy(Tactics::Normal).with_skill(Skill::Silence)]);
    assert_eq!(f.decide(E), attack(P1));
}
#[test]
fn lullaby_needs_two_opponents_it_can_put_to_sleep() {
    let e = enemy(Tactics::Normal).with_skill(Skill::Lullaby);
    let f = fight(vec![target(1, 100, 0), target(3, 100, 0)], vec![e.clone()]);
    assert_eq!(f.decide(E), skill(Skill::Lullaby, None));
    // One immune, one asleep: only P1 left -> no lullaby.
    let mut asleep = target(4, 100, 0);
    afflict(&mut asleep, Ailment::Sleep);
    let immune = target(3, 100, 0).with_resistance(Ailment::Sleep, Fixed::ONE);
    let f = fight(vec![target(1, 100, 0), immune, asleep], vec![e]);
    assert!(!matches!(f.decide(E), Some(Action::UseSkill { skill: Skill::Lullaby, .. })));
}

#[test]
fn sweep_needs_two_opponents_and_hard_will_not_wake_anyone() {
    let e = |t| enemy(t).with_skill(Skill::Sweep);
    let f = fight(vec![target(1, 100, 0)], vec![e(Tactics::Normal)]);
    assert_eq!(f.decide(E), attack(P1), "one opponent");
    let f = fight(vec![target(1, 100, 0), target(3, 100, 0)], vec![e(Tactics::Normal)]);
    assert_eq!(f.decide(E), skill(Skill::Sweep, None));
    let mut asleep = target(3, 100, 0);
    afflict(&mut asleep, Ailment::Sleep);
    let f = fight(vec![target(1, 100, 0), asleep.clone()], vec![e(Tactics::Normal)]);
    assert_eq!(f.decide(E), skill(Skill::Sweep, None), "Normal sweeps anyway");
    let f = fight(vec![target(1, 100, 0), asleep], vec![e(Tactics::Hard)]);
    assert_eq!(f.decide(E), attack(P1), "Hard does not");
}

// --- Rules 7 to 10 ---------------------------------------------------------------------------

#[test]
fn hard_finishes_with_a_plain_attack() {
    let e = |t| enemy(t).with_skill(Skill::PowerStrike);
    let f = fight(vec![target(1, 12, 0)], vec![e(Tactics::Hard)]);
    assert_eq!(f.decide(E), attack(P1), "keeps PowerStrike for later");
    let f = fight(vec![target(1, 12, 0)], vec![e(Tactics::Normal)]);
    assert_eq!(f.decide(E), skill(Skill::PowerStrike, Some(P1)));
}

#[test]
fn ailment_skills_and_items_only_where_they_can_land() {
    let (powder, powder_effect) = kit::sleep_powder();
    let e = enemy(Tactics::Normal)
        .with_skill(Skill::ShieldBash)
        .with_skill(Skill::FlameStrike)
        .with_skill(Skill::PowerStrike)
        .with_item_effect(powder, powder_effect, 1);
    let decide = |t: Fighter| fight(vec![t], vec![e.clone()]).decide(E);
    assert_eq!(decide(target(1, 100, 0)), skill(Skill::ShieldBash, Some(P1)));
    let mut t = target(1, 100, 0);
    afflict(&mut t, Ailment::Stun);
    assert_eq!(decide(t.clone()), skill(Skill::FlameStrike, Some(P1)), "already stunned");
    afflict(&mut t, Ailment::Burn);
    assert_eq!(
        decide(t.clone()),
        Some(Action::UseItem { item: item_id("sleep_powder"), target: Some(P1) }),
        "stunned and burning: the sleep powder"
    );
    let t = t.with_resistance(Ailment::Sleep, Fixed::ONE);
    assert_eq!(decide(t), skill(Skill::PowerStrike, Some(P1)), "nothing can land: PowerStrike");
    let immune = target(1, 100, 0).with_resistance(Ailment::Stun, Fixed::ONE);
    assert_eq!(decide(immune), skill(Skill::FlameStrike, Some(P1)), "immune to stun");
}

#[test]
fn skills_on_cooldown_or_while_silenced_are_not_chosen() {
    let mut e = enemy(Tactics::Normal).with_skill(Skill::PowerStrike);
    e.skills.insert(Skill::PowerStrike, 3);
    let f = fight(vec![target(1, 100, 0)], vec![e.clone()]);
    assert_eq!(f.decide(E), attack(P1), "cooling down until round 3");
    e.skills.insert(Skill::PowerStrike, 0);
    afflict(&mut e, Ailment::Silence);
    let f = fight(vec![target(1, 100, 0)], vec![e]);
    assert_eq!(f.decide(E), attack(P1), "silenced");
}

// --- In a fight ---------------------------------------------------------------------------------

#[test]
fn the_decision_is_what_happens() {
    // E is the fastest: what `decide` says before the round is what it does.
    let e = enemy(Tactics::Normal).with_skill(Skill::ShieldBash);
    let mut f = fight(vec![target(1, 100, 0), target(3, 30, 0)], vec![e]);
    assert_eq!(f.decide(E), skill(Skill::ShieldBash, Some(P3)));
    f.play_round(&[]).unwrap();
    assert_eq!(f.events[0], CombatEvent::SkillUsed { user: E, skill: Skill::ShieldBash });
    assert!(matches!(f.events[1], CombatEvent::Damage { attacker: E, target: P3, .. }));
}

#[test]
fn the_decision_is_made_when_the_turn_comes() {
    // Before the round E would attack P3 (one hit). But its ally, enemy 6,
    // is faster and kills P3 first: when E's turn comes it decides again.
    let killer = fighter(6, &stats(100, 50, 0, 9, 0)).with_tactics(Tactics::Normal);
    let mut f = fight(vec![target(1, 100, 0), target(3, 12, 0)], vec![enemy(Tactics::Normal), killer]);
    assert_eq!(f.decide(E), attack(P3), "before the round: P3 (one hit)");
    f.play_round(&[]).unwrap();
    // Enemy 6 (speed 9) kills P3 (one hit) first; E then attacks P1.
    assert_eq!(f.events[1], CombatEvent::Defeated { entity: P3, by: A6 });
    assert!(f.events.contains(&CombatEvent::Damage { attacker: E, target: P1, amount: 12, crit: false }));
}

#[test]
fn players_without_orders_auto_battle_with_their_tactics() {
    // Player 1 (Normal, with Mend) mends player 3 (low) without an order; with
    // an order it does what it is told.
    let healer = fighter(1, &stats(100, 5, 0, 9, 0)).with_skill(Skill::Mend);
    let mut hurt = fighter(3, &stats(100, 5, 0, 8, 0));
    hurt.hp = 20;
    let foe = fighter(2, &stats(100, 0, 0, 1, 0));
    let mut f = fight(vec![healer.clone(), hurt.clone()], vec![foe.clone()]);
    f.play_round(&[]).unwrap();
    assert!(matches!(f.events[1], CombatEvent::Healed { healer: P1, target: P3, .. }));
    let mut g = fight(vec![healer, hurt], vec![foe]);
    g.play_round(&[Order::new(P1, Action::Defend)]).unwrap();
    assert_eq!(g.events[0], CombatEvent::Defended { entity: P1 });
}

#[test]
fn tactics_decisions_draw_nothing() {
    // Same seed, same fight; and with every crit at 0 and distinct speeds,
    // Normal and Hard fights draw exactly one crit draw per hit.
    let build = |seed| {
        let players = vec![
            fighter(1, &stats(80, 9, 2, 9, 0)).with_skill(Skill::Mend).with_skill(Skill::PowerStrike),
            fighter(3, &stats(60, 7, 1, 8, 0)).with_skill(Skill::Sweep),
        ];
        let enemies = vec![
            fighter(2, &stats(70, 8, 1, 7, 0)).with_tactics(Tactics::Hard).with_skill(Skill::Silence),
            fighter(6, &stats(50, 6, 0, 6, 0)).with_tactics(Tactics::Normal).with_skill(Skill::Purify),
        ];
        Fight::new(players, enemies, rng(seed))
    };
    let (mut a, mut b) = (build(3), build(3));
    a.run();
    b.run();
    assert_eq!(a, b);
    let hits = a.events.iter().filter(|e| matches!(e, CombatEvent::Damage { .. })).count();
    let rolls = a
        .events
        .iter()
        .filter(|e| matches!(e, CombatEvent::AilmentApplied { .. } | CombatEvent::AilmentResisted { .. }))
        .count();
    let mut r = rng(3);
    for _ in 0..hits + rolls {
        r.below(10_000);
    }
    assert_eq!(a.rng, r, "decisions drew nothing: only crits and ailment rolls");
}

#[test]
fn decide_between_rounds_looks_at_the_next_round() {
    // E (fastest) uses PowerStrike in round 1: ready again in round
    // 1 + cooldown. After the round before that one, `decide` already says
    // PowerStrike, and that is what E does in the next round.
    let e = enemy(Tactics::Normal).with_skill(Skill::PowerStrike);
    let mut f = fight(vec![fighter(1, &stats(100_000, 0, 0, 1, 0))], vec![e]);
    f.play_round(&[]).unwrap();
    assert_eq!(f.events[0], CombatEvent::SkillUsed { user: E, skill: Skill::PowerStrike });
    let ready = 1 + Skill::PowerStrike.cooldown();
    while f.round + 1 < ready {
        assert_eq!(f.decide(E), attack(P1), "round {} is too early", f.round + 1);
        f.play_round(&[]).unwrap();
    }
    assert_eq!(f.decide(E), skill(Skill::PowerStrike, Some(P1)), "round {ready}");
    let mark = f.events.len();
    f.play_round(&[]).unwrap();
    assert_eq!(f.events[mark], CombatEvent::SkillUsed { user: E, skill: Skill::PowerStrike });
}

#[test]
fn nobody_decides_once_the_fight_is_over() {
    let mut f = fight(vec![fighter(1, &stats(100, 50, 0, 9, 0))], vec![fighter(2, &stats(1, 0, 0, 1, 0))]);
    f.run();
    assert_eq!(f.decide(P1), None);
}

/// Player successes (enemies defeated or fled) in 400 fights of `scenario`
/// with every enemy on `t`.
fn player_wins(scenario: u8, t: Tactics) -> u32 {
    let mut wins = 0;
    for seed in 0..400 {
        let enemy_kit = |f: Fighter| {
            f.with_tactics(t)
                .with_skill(Skill::ShieldBash)
                .with_skill(Skill::Silence)
                .with_skill(Skill::Lullaby)
                .with_skill(Skill::Mend)
                .with_skill(Skill::Purify)
                .with_skill(Skill::PowerStrike)
        };
        let (players, enemies) = match scenario {
            // A skilled party (Normal auto-battle) against four skilled enemies.
            0 => (
                vec![
                    fighter(1, &stats(120, 14, 6, 8, 750)).with_skill(Skill::PowerStrike).with_skill(Skill::Sweep),
                    fighter(3, &stats(80, 8, 3, 9, 500)).with_skill(Skill::Mend).with_skill(Skill::Purify),
                    fighter(4, &stats(90, 11, 4, 7, 500)).with_skill(Skill::FlameStrike),
                ],
                vec![
                    enemy_kit(fighter(101, &stats(70, 12, 4, 10, 1_000))),
                    enemy_kit(fighter(102, &stats(45, 9, 1, 12, 500))),
                    enemy_kit(fighter(103, &stats(45, 9, 1, 6, 500))),
                    enemy_kit(fighter(104, &stats(60, 10, 2, 8, 0))),
                ],
            ),
            // Plain fighters (no skills) against three enemies with offensive
            // skills only (no healing).
            1 => {
                let brute = |f: Fighter| {
                    f.with_tactics(t)
                        .with_skill(Skill::ShieldBash)
                        .with_skill(Skill::FlameStrike)
                        .with_skill(Skill::Sweep)
                        .with_skill(Skill::PowerStrike)
                };
                (
                    vec![
                        fighter(1, &stats(90, 13, 5, 8, 500)),
                        fighter(3, &stats(90, 11, 4, 9, 500)),
                        fighter(4, &stats(90, 12, 3, 7, 500)),
                    ],
                    vec![
                        brute(fighter(101, &stats(90, 12, 4, 10, 500))),
                        brute(fighter(102, &stats(80, 11, 3, 11, 500))),
                        brute(fighter(103, &stats(80, 11, 3, 6, 500))),
                    ],
                )
            }
            // A duo with a healer and potions against a swarm of five.
            _ => (
                vec![
                    fighter(1, &stats(150, 15, 6, 8, 1_000))
                        .with_skill(Skill::Sweep)
                        .with_item(&crate::common::potion(), 2),
                    fighter(3, &stats(100, 7, 4, 9, 500)).with_skill(Skill::Mend).with_skill(Skill::Lullaby),
                ],
                (0..5).map(|n| enemy_kit(fighter(101 + n, &stats(40, 9, 1, 5 + n as u32, 500)))).collect(),
            ),
        };
        let mut f = Fight::new(players, enemies, rng(seed));
        f.run();
        // A player success: the enemies are defeated, or they flee.
        let side = game_combat::Side::Enemies;
        wins += u32::from(matches!(f.outcome, game_combat::Outcome::Fled { side: s } if s == side)
            || f.winner() == Some(game_combat::Side::Players));
    }
    wins
}

#[test]
fn difficulty_is_ordered() {
    // Over three match-ups, the same party wins less often the higher the
    // enemies' tactics: Wild >= Easy > Normal > Hard. Fails if tuning the
    // rules or constants breaks the ladder.
    for scenario in 0..3 {
        let w: Vec<u32> = [Tactics::Wild, Tactics::Easy, Tactics::Normal, Tactics::Hard]
            .into_iter()
            .map(|t| player_wins(scenario, t))
            .collect();
        println!("scenario {scenario}: player successes {w:?} of 400 against Wild, Easy, Normal, Hard");
        assert!(w[0] >= w[1] && w[1] > w[2] && w[2] > w[3], "scenario {scenario}: players win {w:?}");
    }
}

// --- Rules 1, 3, 4: retreat, panic, brace; affinities in targeting ----------------------

/// A fight against P1 where E (at `hp` of 100) was jolted by a blow of `jolt`
/// (set on the fight: `Fight::new` clears jolts, like guards).
fn jolted_fight(e: Fighter, hp: u32, jolt: u32) -> Fight {
    let mut f = fight(vec![target(1, 100, 0)], vec![e]);
    f.enemies[0].hp = hp;
    f.enemies[0].jolted = jolt;
    f
}

#[test]
fn every_level_retreats_from_opponents_far_above_it() {
    use game_combat::FLEE_LEVEL_GAP;
    for t in [Tactics::Wild, Tactics::Easy, Tactics::Normal, Tactics::Hard] {
        let strong = target(3, 100, 0).with_level(1 + FLEE_LEVEL_GAP);
        let f = fight(vec![target(1, 100, 0), strong], vec![enemy(t)]);
        assert_eq!(f.decide(E), Some(Action::Flee), "{t:?}: the strongest opponent decides");
        let close = target(3, 100, 0).with_level(FLEE_LEVEL_GAP);
        let f = fight(vec![target(1, 100, 0), close], vec![enemy(t)]);
        assert_ne!(f.decide(E), Some(Action::Flee), "{t:?}: one level short");
        // A strong opponent that is out of the fight does not count.
        let mut gone = target(3, 100, 0).with_level(1 + FLEE_LEVEL_GAP);
        gone.hp = 0;
        let f = fight(vec![target(1, 100, 0), target(4, 100, 0)], vec![enemy(t)]);
        let mut f2 = f.clone();
        f2.players[1] = gone;
        assert_ne!(f2.decide(E), Some(Action::Flee), "{t:?}: defeated opponents do not scare");
    }
}

#[test]
fn panic_flees_when_jolted_and_low_but_not_wild_or_hard() {
    use game_combat::PANIC_BELOW_PERCENT;
    let low = PANIC_BELOW_PERCENT;
    for t in [Tactics::Easy, Tactics::Normal] {
        let f = jolted_fight(enemy(t), low, 5);
        assert_eq!(f.decide(E), Some(Action::Flee), "{t:?}: jolted at the threshold");
        let f = jolted_fight(enemy(t), low, 0);
        assert_ne!(f.decide(E), Some(Action::Flee), "{t:?}: low but not jolted");
        let f = jolted_fight(enemy(t), low + 1, 5);
        assert_ne!(f.decide(E), Some(Action::Flee), "{t:?}: jolted but above the threshold");
    }
    let f = jolted_fight(enemy(Tactics::Wild), 5, 5);
    assert_eq!(f.decide(E), Some(Action::Attack { target: None }), "Wild fights on");
    let f = jolted_fight(enemy(Tactics::Hard), 5, 2);
    assert_eq!(f.decide(E), attack(P1), "Hard does not panic (and 2 < 5: no brace)");
}

#[test]
fn brace_when_one_more_such_blow_would_defeat_it() {
    // Above the panic threshold, jolted by 45 with 40 hp left: defend.
    let f = jolted_fight(enemy(Tactics::Normal), 40, 45);
    assert_eq!(f.decide(E), Some(Action::Defend));
    let f = jolted_fight(enemy(Tactics::Normal), 40, 39);
    assert_eq!(f.decide(E), attack(P1), "it would survive another such blow");
    // Hard braces even when low (it never panics).
    let f = jolted_fight(enemy(Tactics::Hard), 10, 12);
    assert_eq!(f.decide(E), Some(Action::Defend));
    // Easy never braces.
    let f = jolted_fight(enemy(Tactics::Easy), 40, 45);
    assert_eq!(f.decide(E), attack(P1));
}

#[test]
fn healing_comes_before_panic_and_brace() {
    let f = jolted_fight(enemy(Tactics::Normal).with_skill(Skill::Mend), 20, 30);
    assert_eq!(f.decide(E), skill(Skill::Mend, Some(E)));
}

#[test]
fn weaknesses_are_exploited_and_resistances_avoided() {
    use game_combat::{Affinity, Element};
    // E's fire: P1 neutral (12 a hit, 3 hits for 30 hp), P3 weak (18, 2 hits).
    let e = enemy(Tactics::Normal).with_element(Element::Fire);
    let weak = target(3, 30, 0).with_affinity(Element::Fire, Affinity::Weak);
    let f = fight(vec![target(1, 30, 0), weak], vec![e.clone()]);
    assert_eq!(f.decide(E), attack(P3));
    // P1 resistant (6 a hit, 5 hits), P3 neutral with more hp (36: 3 hits).
    let resistant = target(1, 30, 0).with_affinity(Element::Fire, Affinity::Resistant);
    let f = fight(vec![resistant, target(3, 36, 0)], vec![e]);
    assert_eq!(f.decide(E), attack(P3));
}

#[test]
fn a_crit_on_a_weakness_makes_a_normal_enemy_panic_and_flee() {
    use game_combat::{Affinity, Element};
    // P (faster, fire, always crits) hits E (fire-weak, 40 hp): 12 - 2 = 10,
    // crit 20, weak 30. E is left at 10/40 = 25%, jolted: it panics and flees.
    let p = fighter(1, &stats(100, 12, 0, 9, 10_000)).with_element(Element::Fire);
    let e = fighter(2, &stats(40, 5, 2, 1, 0)).with_affinity(Element::Fire, Affinity::Weak);
    let mut f = fight(vec![p], vec![e]);
    f.play_round(&[]).unwrap();
    assert_eq!(f.enemies[0].hp, 10);
    assert!(matches!(f.events.last(), Some(CombatEvent::FleeAttempted { entity: E, .. })), "{:?}", f.events);
}

#[test]
fn an_outleveled_enemy_flees_at_once_and_gives_no_xp() {
    let hero = fighter(1, &stats(100, 12, 0, 1, 0)).with_level(20);
    let rat = fighter(2, &stats(100, 2, 0, 9, 0)).with_level(1).with_xp(5);
    let mut escaped = 0;
    for seed in 0..20 {
        let mut f = Fight::new(vec![hero.clone()], vec![rat.clone()], rng(seed));
        f.play_round(&[]).unwrap();
        assert!(matches!(f.events[0], CombatEvent::FleeAttempted { entity: E, .. }), "seed {seed}");
        if f.is_over() {
            // It escaped (the hero cannot defeat 100 hp in one hit).
            assert_eq!(f.outcome, game_combat::Outcome::Fled { side: game_combat::Side::Enemies });
            assert_eq!(f.xp_earned()[&P1], 0);
            escaped += 1;
        }
    }
    assert!(escaped > 10, "the rat is fast: it usually escapes ({escaped}/20)");
}
