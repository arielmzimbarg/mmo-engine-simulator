//! Experience and revival at the end of a fight: the split on its own
//! (`split_xp`), then in whole fights (who earns, who does not, revival).
//!
//! Expected shares are computed from `TOP_DAMAGE_BONUS_PERCENT` and
//! `REVIVE_HP`, so tuning them does not break these tests.

use crate::common::{fighter, rng, stats};
use game_combat::{
    Action, CombatEvent, DefeatedPlayers, Fight, Fighter, MAX_ROUNDS, Order, Outcome, REVIVE_HP, Side,
    TOP_DAMAGE_BONUS_PERCENT, even_split, run_fight, split_xp,
};
use game_contracts::{DropTableId, Enemy, EnemyId, EntityId};
use game_core::Rng;

/// The top-damage bonus out of `pool`.
fn bonus(pool: u64) -> u64 {
    pool * TOP_DAMAGE_BONUS_PERCENT / 100
}

// --- The split -------------------------------------------------------------

#[test]
#[allow(clippy::assertions_on_constants)] // on purpose: a tuning check, failing only this test
fn the_bonus_is_small() {
    // "Mostly even": a tuning above a quarter of the pool is a design change.
    assert!((1..=25).contains(&TOP_DAMAGE_BONUS_PERCENT), "TOP_DAMAGE_BONUS_PERCENT = {TOP_DAMAGE_BONUS_PERCENT}");
}

#[test]
fn even_split_loses_nothing_and_puts_larger_shares_first() {
    assert_eq!(even_split(10, 3), vec![4, 3, 3]);
    assert_eq!(even_split(11, 3), vec![4, 4, 3]);
    assert_eq!(even_split(2, 3), vec![1, 1, 0]);
    assert_eq!(even_split(9, 1), vec![9]);
    assert_eq!(even_split(0, 2), vec![0, 0]);
    assert_eq!(even_split(5, 0), Vec::<u64>::new());
}

#[test]
fn top_damage_dealer_gets_a_small_bonus_on_top_of_an_even_share() {
    // Pool 100; with the placeholder 10%: bonus 10, the other 90 split 30/30/30,
    // so the top damage dealer (index 1) gets 40, the others 30.
    let b = bonus(100);
    let even = even_split(100 - b, 3);
    assert_eq!(split_xp(100, &[20, 75, 0]), vec![even[0], even[1] + b, even[2]]);
    if TOP_DAMAGE_BONUS_PERCENT == 10 {
        assert_eq!(split_xp(100, &[20, 75, 0]), vec![30, 40, 30]);
    }
}

#[test]
fn a_healer_who_dealt_no_damage_still_gets_the_even_share() {
    // Index 2 is the healer: 0 damage, but the same base share as everyone.
    let shares = split_xp(300, &[120, 80, 0]);
    let base = (300 - bonus(300)) / 3;
    assert_eq!(shares[2], base);
    assert_eq!(shares[1], base, "second-best damage earns no more than the healer");
    assert_eq!(shares[0], base + bonus(300));
}

#[test]
fn tied_top_damage_dealers_share_the_bonus() {
    // Pool 200: bonus shared by indices 0 and 2.
    let (b, rest) = (bonus(200), 200 - bonus(200));
    let even = even_split(rest, 3);
    let halves = even_split(b, 2);
    assert_eq!(split_xp(200, &[50, 10, 50]), vec![even[0] + halves[0], even[1], even[2] + halves[1]]);
}

#[test]
fn no_damage_at_all_means_no_bonus() {
    assert_eq!(split_xp(90, &[0, 0, 0]), vec![30, 30, 30]);
    assert_eq!(split_xp(10, &[0, 0, 0]), vec![4, 3, 3]);
}

#[test]
fn one_survivor_takes_the_whole_pool() {
    assert_eq!(split_xp(77, &[5]), vec![77]);
    assert_eq!(split_xp(77, &[0]), vec![77]);
}

#[test]
fn no_survivors_no_shares() {
    assert_eq!(split_xp(100, &[]), Vec::<u64>::new());
}

