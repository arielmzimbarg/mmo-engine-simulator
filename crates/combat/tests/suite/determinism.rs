//! Determinism: same seed => same fight, bit for bit; snapshots resume exactly.

use crate::common::{
    ai_fight, ailment_fight, play_out, random_orders, rich_orders, stats, team_fight, wild_fighter,
};
use game_combat::{Action, CombatEvent, Fight, Fighter, Outcome, Side, Skill, run_fight};
use game_contracts::EntityId;
use game_core::canon::{from_bytes, schema_hash, to_bytes};
use game_core::hash::Checksum;
use game_core::{Rng, StreamId, Streams};

/// The pinned 1v1 fighters, `Wild`: the first version's behaviour.
fn sides() -> (Fighter, Fighter) {
    (wild_fighter(1, &stats(60, 9, 3, 4, 2_000)), wild_fighter(2, &stats(70, 8, 2, 4, 3_500)))
}

fn duel_from_seed(seed: u64) -> Fight {
    let (a, b) = sides();
    Fight::from_seed(seed, vec![a], vec![b])
}

#[test]
fn same_seed_same_fight() {
    for seed in [0, 1, 42, u64::MAX] {
        let mut x = duel_from_seed(seed);
        let mut y = duel_from_seed(seed);
        x.run();
        y.run();
        assert_eq!(x, y);
        assert_eq!(Checksum::of(&x), Checksum::of(&y));
    }
}

#[test]
fn same_seed_and_orders_same_team_fight() {
    for seed in [0, 1, 42, u64::MAX] {
        let mut x = team_fight(seed);
        let mut y = team_fight(seed);
        play_out(&mut x, &mut Rng::from_state(seed));
        play_out(&mut y, &mut Rng::from_state(seed));
        assert_eq!(x, y);
        assert_eq!(Checksum::of(&x), Checksum::of(&y));
    }
}

#[test]
fn different_seeds_give_different_fights() {
    let mut duels = std::collections::BTreeSet::new();
    let mut teams = std::collections::BTreeSet::new();
    for seed in 0..20 {
        let mut f = duel_from_seed(seed);
        f.run();
        duels.insert(Checksum::of(&f).0);
        // Same orders driver each time: only the combat stream differs.
        let mut t = team_fight(seed);
        play_out(&mut t, &mut Rng::from_state(7));
        teams.insert(Checksum::of(&t).0);
    }
    assert!(duels.len() > 15, "only {} distinct duels", duels.len());
    assert!(teams.len() > 15, "only {} distinct team fights", teams.len());
}

#[test]
fn from_seed_uses_the_combat_stream() {
    let f = duel_from_seed(9);
    assert_eq!(f.rng, Rng::for_stream(9, StreamId::COMBAT));
    assert_eq!(&f.rng, Streams::new(9).get(StreamId::COMBAT));
}

#[test]
fn snapshot_mid_fight_resumes_identically() {
    let mut f = duel_from_seed(5);
    let mut checks = Vec::new();
    while !f.is_over() {
        let bytes = to_bytes(&f);
        let restored: Fight = from_bytes(&bytes).unwrap();
        assert_eq!(restored, f);
        let mut resumed = restored;
        resumed.run();
        checks.push(Checksum::of(&resumed));
        f.play_round(&[]).unwrap();
    }
    assert!(checks.len() > 3);
    assert!(checks.iter().all(|c| *c == Checksum::of(&f)));
}

#[test]
fn snapshot_mid_team_fight_resumes_identically() {
    // Record the orders of a whole fight, then resume from every round's
    // snapshot with the remaining orders: guards, cooldowns, pouches and
    // fled flags must all survive the round trip.
    let mut f = team_fight(11);
    let mut g = Rng::from_state(3);
    let mut snapshots = Vec::new();
    let mut script = Vec::new();
    while !f.is_over() {
        snapshots.push(to_bytes(&f));
        let orders = random_orders(&f, &mut g);
        f.play_round(&orders).unwrap();
        script.push(orders);
    }
    assert!(script.len() > 3, "fight too short: {} rounds", script.len());
    assert!(script.iter().flatten().count() > 5, "too few orders to mean anything");
    for (n, bytes) in snapshots.iter().enumerate() {
        let mut resumed: Fight = from_bytes(bytes).unwrap();
        for orders in &script[n..] {
            resumed.play_round(orders).unwrap();
        }
        assert_eq!(resumed, f, "resumed from round {n}");
    }
}

#[test]
fn golden_checksum() {
    // Pinned: changes only if the rules, the state layout or the stream change.
    // (Winner, rounds and events are those of the first, 1-vs-1-only version.)
    let (a, b) = sides();
    let r = run_fight(vec![a], vec![b], Rng::for_stream(42, StreamId::COMBAT));
    let got = (r.winner, r.rounds, r.events.len(), Checksum::of(&r.fight).to_string());
    assert_eq!(got, (Some(Side::Players), 9, 19, "bbabc3e64e6ae2a7".to_string()));
}

