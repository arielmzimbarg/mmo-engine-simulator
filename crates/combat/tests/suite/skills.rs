//! The skills, one at a time, and their cooldowns. Numbers come from the
//! placeholder constants, so tuning them does not break these tests.

use crate::common::{duel, fighter, rng, stats};
use game_combat::{
    Action, Affliction, Ailment, CombatEvent, Fight, Fighter, MEND_HEAL_PERCENT, Order, Reach, Rejection, RoundError,
    SHIELD_BASH_DIVISOR, SHIELD_BASH_STUN_CHANCE, SHIELD_BASH_STUN_TURNS, Skill, LULLABY_SLEEP_CHANCE,
    LULLABY_SLEEP_TURNS, VENOM_STRIKE_POISON_CHANCE, VENOM_STRIKE_POISON_PERCENT, VENOM_STRIKE_POISON_TURNS,
    infliction_chance, mend_amount, skill_damage, venom_strike_poison,
};
use game_contracts::EntityId;
use game_core::Fixed;

const P: EntityId = EntityId(1);
const Q: EntityId = EntityId(3);
const E: EntityId = EntityId(2);

fn skill(actor: EntityId, skill: Skill, target: Option<EntityId>) -> Order {
    Order::new(actor, Action::UseSkill { skill, target })
}

fn dmg(attacker: EntityId, target: EntityId, amount: u32) -> CombatEvent {
    CombatEvent::Damage { attacker, target, amount, crit: false }
}

/// Would a roll at `chance` against resistance 0 land with this next draw?
fn lands(rng: &mut game_core::Rng, chance: Fixed) -> bool {
    (rng.below(10_000) as i64) < infliction_chance(chance, Fixed::ZERO).raw()
}

// --- The table --------------------------------------------------------------

#[test]
fn every_skill_has_a_reach_and_a_cooldown() {
    assert_eq!(Skill::ALL.len(), 8);
    let reach: Vec<Reach> = Skill::ALL.iter().map(|s| s.reach()).collect();
    assert_eq!(
        reach,
        vec![
            Reach::OneOpponent,
            Reach::AllOpponents,
            Reach::OneOpponent,
            Reach::OneOpponent,
            Reach::AllOpponents,
            Reach::OneAlly,
            Reach::OneAlly,
            Reach::OneOpponent,
        ]
    );
    let hits: Vec<bool> = Skill::ALL.iter().map(|s| s.hits()).collect();
    assert_eq!(hits, vec![true, true, true, true, false, false, false, false]);
    assert!(Skill::ALL.iter().all(|s| s.cooldown() >= 1));
}

#[test]
fn new_skill_damage_and_effects() {
    // base 7
    assert_eq!(skill_damage(Skill::VenomStrike, 10, 3, false), 7);
    assert_eq!(skill_damage(Skill::VenomStrike, 10, 3, true), 14);
    assert_eq!(skill_damage(Skill::ShieldBash, 10, 3, false), (7 / SHIELD_BASH_DIVISOR).max(1));
    assert_eq!(skill_damage(Skill::ShieldBash, 1, 3, false), 1, "never below 1");
    // poison per turn: a share of the striker's attack, at least 1
    assert_eq!(venom_strike_poison(40).power, (40 * VENOM_STRIKE_POISON_PERCENT / 100).max(1));
    assert_eq!(venom_strike_poison(0).power, 1);
    assert_eq!(venom_strike_poison(u32::MAX).power, (u64::from(u32::MAX) * 25 / 100) as u32, "no overflow");
    // mend: a share of the target's max hp, at least 1
    assert_eq!(mend_amount(200), (200 * MEND_HEAL_PERCENT / 100).max(1));
    assert_eq!(mend_amount(1), 1);
}

#[test]
#[should_panic(expected = "does not hit")]
fn skills_that_do_not_hit_have_no_damage() {
    skill_damage(Skill::Lullaby, 10, 3, false);
}

// --- Cooldowns --------------------------------------------------------------

