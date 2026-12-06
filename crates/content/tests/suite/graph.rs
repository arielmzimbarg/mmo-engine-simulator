//! Independent connectivity check: a plain BFS over the written links.

use crate::common::{SEEDS, SIZES};
use game_content::generate;
use game_contracts::dataset::DataSet;
use std::collections::{BTreeSet, VecDeque};

/// Regions reachable from `start`, following each region's own link list.
fn reachable(data: &DataSet, start: String) -> BTreeSet<String> {
    let regions = &data.regions.records;
    let mut seen = BTreeSet::from([start.clone()]);
    let mut queue = VecDeque::from([start]);
    while let Some(id) = queue.pop_front() {
        let r = regions.values().find(|r| r.id.as_str() == id).expect("link target exists");
        for l in &r.links {
            if seen.insert(l.to.to_string()) {
                queue.push_back(l.to.to_string());
            }
        }
    }
    seen
}

#[test]
fn every_region_is_reachable() {
    for params in &SIZES {
        for seed in SEEDS {
            let data = generate(seed, params);
            assert_eq!(data.regions.records.len(), params.regions as usize);
            let all: BTreeSet<String> = data.regions.records.keys().map(|k| k.to_string()).collect();
            // From every region, so a link list missing its way back is caught too.
            for start in &all {
                assert_eq!(reachable(&data, start.clone()), all, "seed {seed} {params:?}: not connected from {start}");
            }
        }
    }
}

#[test]
fn links_are_symmetric_with_equal_ticks() {
    for params in &SIZES {
        for seed in SEEDS {
            let data = generate(seed, params);
            let regions = &data.regions.records;
            for r in regions.values() {
                for l in &r.links {
                    assert_ne!(l.to, r.id, "self link");
                    let back = regions[&l.to].links.iter().find(|b| b.to == r.id);
                    assert_eq!(back.map(|b| b.travel_ticks), Some(l.travel_ticks), "seed {seed}: {} -> {}", r.id, l.to);
                }
            }
        }
    }
}

#[test]
fn extra_links_add_cycles() {
    // A tree on n regions has n - 1 edges; with extra links some seed must exceed it.
    let params = SIZES[3];
    let more = SEEDS.clone().any(|seed| {
        let data = generate(seed, &params);
        let ends: usize = data.regions.records.values().map(|r| r.links.len()).sum();
        ends / 2 > params.regions as usize - 1
    });
    assert!(more);
}
