//! Items front: inventories and drop rolls.
//!
//! - [`inventory`]: slot inventory with stack limits and a carry limit ([`Inventory`]).
//! - [`drops`]: rolling a [`game_contracts::DropTable`] on the `LOOT` stream ([`roll_drops`]).
//!
//! Item definitions (stack size, weight) come from the contract [`Catalog`]
//! (`DataSet::items.records`); inventories store only ids and counts.

pub mod drops;
pub mod inventory;

pub use drops::{roll_drops, roll_loot};
pub use inventory::{Catalog, InvError, Inventory, Stack};

/// Name of this front.
pub const FRONT: &str = "items";