/// P knows `s`, is fast and sturdy; E is slow, immune to every ailment, and
/// has a lot of hp. Q is a second player, for ally skills.
fn training(s: Skill) -> Fight {
    let mut e = fighter(2, &stats(1_000_000, 0, 0, 1, 0));
    for a in [Ailment::Poison, Ailment::Stun, Ailment::Sleep] {
        e = e.with_resistance(a, Fixed::ONE);
    }
    let p = fighter(1, &stats(1_000, 1, 0, 9, 0)).with_skill(s);
    Fight::new(vec![p, fighter(3, &stats(1_000, 1, 0, 8, 0))], vec![e], rng(0))
}

#[test]
fn every_skill_is_refused_until_its_cooldown_is_over_and_accepted_that_round() {
    for s in Skill::ALL {
        let mut f = training(s);
        let order = skill(P, s, None);
        f.play_round(std::slice::from_ref(&order)).unwrap();
        let ready_round = 1 + s.cooldown();
        assert_eq!(f.players[0].skills[&s], ready_round, "{s:?}");
        // Every round before `ready_round`: refused, and nothing changes.
        while f.round + 1 < ready_round {
            let reason = Rejection::SkillNotReady { ready_round };
            assert_eq!(f.check(&order), Err(reason), "{s:?} in round {}", f.round + 1);
            let before = f.clone();
            let got = f.play_round(std::slice::from_ref(&order));
            assert_eq!(got, Err(RoundError::BadOrder { index: 0, reason }));
            assert_eq!(f, before);
            f.play_round(&[]).unwrap();
        }
        // Round `ready_round` itself: accepted, and used again.
        assert_eq!(f.round + 1, ready_round, "{s:?}");
        assert_eq!(f.check(&order), Ok(()), "{s:?} in round {ready_round}");
        let mark = f.events.len();
        f.play_round(&[order]).unwrap();
        assert!(f.events[mark..].contains(&CombatEvent::SkillUsed { user: P, skill: s }), "{s:?}");
        assert_eq!(f.players[0].skills[&s], ready_round + s.cooldown(), "{s:?}");
    }
}

#[test]
fn the_cooldown_boundary_through_check() {
    // Whatever the round, a skill whose ready round is the next round is
    // accepted, and one whose ready round is the round after is refused.
    for s in Skill::ALL {
        let mut f = training(s);
        for _ in 0..6 {
            let next = f.round + 1;
            let order = skill(P, s, None);
            f.players[0].skills.insert(s, next);
            assert_eq!(f.check(&order), Ok(()), "{s:?}: ready in round {next}, playing round {next}");
            f.players[0].skills.insert(s, next + 1);
            assert_eq!(
                f.check(&order),
                Err(Rejection::SkillNotReady { ready_round: next + 1 }),
                "{s:?}: ready in round {}, playing round {next}",
                next + 1
            );
            f.players[0].skills.insert(s, 0);
            assert_eq!(f.check(&order), Ok(()), "{s:?}: never used");
            f.play_round(&[]).unwrap();
        }
    }
}

#[test]
fn two_skills_cool_down_independently() {
    let mut f = training(Skill::PowerStrike);
    f.players[0].skills.insert(Skill::Mend, 0);
    f.play_round(&[skill(P, Skill::PowerStrike, None)]).unwrap();
    assert_eq!(f.check(&skill(P, Skill::Mend, None)), Ok(()), "Mend is unaffected by PowerStrike's cooldown");
}

// --- Each skill ---------------------------------------------------------------

