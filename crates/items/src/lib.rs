//! Items front: inventories and drop rolls.
//!
//! - [`inventory`]: slot inventory with stack limits and a carry limit ([`Inventory`]).
//!
//! Item definitions (stack size, weight) come from the contract [`Catalog`]
//! (`DataSet::items.records`); inventories store only ids and counts.

pub mod inventory;

pub use inventory::{Catalog, InvError, Inventory, Stack};

/// Name of this front.
pub const FRONT: &str = "items";
