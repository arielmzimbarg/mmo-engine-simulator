//! Replays of fights, in `game_core`'s replay format (`Replay<Order>`, its
//! text form, `ReplayError`): thin wrappers over
//! `game_core::replay::{record_from, verify_from}`, which start from the
//! given fight (`Sim::new(seed)` cannot build one: it needs the fighters).
//!
//! One tick is one round: [`Fight::play_round`] with that tick's orders. A
//! round that is refused (bad orders, fight over) changes nothing, so it
//! replays identically (as the world ignores invalid actions).

use crate::state::{Fight, Order};
use game_core::replay::{self, Replay, ReplayError};

/// Play `rounds` (the orders of each round) from `initial` and record them.
/// `seed` is the game's global seed, written in the replay header for
/// reference; the fight itself is determined by `initial`.
pub fn record(seed: u64, initial: Fight, rounds: &[Vec<Order>]) -> (Fight, Replay<Order>) {
    replay::record_from(seed, initial, rounds, tick)
}

/// Re-play `replay` from `initial`, checking the schema, the starting state,
/// and the checksum after every round. Returns the final fight.
pub fn verify(initial: Fight, replay: &Replay<Order>) -> Result<Fight, ReplayError> {
    replay::verify_from(initial, replay, tick)
}

/// One round; a refused round changes nothing.
fn tick(fight: &mut Fight, orders: &[Order]) {
    let _refused = fight.play_round(orders);
}
