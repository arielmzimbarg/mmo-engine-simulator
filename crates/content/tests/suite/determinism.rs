//! Same seed => identical bytes; different seeds => different sets.

use crate::common::{SEEDS, SIZES, temp_dir};
use game_content::{Params, generate, write_dir};
use std::collections::BTreeSet;

#[test]
fn same_seed_same_bytes() {
    for params in &SIZES {
        for seed in [0, 1, 7, 12345, u64::MAX] {
            assert_eq!(generate(seed, params).to_texts(), generate(seed, params).to_texts());
        }
    }
}

#[test]
fn same_seed_same_files_on_disk() {
    let dir = temp_dir("determinism");
    let params = Params::default();
    write_dir(&generate(9, &params), &dir.join("a")).expect("write");
    write_dir(&generate(9, &params), &dir.join("b")).expect("write");
    for f in game_contracts::spec::RECORD_SPECS.iter().map(|s| s.file) {
        let a = std::fs::read(dir.join("a").join(f)).expect("read");
        let b = std::fs::read(dir.join("b").join(f)).expect("read");
        assert_eq!(a, b, "{f}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn different_seeds_differ() {
    let params = Params::default();
    // Compare without the comment line, which names the seed.
    let bodies: BTreeSet<String> = SEEDS
        .map(|seed| {
            let mut d = generate(seed, &params);
            d.regions.comments.clear();
            d.enemies.comments.clear();
            d.regions.to_text() + &d.enemies.to_text()
        })
        .collect();
    assert_eq!(bodies.len(), SEEDS.count(), "two seeds produced the same map and enemies");
}
