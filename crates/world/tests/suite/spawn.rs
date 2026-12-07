//! Enemy spawning on the sample map, case by case.
//!
//! Sample data: ashford danger 4, spawns bandit 3, wolf 1; millbrook danger 0, no
//! spawns; wolfwood danger 2, spawns wolf 5. bandit level 3 (bandit_loot), wolf
//! level 1 (wolf_loot). Default rules: cap = danger, chance = danger * 5%,
//! level bonus 0..=danger/2, drop rate 1 + 0.1 * bonus. So:
//!   ashford:  cap 4, chance 20%, weights [bandit 3, wolf 1], bonus 0..=2
//!   wolfwood: cap 2, chance 10%, weights [wolf 5],           bonus 0..=1

use crate::common::{despawn, e, enemy, market_script, no_spawns, r, sample_world, spawn, world_with};
use game_contracts::{DropEntry, DropTable, DropTableId, EnemyId, EntityId, ItemId, RegionId};
use game_core::{Checksum, Fixed, Rng, Sim, Snapshot, StreamId, Streams};
use game_world::WorldSetup;
use game_world::sim::sample_data;
use game_world::spawn::{ENEMY_ID_BASE, is_enemy, is_reserved};
use game_world::trader::NPC_ID_BASE;
use game_world::{
    EnemyInstance, EnemyKind, Rejection, SetupError, SpawnEntry, SpawnRules, WorldAction, WorldEvent, WorldRules,
    WorldState,
};
use std::collections::BTreeMap;

fn alive(w: &WorldState, region: &str) -> usize {
    w.enemies_in(&r(region)).count()
}

/// One `Despawn` for every enemy alive, so every region is empty and spawns again.
fn despawn_all(w: &WorldState) -> Vec<WorldAction> {
    w.enemies.keys().map(|id| WorldAction::Despawn { enemy: *id }).collect()
}

/// Rules under which every region below its cap spawns every tick.
fn always() -> SpawnRules {
    SpawnRules { chance_per_danger: Fixed::ONE, ..SpawnRules::default() }
}

#[test]
fn regions_load_danger_spawn_lists_and_the_bestiary() {
    let w = sample_world();
    let spawns = |region: &str| -> (u32, Vec<(String, u32)>) {
        let n = &w.regions[&r(region)];
        (n.danger, n.spawns.iter().map(|s| (s.enemy.to_string(), s.weight)).collect())
    };
    assert_eq!(spawns("ashford"), (4, vec![("bandit".into(), 3), ("wolf".into(), 1)]), "file order kept");
    assert_eq!(spawns("millbrook"), (0, vec![]));
    assert_eq!(spawns("wolfwood"), (2, vec![("wolf".into(), 5)]));
    let kinds: Vec<(String, u32, String)> =
        w.bestiary.iter().map(|(id, k)| (id.to_string(), k.level, k.drops.to_string())).collect();
    assert_eq!(kinds, [("bandit".into(), 3, "bandit_loot".into()), ("wolf".into(), 1, "wolf_loot".into())]);
    assert_eq!(
        w.spawn_rules,
        SpawnRules {
            alive_per_danger: 1,
            chance_per_danger: Fixed::from_raw(500),
            level_bonus_per_danger: Fixed::from_raw(5_000),
            drop_rate_per_level: Fixed::from_raw(1_000),
        }
    );
    assert!(w.enemies.is_empty());
    assert_eq!(w.next_enemy, 0);
    // Types are public for other fronts.
    let _: (SpawnEntry, EnemyKind) = (
        SpawnEntry { enemy: EnemyId::new("wolf").unwrap(), weight: 1 },
        EnemyKind { level: 1, drops: DropTableId::new("wolf_loot").unwrap() },
    );
}