#[test]
fn shares_always_add_up_to_the_pool() {
    let mut g = Rng::from_state(31);
    for _ in 0..5_000 {
        let n = 1 + g.below(3) as usize;
        let damage: Vec<u64> = (0..n).map(|_| g.below(4) * g.below(50)).collect();
        let pool = g.below(1_000);
        let shares = split_xp(pool, &damage);
        assert_eq!(shares.len(), n);
        assert_eq!(shares.iter().sum::<u64>(), pool, "pool {pool}, damage {damage:?}");
        // Mostly even: nobody is more than the bonus (+1 for rounding) above anyone else.
        let (lo, hi) = (shares.iter().min().unwrap(), shares.iter().max().unwrap());
        assert!(hi - lo <= bonus(pool) + 1, "pool {pool}, damage {damage:?}: {shares:?}");
    }
    // 5 enemies at the most xp a contract allows: no overflow.
    let pool = 5 * u64::from(u32::MAX);
    assert_eq!(split_xp(pool, &[1, 2, 3]).iter().sum::<u64>(), pool);
}

// --- In a fight ------------------------------------------------------------

/// Player 1 hits hard and fast; player 2 is a healer (attack 0 still deals 1);
/// player 3 is fragile. Enemies grant 10 / 20 / 40 xp.
fn party(policy: DefeatedPlayers) -> Fight {
    let players = vec![
        fighter(1, &stats(200, 30, 5, 9, 0)),
        fighter(2, &stats(200, 0, 5, 8, 0)),
        fighter(3, &stats(1, 5, 0, 7, 0)),
    ];
    let enemies = vec![
        fighter(101, &stats(30, 3, 0, 5, 0)).with_xp(10),
        fighter(102, &stats(30, 3, 0, 4, 0)).with_xp(20),
        fighter(103, &stats(30, 3, 0, 3, 0)).with_xp(40),
    ];
    Fight::new(players, enemies, rng(0)).with_defeated_players(policy)
}

/// Orders for round 1 of [`party`]: player 1 (speed 9) one-shots enemy 101
/// before it acts; enemy 102 finishes the fragile player 3.
fn kill_player_3() -> Vec<Order> {
    vec![
        Order::new(EntityId(102), Action::Attack { target: Some(EntityId(3)) }),
        Order::new(EntityId(1), Action::Attack { target: Some(EntityId(101)) }),
    ]
}

#[test]
fn survivors_share_the_xp_of_every_defeated_enemy_and_the_dead_get_none() {
    let mut f = party(DefeatedPlayers::StayDefeated);
    f.play_round(&kill_player_3()).unwrap();
    assert!(f.players[2].is_defeated(), "player 3 fell in round 1");
    f.run();
    assert_eq!(f.outcome, Outcome::Won { side: Side::Players });
    let dealt: Vec<u64> = f.players.iter().map(|p| p.damage_dealt).collect();
    assert!(dealt[0] > dealt[1], "player 1 did the most damage: {dealt:?}");
    // Survivors 1 and 2 share 70; player 1 gets the bonus.
    let pool = 10 + 20 + 40;
    let even = even_split(pool - bonus(pool), 2);
    let xp = f.xp_earned();
    assert_eq!(xp[&EntityId(1)], even[0] + bonus(pool));
    assert_eq!(xp[&EntityId(2)], even[1]);
    assert_eq!(xp[&EntityId(3)], 0, "a defeated player earns nothing");
    assert_eq!(f.players[2].hp, 0, "StayDefeated: still at 0 hp");
    // The events end with the awards, in roster order; no revival.
    let n = f.events.len();
    assert_eq!(
        f.events[n - 2..],
        [
            CombatEvent::XpAwarded { entity: EntityId(1), xp: even[0] + bonus(pool) },
            CombatEvent::XpAwarded { entity: EntityId(2), xp: even[1] },
        ]
    );
    // XP and revival are not contract events.
    assert_eq!(f.game_events().len(), f.events.iter().filter(|e| e.to_game_event().is_some()).count());
    let internal = f.events.iter().filter(|e| e.to_game_event().is_none());
    assert!(internal.clone().all(|e| matches!(e, CombatEvent::XpAwarded { .. })));
    assert_eq!(internal.count(), 2);
}

