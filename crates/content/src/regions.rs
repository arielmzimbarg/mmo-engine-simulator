//! The map: regions, two-way links, spawns, and NPC price bands.
//!
//! Graph rule: region `region_i` (i >= 1) links to a random earlier region
//! (a random spanning tree, so the map is connected), then `extra_links` random
//! pairs are tried and kept unless already linked. Every edge gets one
//! `travel_ticks` in `1..=MAX_TRAVEL_TICKS`, written on both ends.

use crate::{Params, draw, pick_distinct};
use game_contracts::{Enemy, Item, PriceEntry, Region, RegionId, RegionLink, RegionPrices, Spawn};
use game_core::{Fixed, Money, Rng};
use std::collections::BTreeMap;

/// Longest generated travel time (ticks).
pub const MAX_TRAVEL_TICKS: u32 = 10;
/// Highest generated tax rate (raw `Fixed`: 0.1).
pub const MAX_TAX_RAW: i64 = 1_000;
/// Most spawns in one region.
pub const MAX_SPAWNS: usize = 3;

/// Id of region number `i`.
pub fn region_id(i: usize) -> RegionId {
    RegionId::new(&format!("region_{i}")).expect("valid slug")
}

/// Undirected edges `(a, b)` with `a < b` -> travel_ticks.
pub fn edges(rng: &mut Rng, params: &Params) -> BTreeMap<(usize, usize), u32> {
    let n = params.regions as usize;
    let mut edges = BTreeMap::new();
    for b in 1..n {
        let a = rng.below(b as u64) as usize;
        edges.insert((a, b), draw(rng, 1, MAX_TRAVEL_TICKS));
    }
    if n >= 2 {
        for _ in 0..params.extra_links {
            let pair = pick_distinct(rng, n, 2);
            let ticks = draw(rng, 1, MAX_TRAVEL_TICKS);
            edges.entry((pair[0], pair[1])).or_insert(ticks);
        }
    }
    edges
}

/// Regions with links, tax and danger; no spawns yet (see [`add_spawns`]).
pub fn regions(rng: &mut Rng, params: &Params) -> Vec<Region> {
    let edges = edges(rng, params);
    (0..params.regions as usize)
        .map(|i| {
            let mut links = Vec::new();
            for (&(a, b), &travel_ticks) in &edges {
                if a == i {
                    links.push(RegionLink { to: region_id(b), travel_ticks });
                }
                if b == i {
                    links.push(RegionLink { to: region_id(a), travel_ticks });
                }
            }
            links.sort_by(|x, y| x.to.cmp(&y.to));
            Region {
                id: region_id(i),
                name: format!("Region {i}"),
                tax_rate: Fixed::from_raw(rng.range_inclusive(0, MAX_TAX_RAW)),
                // region_0 is the safe starting region.
                danger: if i == 0 { 0 } else { draw(rng, 0, 10) },
                links,
                spawns: Vec::new(),
            }
        })
        .collect()
}

/// Regions with danger > 0 get 1..=MAX_SPAWNS distinct enemies, weight 1..=10.
pub fn add_spawns(rng: &mut Rng, regions: &mut [Region], enemies: &[Enemy]) {
    for r in regions.iter_mut().filter(|r| r.danger > 0) {
        let k = draw(rng, 1, MAX_SPAWNS as u32) as usize;
        r.spawns = pick_distinct(rng, enemies.len(), k)
            .into_iter()
            .map(|j| Spawn { enemy: enemies[j].id.clone(), weight: draw(rng, 1, 10) })
            .collect();
    }
}

/// One price record per region for 1..=all items: base = value · (80..=120)%
/// (rounded down), floor = base / 2, ceiling = base · 2.
pub fn prices(rng: &mut Rng, regions: &[Region], items: &[Item]) -> Vec<RegionPrices> {
    regions
        .iter()
        .map(|r| {
            let k = draw(rng, 1, items.len() as u32) as usize;
            let prices = pick_distinct(rng, items.len(), k)
                .into_iter()
                .map(|j| {
                    let pct = rng.range_inclusive(80, 120);
                    let base = items[j].value_cents.cents() * pct / 100;
                    PriceEntry {
                        item: items[j].id.clone(),
                        base_cents: Money::from_cents(base),
                        floor_cents: Money::from_cents(base / 2),
                        ceiling_cents: Money::from_cents(base * 2),
                    }
                })
                .collect();
            RegionPrices { region: r.id.clone(), prices }
        })
        .collect()
}
