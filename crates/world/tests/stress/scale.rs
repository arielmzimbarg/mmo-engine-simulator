//! Scale: long runs, many players, listings, buybacks, regions and enemies.
//! Each test checks the invariants (conservation, determinism) at that scale and
//! prints METRIC lines (ticks per second, state size) for the report.

use crate::common::*;
use game_contracts::dataset::DataSet;
use game_contracts::{EntityId, Region, RegionLink, Spawn};
use game_core::canon::to_bytes;
use game_core::{Checksum, Money, Sim};
use game_world::sim::sample_data;
use game_world::{MarketRules, SpawnRules, WorldAction, WorldRules, WorldSetup, WorldState};

/// 3 seeds, each with its own 28-second budget (up to 50 000 ticks), of a
/// busy 60-player game (6 actions a tick). Run A steps with no actions and then
/// applies each action, so every accepted deposit and grant is known; every
/// tick's trades are booked, and money and item conservation is checked every
/// 50 ticks and at the last tick. Runs B and C are two independent runs of the
/// same actions through `step`; their checksums must be equal every 500 ticks.
/// Also reported: run B's ticks per second over the first and the last 2 000
/// ticks reached (a slowdown means a per-tick cost grows with the game), and
/// what the state holds at the end.
#[test]
#[ignore = "stress: run with crates/world/stress.sh"]
fn long_runs_stay_deterministic_and_conserve_money_and_items() {
    let mut total_ticks = 0u64;
    for seed in [1u64, 2, 3] {
        let b = Budget::secs("long_runs", 28);
        let mut g = Gen::new(seed);
        let (mut a, mut wb, mut wc) = (sample(seed), sample(seed), sample(seed));
        let mut books = Books::default();
        let (mut lists, mut sells) = (0, 0);
        let mut step_secs: Vec<f64> = Vec::new();
        let mut t = 0;
        while t < 50_000 && b.left() {
            t += 1;
            let actions = if t == 1 { spawn_players(60) } else { busy_tick(&mut g, 60, t, &mut lists, &mut sells, 6) };
            a.step(&[]);
            for x in &actions {
                if a.apply(x).is_ok() {
                    books.action_accepted(x);
                }
            }
            books.events(&a);
            if t % 50 == 0 {
                books.check(&a, &format!("seed {seed} tick {t}"));
            }
            let t0 = now();
            wb.step(&actions);
            step_secs.push(now().duration_since(t0).as_secs_f64());
            wc.step(&actions);
            if t % 500 == 0 {
                assert_eq!(Checksum::of(&wb), Checksum::of(&wc), "seed {seed} tick {t}: two runs differ");
            }
        }
        books.check(&a, &format!("seed {seed} last tick {t}"));
        assert_eq!(Checksum::of(&wb), Checksum::of(&wc), "seed {seed} last tick {t}: two runs differ");
        total_ticks += t;
        let n = step_secs.len().min(2_000);
        let rate = |xs: &[f64]| xs.len() as f64 / xs.iter().sum::<f64>();
        metric("long_runs", &format!("seed{seed}_ticks"), t);
        metric("long_runs", &format!("seed{seed}_ticks_per_sec_first_2000"), format!("{:.0}", rate(&step_secs[..n])));
        metric("long_runs", &format!("seed{seed}_ticks_per_sec_last_2000"), format!("{:.0}", rate(&step_secs[step_secs.len() - n..])));
        metric("long_runs", &format!("seed{seed}_state_bytes"), to_bytes(&wb).len());
        metric("long_runs", &format!("seed{seed}_listings"), wb.listings.len());
        metric("long_runs", &format!("seed{seed}_buybacks"), wb.buybacks.len());
        metric("long_runs", &format!("seed{seed}_enemies"), wb.enemies.len());
        metric("long_runs", &format!("seed{seed}_tick_events_now"), wb.tick_events.len());
    }
    metric("long_runs", "total_ticks", total_ticks);
}