/// The documented rules, hard-coded for the sample map, on a separate copy of
/// the WORLD stream: per region in id order, skip at the cap, else `chance`,
/// then `weighted`, then the level bonus. Every 7th tick the game despawns the
/// oldest enemy so the regions keep spawning.
#[test]
fn spawns_follow_the_documented_draws_on_the_world_stream() {
    struct Region {
        id: &'static str,
        cap: usize,
        chance_raw: i64,
        kinds: &'static [(&'static str, u32, u32)], // (enemy, weight, base level)
        max_bonus: i64,
    }
    let regions = [
        Region { id: "ashford", cap: 4, chance_raw: 2_000, kinds: &[("bandit", 3, 3), ("wolf", 1, 1)], max_bonus: 2 },
        Region { id: "wolfwood", cap: 2, chance_raw: 1_000, kinds: &[("wolf", 5, 1)], max_bonus: 1 },
    ];
    let mut total = 0;
    for seed in 1..=20 {
        let mut w = <WorldState as Sim>::new(seed, &WorldSetup::sample());
        let mut rng = Rng::for_stream(seed, StreamId::WORLD);
        // (id, region, kind, level, drop rate raw)
        let mut model: Vec<(u64, &str, &str, u32, i64)> = Vec::new();
        let mut next = 0u64;
        for t in 1..=200u64 {
            let actions = if t % 7 == 0 && !model.is_empty() {
                let oldest = model.remove(0).0;
                vec![WorldAction::Despawn { enemy: EntityId(ENEMY_ID_BASE + oldest) }]
            } else {
                vec![]
            };
            w.step(&actions);
            for reg in &regions {
                if model.iter().filter(|m| m.1 == reg.id).count() >= reg.cap {
                    continue;
                }
                if !rng.chance(Fixed::from_raw(reg.chance_raw)) {
                    continue;
                }
                let weights: Vec<u32> = reg.kinds.iter().map(|k| k.1).collect();
                let (kind, _, base) = reg.kinds[rng.weighted(&weights).unwrap()];
                let bonus = rng.range_inclusive(0, reg.max_bonus) as u32;
                model.push((next, reg.id, kind, base + bonus, 10_000 + 1_000 * i64::from(bonus)));
                next += 1;
            }
            let real: Vec<(u64, String, String, u32, i64)> = w
                .enemies
                .iter()
                .map(|(id, e)| (id.0 - ENEMY_ID_BASE, e.region.to_string(), e.kind.to_string(), e.level, e.drop_rate.raw()))
                .collect();
            let expected: Vec<(u64, String, String, u32, i64)> =
                model.iter().map(|m| (m.0, m.1.to_string(), m.2.to_string(), m.3, m.4)).collect();
            assert_eq!(real, expected, "seed {seed} tick {t}");
        }
        total += next;
    }
    assert!(total > 300, "too few spawns to mean anything: {total}");
}

#[test]
fn only_the_world_stream_is_used() {
    for seed in [1, 7, 99] {
        let mut w = <WorldState as Sim>::new(seed, &WorldSetup::sample());
        // Every action kind (market_script), plus despawning everything each tick
        // so every region keeps rolling.
        for actions in market_script(seed, 300) {
            let mut actions = actions;
            actions.extend(despawn_all(&w));
            w.step(&actions);
        }
        assert!(w.next_enemy > 20);
        // The streams must equal a fresh set holding only the WORLD stream (at
        // whatever position it reached): no other stream was created or drawn from.
        let world_rng = w.streams.clone().get(StreamId::WORLD).clone();
        let mut expected = Streams::new(seed);
        *expected.get(StreamId::WORLD) = world_rng.clone();
        assert_eq!(w.streams, expected, "a stream other than WORLD was created or used");
        // And WORLD was drawn from.
        assert_ne!(world_rng.state(), Rng::for_stream(seed, StreamId::WORLD).state());
    }
}

