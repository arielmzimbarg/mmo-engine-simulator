//! World state: the data model. Every type here is checksummed and snapshotted
//! (declared with `canon_struct!` / `canon_enum!`).
//!
//! Travel model: an entity is always *in* a region. While it travels, `region`
//! stays the origin and `journey` holds the destination and arrival tick; on
//! arrival `region` becomes the destination and `journey` is cleared.

use game_contracts::{EntityId, EventRecord, GameEvent, RegionId};
use game_core::{Streams, canon_enum, canon_struct};
use std::collections::BTreeMap;

canon_struct! {
    /// One region of the map, as the world simulation needs it.
    /// Built from the contracts `Region`; more fields (markets, tax) go here later.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct RegionNode {
        /// Destination -> travel time (ticks, >= 1). Two-way: the destination
        /// lists this region back with the same time.
        pub links: BTreeMap<RegionId, u32>,
    }
}

canon_struct! {
    /// A trip in progress.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct Journey {
        pub to: RegionId,
        /// Tick at whose start the entity arrives (> the tick it left).
        pub arrive_tick: u64,
    }
}

canon_struct! {
    /// A runtime entity (character, later NPC trader) as the world sees it.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct Entity {
        /// Current region (the origin while a journey is in progress).
        pub region: RegionId,
        /// `None` = idle.
        pub journey: Option<Journey>,
    }
}

canon_enum! {
    /// Something the world simulation produced. Mirrors the world's subset of
    /// the contracts [`GameEvent`] (which has no `Canon` impl, so it cannot be
    /// stored in state directly); convert with [`WorldEvent::to_game_event`].
    /// Append variants only.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub enum WorldEvent {
        /// An entity finished travelling between linked regions.
        Moved { entity: EntityId, from: RegionId, to: RegionId },
    }
}

impl WorldEvent {
    pub fn to_game_event(&self) -> GameEvent {
        match self {
            WorldEvent::Moved { entity, from, to } => {
                GameEvent::Moved { entity: *entity, from: from.clone(), to: to.clone() }
            }
        }
    }
}

canon_struct! {
    /// One event and the tick it happened in.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct WorldEventRecord {
        pub tick: u64,
        pub event: WorldEvent,
    }
}

impl WorldEventRecord {
    /// As a contracts event-log line (`events.txt`).
    pub fn to_event_record(&self) -> EventRecord {
        EventRecord { tick: self.tick, event: self.event.to_game_event() }
    }
}

canon_enum! {
    /// Input to the world simulation. Append variants only (tags are positions).
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub enum WorldAction {
        /// Place a new entity, idle, in `region`.
        Spawn { entity: EntityId, region: RegionId },
        /// Start travelling from the entity's current region to a linked `to`.
        Travel { entity: EntityId, to: RegionId },
    }
}

canon_struct! {
    /// The whole world simulation state.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct WorldState {
        /// Ticks completed; the first `tick()` makes it 1.
        pub tick: u64,
        /// Random streams; the world draws only from `StreamId::WORLD`
        /// (travel itself draws nothing yet).
        pub streams: Streams,
        /// The region graph.
        pub regions: BTreeMap<RegionId, RegionNode>,
        pub entities: BTreeMap<EntityId, Entity>,
        /// Every event produced, in order (ticks never decrease).
        pub events: Vec<WorldEventRecord>,
    }
}
