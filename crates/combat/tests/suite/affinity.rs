//! Elements, affinities, jolts and levels, on hand-built fights. Numbers come
//! from the placeholder constants.

use crate::common::{duel, fighter, rng, stats, wild_fighter};
use game_combat::{
    Action, Affinity, CombatEvent, Element, Fight, Order, RESISTANT_DAMAGE_PERCENT, Skill, WEAK_DAMAGE_PERCENT,
    affinity_damage, guarded_damage,
};
use game_contracts::{DropTableId, Enemy, EnemyId, EntityId};

const P: EntityId = EntityId(1);
const E: EntityId = EntityId(2);

fn weak(d: u32) -> u32 {
    (d * WEAK_DAMAGE_PERCENT / 100).max(1)
}

fn resisted(d: u32) -> u32 {
    (d * RESISTANT_DAMAGE_PERCENT / 100).max(1)
}

#[test]
fn affinity_damage_scales_and_never_drops_below_one() {
    assert_eq!(affinity_damage(10, None), 10);
    assert_eq!(affinity_damage(10, Some(Affinity::Weak)), weak(10));
    assert_eq!(affinity_damage(10, Some(Affinity::Resistant)), resisted(10));
    assert_eq!(affinity_damage(1, Some(Affinity::Resistant)), 1);
    assert_eq!(affinity_damage(u32::MAX, Some(Affinity::Weak)), u32::MAX, "saturating");
}

#[test]
fn a_weak_hit_is_announced_and_scaled_after_the_crit_before_the_guard() {
    // 12 - 2 = 10, crit 20, weak 30 (with 150%), guarded 15.
    let p = fighter(1, &stats(100, 12, 0, 9, 10_000)).with_element(Element::Fire);
    let e = fighter(2, &stats(100, 0, 2, 1, 0)).with_affinity(Element::Fire, Affinity::Weak);
    let mut f = duel(p, e, 0);
    f.enemies[0].guarding = true;
    f.play_round(&[Order::new(P, Action::Attack { target: Some(E) })]).unwrap();
    let amount = guarded_damage(weak(20));
    assert_eq!(
        f.events[..2],
        [
            CombatEvent::AffinityHit { attacker: P, target: E, element: Element::Fire, affinity: Affinity::Weak },
            CombatEvent::Damage { attacker: P, target: E, amount, crit: true },
        ]
    );
}

#[test]
fn resistances_reduce_and_other_elements_are_neutral() {
    let e = fighter(2, &stats(100, 0, 0, 1, 0))
        .with_affinity(Element::Ice, Affinity::Resistant)
        .with_affinity(Element::Fire, Affinity::Weak);
    // Ice against the ice resistance.
    let mut f = duel(fighter(1, &stats(100, 10, 0, 9, 0)).with_element(Element::Ice), e.clone(), 0);
    f.play_round(&[]).unwrap();
    assert!(matches!(f.events[0], CombatEvent::AffinityHit { affinity: Affinity::Resistant, .. }));
    assert_eq!(f.events[1], CombatEvent::Damage { attacker: P, target: E, amount: resisted(10), crit: false });
    // Lightning: neutral, no announcement.
    let mut f = duel(fighter(1, &stats(100, 10, 0, 9, 0)).with_element(Element::Lightning), e, 0);
    f.play_round(&[]).unwrap();
    assert_eq!(f.events[0], CombatEvent::Damage { attacker: P, target: E, amount: 10, crit: false });
}

#[test]
fn hitting_skills_use_the_attackers_element() {
    // Sweep (fire) over a fire-weak and a fire-resistant enemy.
    let p = fighter(1, &stats(100, 11, 0, 9, 0)).with_element(Element::Fire).with_skill(Skill::Sweep);
    let enemies = vec![
        fighter(21, &stats(100, 0, 1, 1, 0)).with_affinity(Element::Fire, Affinity::Weak),
        fighter(22, &stats(100, 0, 1, 1, 0)).with_affinity(Element::Fire, Affinity::Resistant),
    ];
    let mut f = Fight::new(vec![p], enemies, rng(0));
    f.play_round(&[Order::new(P, Action::UseSkill { skill: Skill::Sweep, target: None })]).unwrap();
    let sweep = game_combat::skill_damage(Skill::Sweep, 11, 1, false);
    let hits: Vec<u32> = f
        .events
        .iter()
        .filter_map(|e| match e {
            CombatEvent::Damage { attacker: P, amount, .. } => Some(*amount),
            _ => None,
        })
        .collect();
    assert_eq!(hits, vec![weak(sweep), resisted(sweep)]);
}

#[test]
fn crits_and_weak_hits_jolt_the_survivor_until_the_end_of_its_turn() {
    // P's fire crit on the fire-weak E: 12 - 2 = 10, crit 20, weak 30.
    let p = wild_fighter(1, &stats(100, 12, 0, 9, 10_000)).with_element(Element::Fire);
    let e = wild_fighter(2, &stats(100, 1, 2, 1, 0)).with_affinity(Element::Fire, Affinity::Weak);
    // P is faster: E takes its turn jolted, and the jolt is cleared at its end.
    let mut f = duel(p.clone(), e.clone(), 0);
    f.play_round(&[]).unwrap();
    assert_eq!(f.enemies[0].jolted, 0, "cleared at the end of E's turn");
    // E is faster: the jolt waits for E's next turn.
    let mut e = e;
    e.stats.speed = 20;
    let mut f = duel(p, e, 0);
    f.play_round(&[]).unwrap();
    assert_eq!(f.enemies[0].jolted, weak(20));
    assert_eq!(f.players[0].jolted, 0, "E did not crit");
}

#[test]
fn only_crits_and_weaknesses_jolt_and_only_survivors() {
    // E (faster) defends, then P hits it. A crit jolts whatever the
    // affinity, a weakness jolts without a crit; a plain or resisted hit does not.
    let mk = |crit: i64, affinity: Option<Affinity>, hp: u32| {
        let p = wild_fighter(1, &stats(100, 10, 0, 1, crit)).with_element(Element::Ice);
        let mut e = wild_fighter(2, &stats(hp, 0, 0, 20, 0));
        if let Some(a) = affinity {
            e = e.with_affinity(Element::Ice, a);
        }
        let mut f = duel(p, e, 0);
        f.play_round(&[Order::new(E, Action::Defend)]).unwrap();
        f.enemies[0].jolted
    };
    assert_eq!(mk(0, None, 100), 0, "plain hit");
    assert_eq!(mk(0, Some(Affinity::Resistant), 100), 0, "resisted plain hit");
    assert_eq!(mk(10_000, Some(Affinity::Resistant), 100), guarded_damage(resisted(20)), "resisted crit");
    assert_eq!(mk(0, Some(Affinity::Weak), 100), guarded_damage(weak(10)), "weakness");
    assert_eq!(mk(10_000, None, 5), 0, "a defeated fighter is not jolted");
}

#[test]
fn levels_come_from_the_contract_and_start_at_one() {
    let wolf = Enemy {
        id: EnemyId::new("wolf").unwrap(),
        name: "Grey Wolf".into(),
        level: 4,
        stats: stats(22, 6, 1, 14, 500),
        xp: 12,
        drops: DropTableId::new("wolf_loot").unwrap(),
    };
    assert_eq!(game_combat::Fighter::from_enemy(EntityId(7), &wolf).level, 4);
    assert_eq!(fighter(1, &stats(10, 1, 0, 1, 0)).level, 1);
}

#[test]
#[should_panic(expected = "levels start at 1")]
fn level_zero_is_refused() {
    let _ = fighter(1, &stats(10, 1, 0, 1, 0)).with_level(0);
}
