//! Travel logic: building the world from contract regions, applying actions,
//! advancing a tick.
//!
//! Order inside one tick `t` (the tick counter is incremented first):
//! 1. **Arrivals**: every entity whose journey has `arrive_tick == t` arrives, in
//!    ascending `EntityId` order, emitting `Moved` at tick `t`. An entity that
//!    arrives can therefore leave again in the same tick.
//! 2. **Actions**, in the order given. `Travel` accepted at tick `t` over a link of
//!    `n` ticks arrives at tick `t + n` (`n >= 1`, so never in the same tick).
//!
//! Invalid actions are ignored: they change nothing (no state, no event, no
//! random draw), so the checksum after the tick is the same as if they were
//! absent. [`WorldState::apply`] reports why as a [`Rejection`] for callers and
//! tests; [`WorldState::tick`] drops it.

use crate::state::{Entity, Journey, RegionNode, WorldAction, WorldEvent, WorldEventRecord, WorldState};
use game_contracts::{EntityId, Region, RegionId};
use game_core::Streams;
use std::collections::BTreeMap;

/// Why an action was ignored. Not state: never stored.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rejection {
    /// `Spawn` with an id that already exists.
    EntityExists,
    /// The entity was never spawned.
    UnknownEntity,
    /// The region is not on the map.
    UnknownRegion,
    /// `Travel` while a journey is in progress.
    NotIdle,
    /// `Travel` to a region with no link from the current one (including itself).
    NotLinked,
}

impl WorldState {
    /// A fresh world at tick 0 over the given regions (e.g. `DataSet::regions.records`).
    /// Expects validated data (links two-way, travel times >= 1).
    pub fn from_regions<'a>(seed: u64, regions: impl IntoIterator<Item = &'a Region>) -> WorldState {
        let regions = regions
            .into_iter()
            .map(|r| {
                let links = r.links.iter().map(|l| (l.to.clone(), l.travel_ticks)).collect();
                (r.id.clone(), RegionNode { links })
            })
            .collect();
        WorldState {
            tick: 0,
            streams: Streams::new(seed),
            regions,
            entities: BTreeMap::new(),
            events: Vec::new(),
        }
    }

    /// Advance one tick: arrivals, then `actions` in order (invalid ones ignored).
    pub fn step(&mut self, actions: &[WorldAction]) {
        self.tick = self.tick.checked_add(1).expect("tick overflow");
        self.arrivals();
        for a in actions {
            let _ignored = self.apply(a);
        }
    }

    /// Apply one action at the current tick.
    pub fn apply(&mut self, action: &WorldAction) -> Result<(), Rejection> {
        match action {
            WorldAction::Spawn { entity, region } => {
                if self.entities.contains_key(entity) {
                    return Err(Rejection::EntityExists);
                }
                if !self.regions.contains_key(region) {
                    return Err(Rejection::UnknownRegion);
                }
                self.entities.insert(*entity, Entity { region: region.clone(), journey: None });
                Ok(())
            }
            WorldAction::Travel { entity, to } => {
                let e = self.entities.get(entity).ok_or(Rejection::UnknownEntity)?;
                if e.journey.is_some() {
                    return Err(Rejection::NotIdle);
                }
                let ticks = self.travel_ticks(&e.region, to).ok_or(Rejection::NotLinked)?;
                let arrive_tick = self.tick.checked_add(u64::from(ticks)).expect("arrive_tick overflow");
                let e = self.entities.get_mut(entity).expect("checked above");
                e.journey = Some(Journey { to: to.clone(), arrive_tick });
                Ok(())
            }
        }
    }

    /// Travel time of the direct link `from -> to`, if there is one.
    pub fn travel_ticks(&self, from: &RegionId, to: &RegionId) -> Option<u32> {
        self.regions.get(from)?.links.get(to).copied()
    }

    /// Finish every journey due this tick, in entity id order.
    fn arrivals(&mut self) {
        let tick = self.tick;
        for (id, e) in self.entities.iter_mut() {
            if e.journey.as_ref().is_some_and(|j| j.arrive_tick == tick) {
                let j = e.journey.take().expect("checked");
                let from = std::mem::replace(&mut e.region, j.to.clone());
                self.events.push(WorldEventRecord { tick, event: WorldEvent::Moved { entity: *id, from, to: j.to } });
            }
        }
    }

    /// Ids of entities currently travelling, ascending.
    pub fn travelling(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.entities.iter().filter(|(_, e)| e.journey.is_some()).map(|(id, _)| *id)
    }
}
