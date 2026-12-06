//! World and economy front: regions and travel (markets and the economy come later).
//!
//! - [`state`]: the data model (`WorldState`, `WorldAction`, `WorldEvent`).
//!
//! See CLAUDE.md before adding anything.

pub mod state;

pub use state::{Entity, Journey, RegionNode, WorldAction, WorldEvent, WorldEventRecord, WorldState};

/// Name of this front.
pub const FRONT: &str = "world";
