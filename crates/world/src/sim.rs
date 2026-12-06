//! [`Sim`] for replays.
//!
//! `Sim::new(seed)` takes no data, so the world needs a fixed map. Choice: the
//! `data/sample` files are embedded at compile time (`include_str!`) and loaded
//! through the strict contracts loader, so `<WorldState as Sim>::new(seed)` is
//! always the sample map. Replays therefore depend on the sample regions: editing
//! `data/sample/regions.txt` changes replay checksums (the schema hash does not
//! change, the start checksum does, and `verify` reports divergence at tick 0).
//! Games over other data use [`WorldState::from_regions`] directly; when replays over
//! arbitrary data are needed, the data (or its hash) belongs in the replay header,
//! which is a `game-core` change.

use crate::state::{WorldAction, WorldState};
use game_contracts::dataset::DataSet;
use game_core::Sim;
use std::collections::BTreeMap;

/// The embedded `data/sample` files, by file name.
const SAMPLE: [(&str, &str); 7] = [
    ("characters.txt", include_str!("../../../data/sample/characters.txt")),
    ("drops.txt", include_str!("../../../data/sample/drops.txt")),
    ("enemies.txt", include_str!("../../../data/sample/enemies.txt")),
    ("items.txt", include_str!("../../../data/sample/items.txt")),
    ("prices.txt", include_str!("../../../data/sample/prices.txt")),
    ("recipes.txt", include_str!("../../../data/sample/recipes.txt")),
    ("regions.txt", include_str!("../../../data/sample/regions.txt")),
];

/// The sample data set (validated; panics if the embedded files are invalid,
/// which the contracts tests already rule out).
pub fn sample_data() -> DataSet {
    let texts: BTreeMap<&str, String> = SAMPLE.iter().map(|(f, t)| (*f, (*t).to_string())).collect();
    DataSet::from_texts(&texts).unwrap_or_else(|e| panic!("embedded data/sample is invalid: {e:?}"))
}

impl Sim for WorldState {
    type Action = WorldAction;

    /// The sample map at tick 0.
    fn new(seed: u64) -> Self {
        WorldState::from_regions(seed, sample_data().regions.records.values())
    }

    fn tick(&mut self, actions: &[WorldAction]) {
        self.step(actions);
    }
}