#[test]
fn revive_brings_defeated_players_back_after_the_split() {
    let mut f = party(DefeatedPlayers::Revive);
    let orders = kill_player_3();
    f.play_round(&orders).unwrap();
    assert_eq!(f.players[2].hp, 0, "no revival before the fight ends");
    f.run();
    assert_eq!(f.players[2].hp, REVIVE_HP);
    assert!(f.players[2].is_active());
    assert_eq!(f.xp_earned()[&EntityId(3)], 0, "revived, but was dead when the xp was shared");
    assert_eq!(f.events.last(), Some(&CombatEvent::Revived { entity: EntityId(3), hp: REVIVE_HP }));
    assert!(f.enemies.iter().all(|e| e.hp == 0), "enemies are never revived");
    // Same fight, same shares as without revival.
    let mut g = party(DefeatedPlayers::StayDefeated);
    g.play_round(&orders).unwrap();
    g.run();
    assert_eq!(f.xp_earned(), g.xp_earned());
    assert_eq!(f.events[..f.events.len() - 1], g.events[..]);
}

#[test]
fn a_lost_fight_earns_nothing_but_revive_still_applies() {
    for policy in [DefeatedPlayers::StayDefeated, DefeatedPlayers::Revive] {
        let players = vec![fighter(1, &stats(5, 1, 0, 1, 0)), fighter(2, &stats(5, 1, 0, 1, 0))];
        // Enemy 101 falls, then the players lose.
        let enemies = vec![
            fighter(101, &stats(1, 1, 0, 9, 0)).with_xp(50),
            fighter(102, &stats(500, 50, 0, 9, 0)).with_xp(50),
        ];
        let r = {
            let mut f = Fight::new(players, enemies, rng(1)).with_defeated_players(policy);
            f.run();
            f.into_result()
        };
        assert_eq!(r.winner, Some(Side::Enemies));
        assert!(r.xp.values().all(|&xp| xp == 0), "{:?}", r.xp);
        let hp: Vec<u32> = r.fight.players.iter().map(|p| p.hp).collect();
        let want = if policy == DefeatedPlayers::Revive { REVIVE_HP } else { 0 };
        assert_eq!(hp, vec![want, want], "{policy:?}");
        assert_eq!(r.fight.outcome, Outcome::Won { side: Side::Enemies }, "revival does not change the outcome");
    }
}

#[test]
fn escaping_earns_nothing() {
    // The only player flees (speed 1000 against 1: nearly always escapes), after
    // an enemy fell: no xp.
    let mut escaped = 0;
    for seed in 0..20 {
        let players = vec![fighter(1, &stats(50, 10, 0, 1_000, 0))];
        let enemies =
            vec![fighter(101, &stats(1, 1, 0, 1, 0)).with_xp(50), fighter(102, &stats(50, 1, 0, 1, 0)).with_xp(50)];
        let mut f = Fight::new(players, enemies, rng(seed));
        f.play_round(&[Order::new(EntityId(1), Action::Attack { target: Some(EntityId(101)) })]).unwrap();
        f.play_round(&[Order::new(EntityId(1), Action::Flee)]).unwrap();
        if f.is_over() {
            assert_eq!(f.outcome, Outcome::Fled { side: Side::Players });
            assert_eq!(f.xp_earned()[&EntityId(1)], 0);
            assert!(!f.events.iter().any(|e| matches!(e, CombatEvent::XpAwarded { .. })));
            escaped += 1;
        }
    }
    assert!(escaped > 15, "only {escaped} escapes");
}

#[test]
fn a_player_who_fled_earns_nothing_while_the_others_win() {
    let mut done = 0;
    for seed in 0..20 {
        // Player 2 flees in round 1; player 1 wins alone.
        let players = vec![fighter(1, &stats(100, 50, 0, 5, 0)), fighter(2, &stats(100, 50, 0, 1_000, 0))];
        let enemies = vec![fighter(101, &stats(100, 1, 0, 1, 0)).with_xp(30)];
        let mut f = Fight::new(players, enemies, rng(seed));
        f.play_round(&[Order::new(EntityId(2), Action::Flee)]).unwrap();
        if !f.players[1].fled {
            continue;
        }
        f.run();
        assert_eq!(f.outcome, Outcome::Won { side: Side::Players });
        assert_eq!(f.xp_earned().into_iter().collect::<Vec<_>>(), vec![(EntityId(1), 30), (EntityId(2), 0)]);
        done += 1;
    }
    assert!(done > 15);
}

