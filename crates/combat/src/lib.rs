//! Combat front: turn-based fights.
//!
//! First version: one 1-vs-1 fight, both sides attacking every round until one
//! is defeated or the round cap is hit. Rules are in [`fight`]; state types in
//! [`state`]. Random draws come only from the COMBAT stream (`StreamId::COMBAT`).

pub mod state;

pub use state::{CombatEvent, Fight, Fighter, Outcome, Stats};

/// Name of this front.
pub const FRONT: &str = "combat";
