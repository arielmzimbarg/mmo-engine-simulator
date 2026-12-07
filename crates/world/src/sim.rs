//! [`Sim`] for replays, and the world's setup.
//!
//! A world is built from a seed and a [`WorldSetup`]: a data set plus
//! [`WorldRules`]. `<WorldState as Sim>::new(seed, &setup)` builds it, and
//! `game_core::replay::record` / `verify` take the setup too. A replay records
//! the setup as two named fingerprints ([`setup_parts`]), and `verify` refuses
//! a setup whose fingerprints differ (`ReplayError::SetupMismatch`) before
//! running a tick, naming the part that differs:
//! - `data`: [`data_hash`], over every record of every file, so a change to any
//!   record (even in a file the world doesn't read) is a different data set;
//! - `rules`: [`rules_hash`], over the rules' canonical encoding, so a change to
//!   any rule is different rules.
//!
//! ```text
//! setup data=08d3147989ae01d3 rules=...
//! ```
//!
//! The `data/sample` files are embedded at compile time ([`sample_data`]) for
//! [`WorldSetup::sample`], the setup of tests and examples. Replays don't depend
//! on them unless they were recorded with that setup.

use crate::rules::{SetupError, WorldRules};
use crate::state::{WorldAction, WorldState};
use game_contracts::dataset::DataSet;
use game_core::Sim;
use game_core::canon::to_bytes;
use game_core::hash::{Fnv64, fnv64};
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

/// What a world is built from besides the seed: the world's `Sim::Setup`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct WorldSetup {
    pub data: DataSet,
    pub rules: WorldRules,
}

impl WorldSetup {
    /// The sample data and the default rules.
    pub fn sample() -> WorldSetup {
        WorldSetup { data: sample_data(), rules: WorldRules::default() }
    }

    /// A fresh world at tick 0, or why this setup can't build one. `Sim::new`
    /// does the same but panics on an invalid setup.
    pub fn build(&self, seed: u64) -> Result<WorldState, SetupError> {
        WorldState::from_data_with(seed, &self.data, &self.rules)
    }
}

/// Fingerprint of a data set: FNV-1a 64 over the canonical text of every file
/// (in file-name order, each preceded by its name), **without the comment
/// lines**. Equal for equal records, however the files were formatted or
/// commented; any change to a record, in any file, changes it.
pub fn data_hash(data: &DataSet) -> u64 {
    let mut d = data.clone();
    d.items.comments.clear();
    d.drops.comments.clear();
    d.enemies.comments.clear();
    d.characters.comments.clear();
    d.recipes.comments.clear();
    d.regions.comments.clear();
    d.prices.comments.clear();
    let mut h = Fnv64::new();
    for (file, text) in d.to_texts() {
        h.write(file.as_bytes());
        h.write(&[0]);
        h.write(text.as_bytes());
        h.write(&[0]);
    }
    h.finish()
}

/// Fingerprint of the rules: FNV-1a 64 over their canonical encoding.
pub fn rules_hash(rules: &WorldRules) -> u64 {
    fnv64(&to_bytes(rules))
}

/// The setup's named fingerprints (`Sim::setup_parts`), in this order:
/// `data` ([`data_hash`]) and `rules` ([`rules_hash`]).
pub fn setup_parts(setup: &WorldSetup) -> Vec<(&'static str, u64)> {
    vec![("data", data_hash(&setup.data)), ("rules", rules_hash(&setup.rules))]
}

impl Sim for WorldState {
    type Action = WorldAction;
    type Setup = WorldSetup;

    /// A fresh world built from `setup`. Panics if the setup is invalid; use
    /// [`WorldSetup::build`] to get the error instead.
    fn new(seed: u64, setup: &WorldSetup) -> Self {
        setup.build(seed).unwrap_or_else(|e| panic!("invalid world setup: {e:?}"))
    }

    /// [`setup_parts`]: `data` and `rules`.
    fn setup_parts(setup: &WorldSetup) -> Vec<(&'static str, u64)> {
        setup_parts(setup)
    }

    /// `step`; the returned events stay readable in `tick_events` until the
    /// next tick and are covered by the checksum.
    fn tick(&mut self, actions: &[WorldAction]) {
        let _events = self.step(actions);
    }
}