#[test]
fn venom_strike_hits_then_may_poison_with_one_more_draw() {
    let (mut poisoned, mut not) = (0, 0);
    for seed in 0..300 {
        let p = fighter(1, &stats(100, 8, 0, 9, 0)).with_skill(Skill::VenomStrike);
        let mut f = duel(p, fighter(2, &stats(100, 0, 0, 1, 0)), seed);
        let mut expect = f.rng.clone();
        expect.below(10_000); // crit
        let landed = lands(&mut expect, VENOM_STRIKE_POISON_CHANCE);
        f.play_round(&[skill(P, Skill::VenomStrike, Some(E))]).unwrap();
        let turns = VENOM_STRIKE_POISON_TURNS;
        let roll = if landed {
            CombatEvent::AilmentApplied { source: P, target: E, ailment: Ailment::Poison, turns }
        } else {
            CombatEvent::AilmentResisted { source: P, target: E, ailment: Ailment::Poison }
        };
        assert_eq!(
            f.events[..3],
            [CombatEvent::SkillUsed { user: P, skill: Skill::VenomStrike }, dmg(P, E, 8), roll],
            "seed {seed}"
        );
        if landed {
            let want = Affliction { turns: VENOM_STRIKE_POISON_TURNS, power: venom_strike_poison(8).power, source: P };
            // E already took one tick in its turn.
            let got = &f.enemies[0].ailments[&Ailment::Poison];
            assert_eq!((got.turns + 1, got.power, got.source), (want.turns, want.power, want.source));
            poisoned += 1;
        } else {
            not += 1;
        }
    }
    assert!(poisoned > 50 && not > 50, "poisoned {poisoned}, not {not}");
}

#[test]
fn a_strike_that_kills_makes_no_ailment_roll() {
    for s in [Skill::VenomStrike, Skill::ShieldBash] {
        for seed in 0..20 {
            let p = fighter(1, &stats(100, 50, 0, 9, 0)).with_skill(s);
            let mut f = duel(p, fighter(2, &stats(1, 0, 0, 1, 0)), seed);
            let mut expect = f.rng.clone();
            expect.below(10_000); // crit only
            f.play_round(&[skill(P, s, None)]).unwrap();
            assert_eq!(f.rng, expect, "{s:?} seed {seed}: no ailment draw after a kill");
            assert!(!f.events.iter().any(|e| matches!(
                e,
                CombatEvent::AilmentApplied { .. } | CombatEvent::AilmentResisted { .. }
            )));
        }
    }
}

#[test]
fn shield_bash_hits_softer_then_may_stun() {
    let (mut stunned, mut not) = (0, 0);
    for seed in 0..300 {
        let p = fighter(1, &stats(100, 10, 0, 9, 0)).with_skill(Skill::ShieldBash);
        let mut f = duel(p, fighter(2, &stats(100, 5, 3, 1, 0)), seed);
        let mut expect = f.rng.clone();
        expect.below(10_000); // crit
        let landed = lands(&mut expect, SHIELD_BASH_STUN_CHANCE);
        f.play_round(&[skill(P, Skill::ShieldBash, None)]).unwrap();
        let bash = (7 / SHIELD_BASH_DIVISOR).max(1);
        assert_eq!(f.events[1], dmg(P, E, bash), "seed {seed}");
        if landed {
            assert_eq!(
                f.events[2..4],
                [
                    CombatEvent::AilmentApplied {
                        source: P,
                        target: E,
                        ailment: Ailment::Stun,
                        turns: SHIELD_BASH_STUN_TURNS,
                    },
                    CombatEvent::TurnLost { entity: E },
                ],
                "seed {seed}"
            );
            stunned += 1;
        } else {
            assert_eq!(f.events[3], dmg(E, P, 5), "seed {seed}: not stunned, it strikes back");
            not += 1;
        }
    }
    assert!(stunned > 50 && not > 50, "stunned {stunned}, not {not}");
}

