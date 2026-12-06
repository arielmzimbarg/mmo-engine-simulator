//! Drop rolls (`docs/contracts.md`, drops.txt).
//!
//! A table is rolled `rolls` times. Each roll makes one weighted draw over
//! `[entry 0, entry 1, ..., entry n-1, nothing]` with the entries' weights and
//! `nothing_weight` (so the chance of an entry is
//! `weight / (sum of entry weights + nothing_weight)`), via [`Rng::weighted`].
//! If an entry is picked, a second draw gives the quantity, uniform in
//! `min_qty..=max_qty` via [`Rng::range_inclusive`] (drawn even when
//! `min_qty == max_qty`, so the draw count per roll depends only on the pick).

use game_contracts::{DropTable, ItemId};
use game_core::{Rng, StreamId, Streams};

/// Roll `table` with `rng` (which must be the `LOOT` stream; see [`roll_loot`]).
/// Returns one `(item, qty)` per roll that dropped something, in roll order;
/// the same item may appear more than once (no merging).
pub fn roll_drops(table: &DropTable, rng: &mut Rng) -> Vec<(ItemId, u32)> {
    let mut weights: Vec<u32> = table.entries.iter().map(|e| e.weight).collect();
    weights.push(table.nothing_weight);
    let mut out = Vec::new();
    for _ in 0..table.rolls {
        let Some(i) = rng.weighted(&weights) else {
            continue;
        };
        let Some(e) = table.entries.get(i) else {
            continue;
        }; // i == len: nothing
        let qty = rng.range_inclusive(i64::from(e.min_qty), i64::from(e.max_qty));
        let qty = u32::try_from(qty).expect("qty within min_qty..=max_qty");
        out.push((e.item.clone(), qty));
    }
    out
}

/// Roll `table` on the game's `LOOT` stream.
pub fn roll_loot(table: &DropTable, streams: &mut Streams) -> Vec<(ItemId, u32)> {
    roll_drops(table, streams.get(StreamId::LOOT))
}
