//! World and economy front: regions and travel (markets and the economy come later).
//!
//! - [`state`]: the data model (`WorldState`, `WorldAction`, `WorldEvent`).
//! - [`travel`]: applying actions and advancing ticks (order of a tick, rejections).
//! - [`sim`]: `game_core::Sim` over the embedded `data/sample` map, for replays.
//!
//! See CLAUDE.md before adding anything.

pub mod sim;
pub mod state;
pub mod travel;

pub use state::{Entity, Journey, RegionNode, WorldAction, WorldEvent, WorldEventRecord, WorldState};
pub use travel::Rejection;

/// Name of this front.
pub const FRONT: &str = "world";