#[test]
fn lullaby_rolls_once_per_opponent_in_roster_order_and_deals_no_damage() {
    let mut slept = 0;
    for seed in 0..200 {
        let p = fighter(1, &stats(100, 10, 0, 9, 0)).with_skill(Skill::Lullaby);
        let enemies = vec![
            fighter(21, &stats(50, 1, 0, 3, 0)),
            fighter(22, &stats(50, 1, 0, 2, 0)).with_resistance(Ailment::Sleep, Fixed::ONE),
            fighter(23, &stats(50, 1, 0, 1, 0)),
        ];
        let mut f = Fight::new(vec![p], enemies, rng(seed));
        let mut expect = f.rng.clone();
        let rolls = [
            lands(&mut expect, LULLABY_SLEEP_CHANCE),
            { expect.below(10_000); false }, // immune: the draw is made, it never lands
            lands(&mut expect, LULLABY_SLEEP_CHANCE),
        ];
        f.play_round(&[skill(P, Skill::Lullaby, None)]).unwrap();
        let mut want = vec![CombatEvent::SkillUsed { user: P, skill: Skill::Lullaby }];
        for (n, landed) in rolls.iter().enumerate() {
            let target = EntityId(21 + n as u64);
            want.push(if *landed {
                CombatEvent::AilmentApplied { source: P, target, ailment: Ailment::Sleep, turns: LULLABY_SLEEP_TURNS }
            } else {
                CombatEvent::AilmentResisted { source: P, target, ailment: Ailment::Sleep }
            });
        }
        assert_eq!(f.events[..4], want[..], "seed {seed}");
        assert_eq!(f.enemies.iter().map(|e| e.hp).sum::<u32>(), 150, "no damage");
        // Each sleeper loses its turn this round.
        for (n, landed) in rolls.iter().enumerate() {
            let lost = f.events.contains(&CombatEvent::TurnLost { entity: EntityId(21 + n as u64) });
            assert_eq!(lost, *landed, "seed {seed}, enemy {}", 21 + n);
        }
        slept += rolls.iter().filter(|x| **x).count();
    }
    assert!(slept > 50, "slept {slept}");
}

#[test]
fn purify_ends_every_ailment_of_an_ally_in_order() {
    let p = fighter(1, &stats(100, 0, 0, 9, 0)).with_skill(Skill::Purify);
    let q = fighter(3, &stats(100, 0, 0, 8, 0));
    let mut f = Fight::new(vec![p, q], vec![fighter(2, &stats(100, 0, 0, 1, 0))], rng(0));
    for a in [Ailment::Silence, Ailment::Sleep, Ailment::Poison, Ailment::Stun] {
        f.players[1].ailments.insert(a, Affliction { turns: 5, power: 1, source: E });
    }
    f.play_round(&[skill(P, Skill::Purify, Some(Q))]).unwrap();
    assert_eq!(
        f.events[..5],
        [
            CombatEvent::SkillUsed { user: P, skill: Skill::Purify },
            CombatEvent::AilmentEnded { entity: Q, ailment: Ailment::Poison },
            CombatEvent::AilmentEnded { entity: Q, ailment: Ailment::Stun },
            CombatEvent::AilmentEnded { entity: Q, ailment: Ailment::Sleep },
            CombatEvent::AilmentEnded { entity: Q, ailment: Ailment::Silence },
        ]
    );
    // Q, cured before its turn, acts normally.
    assert_eq!(f.events[5], dmg(Q, E, 1));
}

#[test]
fn purify_without_a_target_or_on_a_fallen_ally_purifies_the_user() {
    let p = fighter(1, &stats(100, 0, 0, 9, 0)).with_skill(Skill::Purify);
    let mut q = fighter(3, &stats(100, 0, 0, 8, 0));
    q.hp = 1;
    let e = fighter(2, &stats(100, 5, 0, 10, 0));
    for target in [None, Some(Q)] {
        let mut f = Fight::new(vec![p.clone(), q.clone()], vec![e.clone()], rng(0));
        f.players[0].ailments.insert(Ailment::Poison, Affliction { turns: 5, power: 1, source: E });
        // E (fastest) finishes Q first; then P purifies.
        let orders = [Order::new(E, Action::Attack { target: Some(Q) }), skill(P, Skill::Purify, target)];
        f.play_round(&orders).unwrap();
        assert!(f.players[1].is_defeated());
        assert!(f.events.contains(&CombatEvent::AilmentEnded { entity: P, ailment: Ailment::Poison }), "{target:?}");
        assert!(!f.players[0].has(Ailment::Poison));
    }
}