#[test]
fn golden_checksum_team_fight() {
    // Pinned, like `golden_checksum`, for a 3-vs-5 fight with every kind of
    // action and an XP split (no player falls, so no revival).
    //
    // Worked XP example: all five enemies fall, pool 30 + 12 + 12 + 20 + 12 = 86.
    // Player 2 dealt the most damage (56) but fled: it earns nothing. Survivors
    // 1 (55 damage) and 3 (30): bonus 86 * 10 / 100 = 8 to player 1; the other
    // 78 shared evenly, 39 each. So 1 gets 47, 3 gets 39.
    let mut f = team_fight(42);
    play_out(&mut f, &mut Rng::from_state(42));
    let kinds: std::collections::BTreeSet<&str> = f
        .events
        .iter()
        .map(|e| match e {
            CombatEvent::Damage { .. } => "damage",
            CombatEvent::Defeated { .. } => "defeated",
            CombatEvent::Defended { .. } => "defended",
            CombatEvent::ItemUsed { .. } => "item",
            CombatEvent::FleeAttempted { .. } => "flee",
            CombatEvent::SkillUsed { .. } => "skill",
            CombatEvent::XpAwarded { .. } => "xp",
            CombatEvent::Revived { .. } => "revived",
            // No ailments in this fight (see `golden_checksum_ailment_fight`).
            CombatEvent::AilmentApplied { .. }
            | CombatEvent::AilmentResisted { .. }
            | CombatEvent::AilmentEnded { .. }
            | CombatEvent::PoisonDamage { .. }
            | CombatEvent::TurnLost { .. }
            | CombatEvent::Healed { .. }
            | CombatEvent::SkillBlocked { .. }
            | CombatEvent::AffinityHit { .. } => "ailment or mend",
        })
        .collect();
    assert_eq!(kinds.len(), 7, "not every kind of event: {kinds:?}");
    let damage: Vec<(u64, bool)> = f.players.iter().map(|p| (p.damage_dealt, p.fled)).collect();
    assert_eq!(damage, vec![(55, false), (56, true), (30, false)]);
    let xp: Vec<(u64, u64)> = f.xp_earned().into_iter().map(|(id, xp)| (id.0, xp)).collect();
    assert_eq!(xp, vec![(1, 47), (2, 0), (3, 39)]);
    let got = (f.outcome.clone(), f.round, f.events.len(), Checksum::of(&f).to_string());
    assert_eq!(got, (Outcome::Won { side: Side::Players }, 9, 69, "d48339f2680ea547".to_string()));
}

#[test]
fn golden_schema() {
    // Pinned: the state layout. A change here invalidates old snapshots.
    assert_eq!(format!("{:016x}", schema_hash::<Fight>()), "6f11648ce2a8aadf");
}


#[test]
fn snapshot_mid_ailment_fight_resumes_identically() {
    // As `snapshot_mid_team_fight_resumes_identically`, with ailments (turns,
    // power, source), resistances and item effects in the state.
    let mut f = ailment_fight(6);
    let mut g = Rng::from_state(6);
    let (mut snapshots, mut script, mut afflicted) = (Vec::new(), Vec::new(), 0);
    while !f.is_over() {
        snapshots.push(to_bytes(&f));
        afflicted += f.players.iter().chain(&f.enemies).filter(|x| !x.ailments.is_empty()).count();
        let orders = rich_orders(&f, &mut g, true);
        f.play_round(&orders).unwrap();
        script.push(orders);
    }
    assert!(afflicted > 20, "ailments were rarely in the state ({afflicted})");
    for (n, bytes) in snapshots.iter().enumerate() {
        let mut resumed: Fight = from_bytes(bytes).unwrap();
        for orders in &script[n..] {
            resumed.play_round(orders).unwrap();
        }
        assert_eq!(resumed, f, "resumed from round {n}");
    }
}

#[test]
fn golden_checksum_ailment_fight() {
    // Pinned: a 3-vs-5 fight where both sides use every skill and item.
    let mut f = ailment_fight(8);
    let mut g = Rng::from_state(8);
    while !f.is_over() {
        let orders = rich_orders(&f, &mut g, true);
        f.play_round(&orders).unwrap();
    }
    // Every kind of event but `Revived` (the default policy keeps the fallen
    // down): 13 of the 14 kinds.
    let mut kinds: Vec<std::mem::Discriminant<CombatEvent>> = Vec::new();
    for e in &f.events {
        if !kinds.contains(&std::mem::discriminant(e)) {
            kinds.push(std::mem::discriminant(e));
        }
    }
    assert_eq!(kinds.len(), 13);
    assert!(!f.events.iter().any(|e| matches!(e, CombatEvent::Revived { .. })));
    let got = (f.outcome.clone(), f.round, f.events.len(), Checksum::of(&f).to_string());
    assert_eq!(got, (Outcome::Fled { side: Side::Enemies }, 36, 178, "86953b8a9c8bc173".to_string()));
    // The enemies fled after losses: the survivors share the xp of those that fell.
    let pool: u64 = f.enemies.iter().filter(|e| e.is_defeated()).map(|e| u64::from(e.xp)).sum();
    assert!(pool > 0);
    assert_eq!(f.xp_earned().values().sum::<u64>(), pool);
}




#[test]
fn golden_checksum_ai_fight() {
    // Pinned: an AI-only fight (no orders): an auto-battling party against one
    // enemy of each level. In round 7 the Hard caster (101) tries to silence
    // the player healer (2), who at 9/90 hp was about to mend itself.
    let mut f = ai_fight(0);
    while f.round < 6 {
        f.play_round(&[]).unwrap();
    }
    assert_eq!(f.decide(EntityId(2)), Some(Action::UseSkill { skill: Skill::Mend, target: Some(EntityId(2)) }));
    let mark = f.events.len();
    f.play_round(&[]).unwrap();
    let round7 = &f.events[mark..];
    let k = round7.iter().position(|e| *e == CombatEvent::SkillUsed { user: EntityId(101), skill: Skill::Silence });
    let k = k.expect("the Hard caster silences in round 7");
    assert!(matches!(
        round7[k + 1],
        CombatEvent::AilmentApplied { target: EntityId(2), .. }
            | CombatEvent::AilmentResisted { target: EntityId(2), .. }
    ));
    f.run();
    let got = (f.outcome.clone(), f.round, f.events.len(), Checksum::of(&f).to_string());
    assert_eq!(got, (Outcome::Won { side: Side::Players }, 16, 152, "748ff259c1b3ff9f".to_string()));
}