#[test]
fn caps_hold_every_tick_and_are_reached() {
    for seed in 1..=10 {
        let mut w = <WorldState as Sim>::new(seed, &WorldSetup::sample());
        // What a game reading every tick sees.
        let mut log = Vec::new();
        for t in 1..=300 {
            log.extend_from_slice(w.step(&[]));
            assert!(alive(&w, "ashford") <= 4, "seed {seed} tick {t}");
            assert!(alive(&w, "wolfwood") <= 2, "seed {seed} tick {t}");
            assert_eq!(alive(&w, "millbrook"), 0, "danger 0 never spawns");
        }
        assert_eq!((alive(&w, "ashford"), alive(&w, "wolfwood")), (4, 2), "seed {seed}");
        // Every spawn is logged, in id order, with the instance's data.
        let spawned: Vec<(u64, EntityId, String, String, u32)> = log
            .iter()
            .map(|ev| match &ev.event {
                WorldEvent::EnemySpawned { enemy, kind, region, level } => {
                    (ev.tick, *enemy, kind.to_string(), region.to_string(), *level)
                }
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        let instances: Vec<(u64, EntityId, String, String, u32)> = w
            .enemies
            .iter()
            .map(|(id, e)| (e.spawned, *id, e.kind.to_string(), e.region.to_string(), e.level))
            .collect();
        assert_eq!(spawned, instances);
        assert!(log.iter().all(|ev| ev.event.to_game_event().is_none()), "no contracts kind for spawns");
    }
}

/// With every enemy despawned each tick, each region rolls its chance every tick.
/// Over 40 seeds x 500 ticks: enemy choice follows the weights, the chance
/// matches danger * 5%, the bonus is uniform, levels and drop rates follow the
/// bonus, and each region only spawns its own enemies.
#[test]
fn choice_chance_levels_and_drop_rates_follow_the_rules() {
    let ticks = 500;
    let mut seen: BTreeMap<SeenKey, u32> = BTreeMap::new();
    for seed in 1..=40 {
        let mut w = <WorldState as Sim>::new(seed, &WorldSetup::sample());
        for _ in 0..ticks {
            let actions = despawn_all(&w);
            w.step(&actions);
            for e in w.enemies.values() {
                *seen.entry((e.region.to_string(), e.kind.to_string(), e.level, e.drop_rate.raw())).or_default() += 1;
            }
        }
    }
    let count = |f: &dyn Fn(&SeenKey) -> bool| -> u32 {
        seen.iter().filter(|(k, _)| f(k)).map(|(_, n)| *n).sum()
    };
    let samples = 40 * ticks;
    let ashford = count(&|k| k.0 == "ashford");
    let wolfwood = count(&|k| k.0 == "wolfwood");
    // Chance: 20% of ticks in ashford, 10% in wolfwood (within 2 points).
    assert!(within(ashford, samples, 1_800, 2_200), "ashford spawned {ashford} of {samples} ticks");
    assert!(within(wolfwood, samples, 800, 1_200), "wolfwood spawned {wolfwood} of {samples} ticks");
    assert_eq!(count(&|k| k.0 == "millbrook"), 0);
    // Choice in ashford: bandit 3 : wolf 1 -> 75% bandits (within 3 points).
    let bandits = count(&|k| k.0 == "ashford" && k.1 == "bandit");
    assert!(within(bandits, ashford, 7_200, 7_800), "{bandits} bandits of {ashford}");
    // Exclusive: wolfwood only spawns wolves.
    assert_eq!(count(&|k| k.0 == "wolfwood" && k.1 != "wolf"), 0);
    // Levels: base + 0..=2 in ashford, base + 0..=1 in wolfwood; all seen; drop
    // rate = 1 + 0.1 * bonus exactly.
    let levels = |region: &str, kind: &str| -> Vec<(u32, i64)> {
        seen.keys().filter(|k| k.0 == region && k.1 == kind).map(|k| (k.2, k.3)).collect()
    };
    assert_eq!(levels("ashford", "bandit"), [(3, 10_000), (4, 11_000), (5, 12_000)]);
    assert_eq!(levels("ashford", "wolf"), [(1, 10_000), (2, 11_000), (3, 12_000)]);
    assert_eq!(levels("wolfwood", "wolf"), [(1, 10_000), (2, 11_000)]);
    // Bonus is uniform: each of 0, 1, 2 about a third of ashford spawns (within 3 points).
    for bonus in 0..=2 {
        let n = count(&|k| k.0 == "ashford" && k.3 == 10_000 + 1_000 * i64::from(bonus));
        assert!(within(n, ashford, 3_033, 3_633), "bonus {bonus}: {n} of {ashford}");
    }
    for bonus in 0..=1 {
        let n = count(&|k| k.0 == "wolfwood" && k.3 == 10_000 + 1_000 * i64::from(bonus));
        assert!(within(n, wolfwood, 4_700, 5_300), "wolfwood bonus {bonus}: {n} of {wolfwood}");
    }
}

/// (region, kind, level, drop rate raw).
type SeenKey = (String, String, u32, i64);

/// Whether `part / whole` is within `lo..=hi` per 10 000 (integers only).
fn within(part: u32, whole: u32, lo: u64, hi: u64) -> bool {
    let per_10k = u64::from(part) * 10_000 / u64::from(whole.max(1));
    (lo..=hi).contains(&per_10k)
}

#[test]
fn despawn_removes_the_enemy_frees_room_and_spawns_come_after_actions() {
    let mut w = world_with(&WorldRules { spawn: always(), ..WorldRules::default() });
    // Tick 1: the despawn runs before the spawn step, so enemy 0 doesn't exist yet.
    w.step(&[despawn(0)]);
    // Ids in spawn order: region id order within a tick.
    // t1: 0 ashford, 1 wolfwood; t2: 2 ashford, 3 wolfwood; t3: 4 ashford; t4: 5 ashford.
    assert_eq!(w.enemies.keys().copied().collect::<Vec<_>>(), [enemy(0), enemy(1)]);
    for _ in 2..=5 {
        w.step(&[]);
    }
    let region_of = |w: &WorldState, n: u64| w.enemies[&enemy(n)].region.to_string();
    assert_eq!((alive(&w, "ashford"), alive(&w, "wolfwood")), (4, 2));
    assert_eq!(
        (0..6).map(|n| region_of(&w, n)).collect::<Vec<_>>(),
        ["ashford", "wolfwood", "ashford", "wolfwood", "ashford", "ashford"]
    );
    assert_eq!(w.enemies[&enemy(5)].spawned, 4);
    assert_eq!(w.next_enemy, 6);
    // Tick 6: despawn 2 (ashford) -> ashford has room -> enemy 6 spawns in the same tick.
    let tick6: Vec<WorldEvent> = w.step(&[despawn(2)]).iter().map(|ev| ev.event.clone()).collect();
    assert!(!w.enemies.contains_key(&enemy(2)));
    assert_eq!(region_of(&w, 6), "ashford");
    assert_eq!(w.enemies[&enemy(6)].spawned, 6);
    assert_eq!(tick6.len(), 2);
    assert_eq!(tick6[0], WorldEvent::EnemyDespawned { enemy: enemy(2), region: r("ashford") });
    assert!(matches!(&tick6[1], WorldEvent::EnemySpawned { enemy: id, .. } if *id == enemy(6)));
    assert!(w.events().iter().all(|ev| ev.tick == 6));
    // Invalid despawns change nothing.
    w.step(&[spawn(1, "ashford")]);
    for bad in [despawn(2), despawn(99), WorldAction::Despawn { enemy: e(1) }, WorldAction::Despawn { enemy: EntityId(NPC_ID_BASE) }] {
        let before = w.clone();
        assert_eq!(w.apply(&bad), Err(Rejection::UnknownEnemy), "{bad:?}");
        assert_eq!(w, before);
    }
    // Ids are never reused.
    assert!(w.enemies.keys().all(|id| *id != enemy(2)));
}

#[test]
fn custom_spawn_rules_change_caps_levels_and_drop_rates() {
    // 2 per danger, always, no level bonus.
    let rules = SpawnRules {
        alive_per_danger: 2,
        chance_per_danger: Fixed::ONE,
        level_bonus_per_danger: Fixed::ZERO,
        drop_rate_per_level: Fixed::from_raw(5_000),
    };
    let mut w = world_with(&WorldRules { spawn: rules, ..WorldRules::default() });
    for t in 1..=10 {
        w.step(&[]);
        assert_eq!(alive(&w, "ashford"), t.min(8), "tick {t}");
        assert_eq!(alive(&w, "wolfwood"), t.min(4), "tick {t}");
    }
    assert!(w.enemies.values().all(|e| e.level == w.bestiary[&e.kind].level && e.drop_rate == Fixed::ONE));
    // Bonus up to danger * 1 (ashford 0..=4), +50% drop rate per level.
    let rules = SpawnRules { level_bonus_per_danger: Fixed::ONE, drop_rate_per_level: Fixed::from_raw(5_000), ..always() };
    let mut seen = BTreeMap::new();
    for seed in 1..=30 {
        let mut w = WorldState::from_data_with(seed, &sample_data(), &WorldRules { spawn: rules.clone(), ..WorldRules::default() })
            .unwrap();
        for _ in 0..50 {
            let actions = despawn_all(&w);
            w.step(&actions);
            for e in w.enemies.values().filter(|e| e.region == r("ashford")) {
                let bonus = e.level - w.bestiary[&e.kind].level;
                assert_eq!(e.drop_rate, Fixed::ONE + Fixed::from_raw(5_000 * i64::from(bonus)));
                *seen.entry(bonus).or_insert(0) += 1;
            }
        }
    }
    assert_eq!(seen.keys().copied().collect::<Vec<u32>>(), [0, 1, 2, 3, 4]);
    // No spawning at all with chance 0.
    let mut w = world_with(&WorldRules { spawn: no_spawns(), ..WorldRules::default() });
    for _ in 0..200 {
        assert!(w.step(&[]).is_empty());
    }
    assert!(w.enemies.is_empty());
}

#[test]
fn spawn_rules_are_validated() {
    let data = sample_data();
    let bad = |spawn: SpawnRules| WorldState::from_data_with(7, &data, &WorldRules { spawn, ..WorldRules::default() });
    let d = SpawnRules::default;
    let over = |hi: i64| Fixed::from_int(hi) + Fixed::from_raw(1);
    let cases = [
        (SpawnRules { alive_per_danger: 101, ..d() }, "alive_per_danger"),
        (SpawnRules { chance_per_danger: over(1), ..d() }, "chance_per_danger"),
        (SpawnRules { chance_per_danger: -Fixed::from_raw(1), ..d() }, "chance_per_danger"),
        (SpawnRules { level_bonus_per_danger: over(10), ..d() }, "level_bonus_per_danger"),
        (SpawnRules { level_bonus_per_danger: -Fixed::from_raw(1), ..d() }, "level_bonus_per_danger"),
        (SpawnRules { drop_rate_per_level: over(10), ..d() }, "drop_rate_per_level"),
        (SpawnRules { drop_rate_per_level: -Fixed::from_raw(1), ..d() }, "drop_rate_per_level"),
    ];
    for (rules, field) in cases {
        assert_eq!(bad(rules.clone()).unwrap_err(), SetupError::SpawnRuleOutOfRange { field }, "{rules:?}");
    }
    // The bounds themselves are allowed.
    let edge = SpawnRules {
        alive_per_danger: 100,
        chance_per_danger: Fixed::ONE,
        level_bonus_per_danger: Fixed::from_int(10),
        drop_rate_per_level: Fixed::from_int(10),
    };
    let mut w = bad(edge).unwrap();
    for _ in 0..50 {
        w.step(&[]);
    }
    // Highest possible: danger 10 * 10 = bonus 100, drop rate 1 + 100 * 10 = 1001.
    assert_eq!(alive(&w, "ashford"), 50);
    assert!(w.enemies.values().all(|e| e.drop_rate <= Fixed::from_int(1_001)));
}

#[test]
fn drop_table_scales_entry_weights_by_the_drop_rate() {
    let data = sample_data();
    let wolf_loot = &data.drops.records[&DropTableId::new("wolf_loot").unwrap()];
    let bandit_loot = &data.drops.records[&DropTableId::new("bandit_loot").unwrap()];
    let at = |raw: i64| EnemyInstance {
        kind: EnemyId::new("wolf").unwrap(),
        region: RegionId::new("wolfwood").unwrap(),
        level: 1,
        drop_rate: Fixed::from_raw(raw),
        spawned: 1,
    };
    let weights = |t: &DropTable| -> (Vec<u32>, u32, u32) {
        (t.entries.iter().map(|e| e.weight).collect(), t.nothing_weight, t.rolls)
    };
    // wolf_loot: wolf_pelt 70, healing_herb 10; nothing 20; 1 roll.
    assert_eq!(weights(&at(10_000).drop_table(wolf_loot)), (vec![70, 10], 20, 1), "rate 1: unchanged");
    assert_eq!(at(10_000).drop_table(wolf_loot), *wolf_loot);
    assert_eq!(weights(&at(12_000).drop_table(wolf_loot)), (vec![84, 12], 20, 1)); // x1.2
    assert_eq!(weights(&at(11_500).drop_table(wolf_loot)), (vec![81, 12], 20, 1)); // 80.5 -> 81, 11.5 -> 12
    // bandit_loot: iron_ingot 30, health_potion 15, iron_sword 5; nothing 50; 2 rolls.
    assert_eq!(weights(&at(11_000).drop_table(bandit_loot)), (vec![33, 17, 6], 50, 2)); // 16.5 -> 17, 5.5 -> 6
    // Items and quantities are unchanged.
    let scaled = at(12_000).drop_table(bandit_loot);
    for (a, b) in scaled.entries.iter().zip(&bandit_loot.entries) {
        assert_eq!((&a.item, a.min_qty, a.max_qty), (&b.item, b.min_qty, b.max_qty));
    }
    assert_eq!(scaled.id, bandit_loot.id);
    // Weights saturate at u32::MAX.
    let huge = DropTable {
        id: DropTableId::new("huge").unwrap(),
        rolls: 1,
        nothing_weight: 1,
        entries: vec![DropEntry { item: ItemId::new("wolf_pelt").unwrap(), weight: u32::MAX, min_qty: 1, max_qty: 1 }],
    };
    assert_eq!(at(20_000).drop_table(&huge).entries[0].weight, u32::MAX);
}

#[test]
fn enemy_ids_are_reserved() {
    assert!(!is_reserved(EntityId(ENEMY_ID_BASE - 1)) && !is_enemy(EntityId(ENEMY_ID_BASE - 1)));
    assert!(is_reserved(EntityId(ENEMY_ID_BASE)) && is_enemy(EntityId(ENEMY_ID_BASE)));
    assert!(is_enemy(EntityId(NPC_ID_BASE - 1)));
    assert!(is_reserved(EntityId(NPC_ID_BASE)) && !is_enemy(EntityId(NPC_ID_BASE)));
    let mut w = world_with(&WorldRules { spawn: no_spawns(), ..WorldRules::default() });
    for id in [ENEMY_ID_BASE, ENEMY_ID_BASE + 5, NPC_ID_BASE - 1] {
        let before = w.clone();
        assert_eq!(w.apply(&spawn(id, "ashford")), Err(Rejection::ReservedEntity), "{id}");
        assert_eq!(w, before);
    }
    assert_eq!(w.apply(&spawn(ENEMY_ID_BASE - 1, "ashford")), Ok(()));
}

#[test]
fn spawned_enemies_are_part_of_the_checksum_and_snapshot() {
    let mut a = sample_world();
    let mut b = sample_world();
    let mut spawned_ticks = 0;
    for _ in 0..100 {
        let before = Checksum::of(&a);
        let had = a.next_enemy;
        a.step(&[]);
        b.step(&[]);
        assert_eq!(a, b, "same seed, same spawns");
        if a.next_enemy > had {
            spawned_ticks += 1;
            assert_ne!(Checksum::of(&a), before);
            let back: WorldState = Snapshot::take(&a).restore().unwrap();
            assert_eq!(back, a);
        }
    }
    assert!(spawned_ticks >= 4);
    // Different seeds, different spawn histories.
    let run = |seed: u64| {
        let mut w = <WorldState as Sim>::new(seed, &WorldSetup::sample());
        for _ in 0..100 {
            w.step(&[]);
        }
        w.enemies.values().map(|e| (e.spawned, e.kind.to_string(), e.level)).collect::<Vec<_>>()
    };
    assert_ne!(run(1), run(2));
}
