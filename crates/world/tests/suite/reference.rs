//! Independent check: a naive step-by-step simulator (per-entity countdown,
//! links found by scanning the contract `Region` list) against `WorldState`
//! over random action scripts.

use crate::common::script;
use game_contracts::{EntityId, Region, RegionId};
use game_core::Sim;
use game_world::sim::sample_data;
use game_world::{WorldAction, WorldEvent, WorldState};

#[derive(Clone, PartialEq, Debug)]
struct Naive {
    region: RegionId,
    /// (destination, ticks still to go)
    trip: Option<(RegionId, u32)>,
}

struct Reference {
    tick: u64,
    map: Vec<Region>,
    ents: Vec<(EntityId, Naive)>,
    events: Vec<(u64, EntityId, RegionId, RegionId)>,
}

impl Reference {
    fn step(&mut self, actions: &[WorldAction]) {
        self.tick += 1;
        self.ents.sort_by_key(|(id, _)| *id);
        for (id, n) in self.ents.iter_mut() {
            if let Some((to, left)) = n.trip.as_mut() {
                *left -= 1;
                if *left == 0 {
                    let to = to.clone();
                    self.events.push((self.tick, *id, n.region.clone(), to.clone()));
                    n.region = to;
                    n.trip = None;
                }
            }
        }
        for a in actions {
            match a {
                WorldAction::Spawn { entity, region } => {
                    let exists = self.ents.iter().any(|(id, _)| id == entity);
                    let known = self.map.iter().any(|r| &r.id == region);
                    if !exists && known {
                        self.ents.push((*entity, Naive { region: region.clone(), trip: None }));
                    }
                }
                WorldAction::Travel { entity, to } => {
                    let Some((_, n)) = self.ents.iter_mut().find(|(id, _)| id == entity) else { continue };
                    if n.trip.is_some() {
                        continue;
                    }
                    let here = self.map.iter().find(|r| r.id == n.region).unwrap();
                    if let Some(l) = here.links.iter().find(|l| &l.to == to) {
                        n.trip = Some((to.clone(), l.travel_ticks));
                    }
                }
            }
        }
    }
}

fn compare(seed: u64, ticks: usize) {
    let mut real = <WorldState as Sim>::new(seed);
    let mut naive = Reference {
        tick: 0,
        map: sample_data().regions.records.into_values().collect(),
        ents: Vec::new(),
        events: Vec::new(),
    };
    for (i, actions) in script(seed, ticks).iter().enumerate() {
        real.step(actions);
        naive.step(actions);
        let t = i + 1;
        assert_eq!(real.tick, naive.tick);
        let mut ents = naive.ents.clone();
        ents.sort_by_key(|(id, _)| *id);
        let real_ents: Vec<(EntityId, RegionId, Option<RegionId>)> =
            real.entities.iter().map(|(id, e)| (*id, e.region.clone(), e.journey.as_ref().map(|j| j.to.clone()))).collect();
        let naive_ents: Vec<(EntityId, RegionId, Option<RegionId>)> =
            ents.into_iter().map(|(id, n)| (id, n.region, n.trip.map(|(to, _)| to))).collect();
        assert_eq!(real_ents, naive_ents, "seed {seed} tick {t}");
        let real_events: Vec<(u64, EntityId, RegionId, RegionId)> = real
            .events
            .iter()
            .map(|r| match &r.event {
                WorldEvent::Moved { entity, from, to } => (r.tick, *entity, from.clone(), to.clone()),
            })
            .collect();
        assert_eq!(real_events, naive.events, "seed {seed} tick {t}");
    }
    assert!(!naive.events.is_empty(), "script too weak: seed {seed} produced no moves");
}

#[test]
fn matches_naive_simulator_on_random_scripts() {
    for seed in 1..=40 {
        compare(seed, 200);
    }
}