#[test]
fn enemies_that_flee_grant_nothing() {
    // Enemy 101 falls, enemy 102 flees: the players earn 101's xp only.
    let mut escaped = 0;
    for seed in 0..20 {
        let players = vec![fighter(1, &stats(100, 50, 0, 5, 0))];
        let enemies = vec![
            fighter(101, &stats(1, 1, 0, 1, 0)).with_xp(30),
            fighter(102, &stats(100, 1, 0, 1_000, 0)).with_xp(500),
        ];
        let mut f = Fight::new(players, enemies, rng(seed));
        let orders = [
            Order::new(EntityId(1), Action::Attack { target: Some(EntityId(101)) }),
            Order::new(EntityId(102), Action::Flee),
        ];
        f.play_round(&orders).unwrap();
        if f.enemies[1].fled {
            assert_eq!(f.outcome, Outcome::Fled { side: Side::Enemies });
            assert_eq!(f.xp_earned()[&EntityId(1)], 30);
            escaped += 1;
        }
    }
    assert!(escaped > 15, "only {escaped} escapes");
}

/// A fight that must end in a draw at the round cap: the player kills enemy
/// 101 (25 xp) in round 1, then neither it nor enemy 102 (99 xp) can finish
/// the other (1 damage a round against 5000 hp).
fn drawn_fight(policy: DefeatedPlayers) -> Fight {
    let players = vec![fighter(1, &stats(5_000, 1, 0, 9, 0)), fighter(2, &stats(1, 1, 0, 8, 0))];
    let enemies = vec![
        fighter(101, &stats(1, 1, 0, 1, 0)).with_xp(25),
        fighter(102, &stats(5_000, 1, 0, 10, 0)).with_xp(99),
    ];
    let mut f = Fight::new(players, enemies, rng(0)).with_defeated_players(policy);
    // Round 1: enemy 102 (fastest) kills player 2; player 1 kills enemy 101.
    let orders = [
        Order::new(EntityId(102), Action::Attack { target: Some(EntityId(2)) }),
        Order::new(EntityId(1), Action::Attack { target: Some(EntityId(101)) }),
    ];
    f.play_round(&orders).unwrap();
    assert!(f.players[1].is_defeated() && f.enemies[0].is_defeated());
    f
}

#[test]
fn a_draw_gives_no_xp() {
    let mut f = drawn_fight(DefeatedPlayers::StayDefeated);
    f.run();
    assert_eq!((f.outcome.clone(), f.round), (Outcome::Draw, MAX_ROUNDS));
    assert_eq!(f.xp_earned()[&EntityId(1)], 0, "the survivor killed enemy 101, but a draw gives nothing");
    assert!(f.players.iter().all(|p| p.xp_earned == 0));
    assert!(!f.events.iter().any(|e| matches!(e, CombatEvent::XpAwarded { .. })));
}

#[test]
fn a_draw_still_revives_and_reports_zero_xp() {
    let r = {
        let mut f = drawn_fight(DefeatedPlayers::Revive);
        f.run();
        f.into_result()
    };
    assert_eq!((r.winner, r.rounds), (None, MAX_ROUNDS));
    assert_eq!(r.xp.into_iter().collect::<Vec<_>>(), vec![(EntityId(1), 0), (EntityId(2), 0)]);
    assert_eq!(r.fight.players[1].hp, REVIVE_HP, "revival does not depend on the outcome");
    assert_eq!(r.fight.events.last(), Some(&CombatEvent::Revived { entity: EntityId(2), hp: REVIVE_HP }));
}

#[test]
fn the_same_kill_gives_xp_when_the_fight_is_won() {
    // Control for the draw tests: the same opening, but the player then wins;
    // the kill of 101 (25) and of 102 (99) both count.
    let mut f = drawn_fight(DefeatedPlayers::StayDefeated);
    f.enemies[1].hp = 1;
    f.run();
    assert_eq!(f.outcome, Outcome::Won { side: Side::Players });
    assert_eq!(f.xp_earned()[&EntityId(1)], 25 + 99);
}

#[test]
fn damage_dealt_counts_hp_removed_not_overkill() {
    // 50 attack on a 1 hp enemy: 1 hp removed, though the Damage event says 50.
    let mut f = Fight::new(
        vec![fighter(1, &stats(100, 50, 0, 9, 0)), fighter(2, &stats(100, 3, 0, 8, 0))],
        vec![fighter(101, &stats(1, 1, 0, 1, 0)), fighter(102, &stats(100, 1, 0, 1, 0))],
        rng(0),
    );
    let orders = [
        Order::new(EntityId(1), Action::Attack { target: Some(EntityId(101)) }),
        Order::new(EntityId(2), Action::Attack { target: Some(EntityId(102)) }),
    ];
    f.play_round(&orders).unwrap();
    assert!(matches!(f.events[0], CombatEvent::Damage { amount: 50, .. }));
    assert_eq!((f.players[0].damage_dealt, f.players[1].damage_dealt), (1, 3));
    // So player 2, not the overkiller, leads on damage.
}

