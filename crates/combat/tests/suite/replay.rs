//! Fight replays in core's replay format (`game_combat::replay`): record a
//! fight with orders, write it as text, read it back, verify it; any change
//! to an order, the starting fight, the rules, or the state layout is caught.

use crate::common::{ailment_fight, rich_orders};
use game_combat::replay::{record, verify};
use game_combat::{Action, CombatRules, Fight, Order, RULES_REVISION, rules_hash};
use game_contracts::EntityId;
use game_core::{Fixed, Rng};
use game_core::hash::Checksum;
use game_core::replay::{Replay, ReplayError, SetupDiff, SetupPart};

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

#[test]
fn a_replay_records_the_rules_fingerprint() {
    let (initial, rounds) = script(7);
    let (_, rep) = record(7, initial, &rounds);
    let hash = rules_hash(&CombatRules::current());
    assert_eq!(rep.setup, vec![SetupPart { name: "rules".into(), hash }]);
    assert!(rep.to_text().contains(&format!("\nsetup rules={hash:016x}\n")));
}

#[test]
fn a_replay_made_under_other_rules_is_refused_by_name() {
    let (initial, rounds) = script(8);
    let (_, rep) = record(8, initial.clone(), &rounds);
    let current = rules_hash(&CombatRules::current());
    // As if recorded by a build whose rules differ (another constant or revision).
    let mut old = rep.clone();
    old.setup[0].hash = current ^ 1;
    let e = verify(initial.clone(), &old).unwrap_err();
    assert_eq!(
        e,
        ReplayError::SetupMismatch {
            parts: vec![SetupDiff { name: "rules".into(), recorded: Some(current ^ 1), given: Some(current) }]
        }
    );
    assert!(e.to_string().contains("the setup differs from the replay's: rules"), "{e}");
    // A replay that recorded no rules at all is refused too.
    let mut bare = rep;
    bare.setup.clear();
    assert!(matches!(verify(initial, &bare), Err(ReplayError::SetupMismatch { .. })));
}

#[test]
fn every_rule_changes_the_fingerprint() {
    let base = CombatRules::current();
    let h = rules_hash(&base);
    let bump = |f: Fixed| Fixed::from_raw(f.raw() + 1);
    let mut changed: Vec<(&str, CombatRules)> = Vec::new();
    macro_rules! each {
        (u32: $($f:ident),*; fixed: $($x:ident),*) => {
            $( let mut r = base.clone(); r.$f += 1; changed.push((stringify!($f), r)); )*
            $( let mut r = base.clone(); r.$x = bump(r.$x); changed.push((stringify!($x), r)); )*
        };
    }
    each!(
        u32: revision, max_rounds, max_players, max_enemies, guard_divisor, revive_hp, weak_damage_percent,
            resistant_damage_percent, power_strike_multiplier, power_strike_cooldown, sweep_divisor, sweep_cooldown,
            venom_strike_cooldown, venom_strike_poison_turns, venom_strike_poison_percent, shield_bash_divisor,
            shield_bash_cooldown, shield_bash_stun_turns, lullaby_cooldown, lullaby_sleep_turns, purify_cooldown,
            mend_cooldown, mend_heal_percent, silence_cooldown, silence_turns, flee_level_gap, heal_below_percent,
            panic_below_percent, area_min_targets;
        fixed: venom_strike_poison_chance, shield_bash_stun_chance, lullaby_sleep_chance, silence_chance
    );
    let mut r = base.clone();
    r.interrupt_skills.pop();
    changed.push(("interrupt_skills", r));
    for (field, r) in &changed {
        assert_ne!(rules_hash(r), h, "changing `{field}` does not change the rules fingerprint");
    }
    // 33 scalar fields + the skill list: every field of CombatRules.
    assert_eq!(changed.len(), 34);
}

#[test]
fn the_current_rules_are_the_constants() {
    let r = CombatRules::current();
    assert_eq!(r.revision, RULES_REVISION);
    assert_eq!(r.max_rounds, game_combat::MAX_ROUNDS);
    assert_eq!(r.guard_divisor, game_combat::GUARD_DIVISOR);
    assert_eq!(r.silence_chance, game_combat::SILENCE_CHANCE);
    assert_eq!(r.area_min_targets as usize, game_combat::AREA_MIN_TARGETS);
    assert_eq!(r.interrupt_skills, game_combat::INTERRUPT_SKILLS.to_vec());
}