/// 20 000 players, all travelling back and forth: arrivals, per-tick cost, and
/// the checksum/snapshot cost of a big state.
#[test]
#[ignore = "stress: run with crates/world/stress.sh"]
fn twenty_thousand_players_travel() {
    let b = Budget::secs("many_players", 30);
    let n = 20_000u64;
    let mut w = sample(9);
    w.step(&spawn_players(n));
    assert_eq!(w.entities.len(), n as usize);
    let mut ticks = 0;
    let t0 = now();
    let mut moved = 0;
    while ticks < 300 && b.left() {
        ticks += 1;
        // Every idle player leaves for a neighbour.
        let actions: Vec<WorldAction> = w
            .entities
            .iter()
            .filter(|(_, e)| e.journey.is_none())
            .map(|(id, e)| {
                let to = w.regions[&e.region].links.keys().next().unwrap().clone();
                WorldAction::Travel { entity: *id, to }
            })
            .collect();
        moved += w.step(&actions).len();
    }
    let secs = now().duration_since(t0).as_secs_f64();
    metric("many_players", "ticks", ticks);
    metric("many_players", "arrivals", moved);
    metric("many_players", "ms_per_tick", format!("{:.2}", 1_000.0 * secs / ticks as f64));
    let t0 = now();
    let bytes = to_bytes(&w).len();
    let sum = Checksum::of(&w);
    metric("many_players", "state_bytes", bytes);
    metric("many_players", "checksum_ms", format!("{:.2}", 1_000.0 * now().duration_since(t0).as_secs_f64()));
    let back: WorldState = game_core::Snapshot::take(&w).restore().unwrap();
    assert_eq!(Checksum::of(&back), sum);
    assert!(moved > 0);
}

/// 100 000 listings on one market, then all bought: per-action cost, and what
/// a large market costs in checksums (a replay takes one per tick).
#[test]
#[ignore = "stress: run with crates/world/stress.sh"]
fn a_hundred_thousand_listings() {
    let b = Budget::secs("many_listings", 40);
    let mut w = sample(5);
    let sellers = 1_000u64;
    let mut setup = spawn_players(sellers + 1);
    for p in 1..=sellers {
        setup.push(WorldAction::Grant { entity: EntityId(p), item: it("iron_ingot"), qty: 100 });
    }
    w.step(&setup);
    // Put every player in millbrook.
    for e in w.entities.values_mut() {
        e.region = r("millbrook");
    }
    let buyer = EntityId(sellers + 1);
    w.entities.get_mut(&buyer).unwrap().wallet = Money::from_cents(i64::MAX / 2);
    let t0 = now();
    let mut listed = 0;
    'outer: for p in 1..=sellers {
        for k in 0..100u32 {
            if !b.left() {
                break 'outer;
            }
            let a = WorldAction::List {
                entity: EntityId(p),
                region: r("millbrook"),
                item: it("iron_ingot"),
                qty: 1,
                unit_cents: Money::from_cents(50 + i64::from(k)),
            };
            assert_eq!(w.apply(&a), Ok(()));
            listed += 1;
        }
    }
    let list_secs = now().duration_since(t0).as_secs_f64();
    metric("many_listings", "listed", listed);
    metric("many_listings", "us_per_list", format!("{:.2}", 1e6 * list_secs / f64::from(listed)));
    let t0 = now();
    let on_market = w.market(&r("millbrook")).count();
    metric("many_listings", "market_query_ms", format!("{:.2}", 1_000.0 * now().duration_since(t0).as_secs_f64()));
    assert_eq!(on_market, listed as usize);
    let t0 = now();
    let sum = Checksum::of(&w);
    metric("many_listings", "checksum_ms", format!("{:.2}", 1_000.0 * now().duration_since(t0).as_secs_f64()));
    metric("many_listings", "state_bytes", to_bytes(&w).len());
    let _ = sum;
    let ids: Vec<u64> = w.listings.keys().copied().collect();
    let t0 = now();
    let mut bought = 0u32;
    for id in ids {
        if !b.left() {
            break;
        }
        assert_eq!(w.apply(&WorldAction::Buy { entity: buyer, listing: id, qty: 1 }), Ok(()));
        bought += 1;
    }
    let buy_secs = now().duration_since(t0).as_secs_f64();
    metric("many_listings", "bought", bought);
    metric("many_listings", "us_per_buy", format!("{:.2}", 1e6 * buy_secs / f64::from(bought.max(1))));
    assert_eq!(w.entities[&buyer].items.get(&it("iron_ingot")).copied().unwrap_or(0), bought);
}