#[test]
fn results_report_xp_for_every_player() {
    let players = vec![fighter(1, &stats(100, 20, 0, 9, 0)), fighter(2, &stats(100, 1, 0, 8, 0))];
    let enemies = vec![fighter(101, &stats(30, 1, 0, 1, 0)).with_xp(41)];
    let r = run_fight(players, enemies, rng(4));
    assert_eq!(r.winner, Some(Side::Players));
    assert_eq!(r.xp.keys().copied().collect::<Vec<_>>(), vec![EntityId(1), EntityId(2)]);
    assert_eq!(r.xp.values().sum::<u64>(), 41);
    assert_eq!(r.xp, r.fight.xp_earned());
    assert!(r.xp[&EntityId(1)] > r.xp[&EntityId(2)], "the top damage dealer gets the bonus: {:?}", r.xp);
}

#[test]
fn nothing_is_earned_before_the_end() {
    let mut f = party(DefeatedPlayers::Revive);
    f.play_round(&kill_player_3()).unwrap();
    assert!(!f.is_over());
    assert!(f.players[2].is_defeated(), "player 3 fell, and is not revived mid-fight");
    assert!(f.xp_earned().values().all(|&xp| xp == 0));
}

#[test]
fn enemies_from_contract_records_grant_their_xp() {
    let wolf = Enemy {
        id: EnemyId::new("wolf").unwrap(),
        name: "Grey Wolf".into(),
        level: 1,
        stats: stats(22, 6, 1, 14, 500),
        xp: 12,
        drops: DropTableId::new("wolf_loot").unwrap(),
    };
    let f = Fighter::from_enemy(EntityId(7), &wolf);
    assert_eq!((f.xp, f.hp, f.stats.speed), (12, 22, 14));
    assert_eq!(f.drop_table, Some(DropTableId::new("wolf_loot").unwrap()));
    assert_eq!(f, fighter(7, &wolf.stats).with_xp(12).with_drop_table(wolf.drops.clone()));
}

#[test]
fn a_new_fight_starts_counters_afresh() {
    // Fighters carried over from a finished fight keep hp, items, resistances
    // and ailments, but not the guard, damage or xp of that fight.
    let players = vec![fighter(1, &stats(100, 20, 0, 9, 0))];
    let enemies = vec![fighter(101, &stats(30, 1, 0, 1, 0)).with_xp(41)];
    let first = run_fight(players, enemies, rng(4)).fight;
    let mut veteran = first.players[0].clone();
    assert!(veteran.damage_dealt > 0 && veteran.xp_earned > 0);
    veteran.guarding = true;
    let poison = game_combat::Affliction { turns: 2, power: 3, source: EntityId(101) };
    veteran.ailments.insert(game_combat::Ailment::Poison, poison);
    veteran.resist.insert(game_combat::Ailment::Sleep, game_core::Fixed::from_raw(2_000));
    let next = Fight::new(vec![veteran.clone()], vec![fighter(102, &stats(5, 1, 0, 1, 0))], rng(5));
    let p = &next.players[0];
    assert_eq!((p.damage_dealt, p.xp_earned, p.guarding, p.hp), (0, 0, false, veteran.hp));
    assert_eq!(p.ailments, veteran.ailments, "ailments a fighter brings are kept (AilmentsAfterFight::Keep)");
    assert_eq!(p.resist, veteran.resist, "resistances too");
}

#[test]
#[should_panic(expected = "choose before it ends")]
fn the_revive_choice_is_made_before_the_end() {
    let mut f = party(DefeatedPlayers::StayDefeated);
    f.run();
    let _ = f.with_defeated_players(DefeatedPlayers::Revive);
}

#[test]
fn defeated_players_stay_defeated_by_default() {
    let f = Fight::new(vec![fighter(1, &stats(5, 1, 0, 1, 0))], vec![fighter(2, &stats(5, 1, 0, 1, 0))], rng(0));
    assert_eq!(f.defeated_players, DefeatedPlayers::StayDefeated);
}