#[test]
fn mend_heals_a_share_of_max_hp_capped() {
    let p = fighter(1, &stats(100, 0, 0, 9, 0)).with_skill(Skill::Mend);
    let mut q = fighter(3, &stats(200, 0, 0, 8, 0));
    q.hp = 10;
    let mut f = Fight::new(vec![p, q], vec![fighter(2, &stats(100, 0, 0, 1, 0))], rng(0));
    let calm = Order::new(E, Action::Defend); // the enemy hurts nobody
    f.play_round(&[skill(P, Skill::Mend, Some(Q)), calm.clone()]).unwrap();
    let amount = mend_amount(200);
    assert_eq!(f.events[1], CombatEvent::Healed { healer: P, target: Q, amount });
    assert_eq!(f.players[1].hp, 10 + amount);
    // Capped: P at 95/100 mends itself (no target): restores 5, not mend_amount(100).
    while f.players[0].skills[&Skill::Mend] > f.round + 1 {
        f.play_round(&[Order::new(P, Action::Defend), Order::new(Q, Action::Defend), calm.clone()]).unwrap();
    }
    f.players[0].hp = 95;
    assert!(mend_amount(100) > 5);
    let mark = f.events.len();
    f.play_round(&[skill(P, Skill::Mend, None), calm]).unwrap();
    assert_eq!(f.events[mark + 1], CombatEvent::Healed { healer: P, target: P, amount: 5 });
    assert_eq!(f.players[0].hp, 100);
}

#[test]
fn skill_targets_must_be_on_the_right_side() {
    let all = |f: Fighter| Skill::ALL.iter().fold(f, |f, s| f.with_skill(*s));
    let p = all(fighter(1, &stats(100, 0, 0, 9, 0)));
    let f = Fight::new(vec![p, fighter(3, &stats(100, 0, 0, 8, 0))], vec![fighter(2, &stats(100, 0, 0, 1, 0))], rng(0));
    for s in Skill::ALL {
        let (good, bad) = match s.reach() {
            Reach::OneOpponent => (Some(E), Some(Q)),
            Reach::OneAlly => (Some(Q), Some(E)),
            Reach::AllOpponents => (None, Some(E)),
        };
        assert_eq!(f.check(&skill(P, s, good)), Ok(()), "{s:?}");
        let want = if s.reach() == Reach::AllOpponents { Rejection::SkillTakesNoTarget } else { Rejection::WrongSide };
        assert_eq!(f.check(&skill(P, s, bad)), Err(want), "{s:?}");
        if s.reach() != Reach::AllOpponents {
            assert_eq!(f.check(&skill(P, s, Some(EntityId(77)))), Err(Rejection::UnknownTarget), "{s:?}");
        }
    }
}

#[test]
fn the_silence_skill_rolls_once_and_deals_no_damage() {
    use game_combat::{SILENCE_CHANCE, SILENCE_TURNS};
    let (mut silenced, mut not) = (0, 0);
    for seed in 0..300 {
        let p = fighter(1, &stats(100, 8, 0, 9, 0)).with_skill(Skill::Silence);
        let mut f = duel(p, fighter(2, &stats(100, 0, 0, 1, 0)), seed);
        let mut expect = f.rng.clone();
        let landed = lands(&mut expect, SILENCE_CHANCE);
        f.play_round(&[skill(P, Skill::Silence, None)]).unwrap();
        let roll = if landed {
            CombatEvent::AilmentApplied { source: P, target: E, ailment: Ailment::Silence, turns: SILENCE_TURNS }
        } else {
            CombatEvent::AilmentResisted { source: P, target: E, ailment: Ailment::Silence }
        };
        assert_eq!(f.events[..2], [CombatEvent::SkillUsed { user: P, skill: Skill::Silence }, roll], "seed {seed}");
        assert_eq!(f.enemies[0].hp, 100, "no damage");
        if landed { silenced += 1 } else { not += 1 }
    }
    assert!(silenced > 50 && not > 50, "silenced {silenced}, not {not}");
}