/// 500 sales to traders per tick for longer than the buyback window: the
/// buybacks pile up to window x sales and then stay there. Reports ms per tick
/// while they pile up and once full (the expiry scan runs over all of them every
/// tick), and the state size.
#[test]
#[ignore = "stress: run with crates/world/stress.sh"]
fn buybacks_pile_up_to_the_window_and_stop() {
    let b = Budget::secs("buybacks", 60);
    let rules = WorldRules {
        market: MarketRules { buyback_ticks: 1_440, ..MarketRules::default() },
        spawn: SpawnRules { chance_per_danger: game_core::Fixed::ZERO, ..SpawnRules::default() },
    };
    let mut w = WorldState::from_data_with(1, &sample_data(), &rules).unwrap();
    let players = 500u64;
    let mut setup = spawn_players(players);
    for p in 1..=players {
        setup.push(WorldAction::Grant { entity: EntityId(p), item: it("wolf_pelt"), qty: u32::MAX / 2 });
    }
    w.step(&setup);
    for e in w.entities.values_mut() {
        e.region = r("millbrook");
    }
    let sells: Vec<WorldAction> = (1..=players)
        .map(|p| WorldAction::SellToTrader { entity: EntityId(p), region: r("millbrook"), item: it("wolf_pelt"), qty: 1 })
        .collect();
    let (mut filling, mut full, mut n_fill, mut n_full) = (0.0, 0.0, 0, 0);
    let mut t = 0;
    while t < 1_700 && b.left() {
        t += 1;
        let t0 = now();
        w.step(&sells);
        let dt = now().duration_since(t0).as_secs_f64();
        if t <= 200 {
            filling += dt;
            n_fill += 1;
        } else if t > 1_500 {
            full += dt;
            n_full += 1;
        }
        assert!(w.buybacks.len() as u64 <= 1_440 * players, "tick {t}: {} buybacks", w.buybacks.len());
    }
    metric("buybacks", "ticks", t);
    metric("buybacks", "buybacks_at_end", w.buybacks.len());
    metric("buybacks", "ms_per_tick_first_200", format!("{:.2}", 1_000.0 * filling / f64::from(n_fill.max(1))));
    if n_full > 0 {
        metric("buybacks", "ms_per_tick_when_full", format!("{:.2}", 1_000.0 * full / f64::from(n_full)));
        assert_eq!(w.buybacks.len() as u64, 1_440 * players, "full window holds exactly window x sales");
    }
    let t0 = now();
    metric("buybacks", "state_bytes", to_bytes(&w).len());
    metric("buybacks", "encode_ms", format!("{:.1}", 1_000.0 * now().duration_since(t0).as_secs_f64()));
}

/// A synthetic map of 200 regions in a ring, each with danger 10, two enemy
/// kinds and up to 20 enemies alive (alive_per_danger 2, always spawning): up to
/// 4 000 enemies. Reports ms per tick as the map fills; the spawn step counts
/// each region's enemies by scanning all of them.
#[test]
#[ignore = "stress: run with crates/world/stress.sh"]
fn two_hundred_regions_full_of_enemies() {
    let b = Budget::secs("many_regions", 30);
    let mut data: DataSet = sample_data();
    let n = 200usize;
    let id = |i: usize| r(&format!("r{i:03}"));
    let wolf = data.regions.records[&r("wolfwood")].spawns[0].enemy.clone();
    let bandit = data.regions.records[&r("ashford")].spawns[0].enemy.clone();
    data.regions.records.clear();
    data.prices.records.clear();
    for i in 0..n {
        let links = vec![
            RegionLink { to: id((i + 1) % n), travel_ticks: 1 },
            RegionLink { to: id((i + n - 1) % n), travel_ticks: 1 },
        ];
        let region = Region {
            id: id(i),
            name: format!("R{i}"),
            tax_rate: rate(100),
            danger: 10,
            links,
            spawns: vec![Spawn { enemy: wolf.clone(), weight: 3 }, Spawn { enemy: bandit.clone(), weight: 1 }],
        };
        data.regions.records.insert(id(i), region);
    }
    let rules = WorldRules {
        spawn: SpawnRules { alive_per_danger: 2, chance_per_danger: rate(1_000), ..SpawnRules::default() },
        ..WorldRules::default()
    };
    let setup = WorldSetup { data, rules };
    let mut w = <WorldState as Sim>::new(3, &setup);
    let (mut first, mut last) = (0.0, 0.0);
    let mut t = 0;
    while t < 120 && b.left() {
        t += 1;
        let t0 = now();
        w.step(&[]);
        let dt = now().duration_since(t0).as_secs_f64();
        if t <= 10 {
            first += dt;
        } else if t > 110 {
            last += dt;
        }
    }
    metric("many_regions", "ticks", t);
    metric("many_regions", "enemies", w.enemies.len());
    metric("many_regions", "ms_per_tick_first_10", format!("{:.3}", 100.0 * first));
    metric("many_regions", "ms_per_tick_last_10", format!("{:.3}", 100.0 * last));
    assert!(w.enemies.len() <= 20 * n);
    assert!(w.regions.keys().all(|reg| w.enemies_in(reg).count() <= 20));
}
