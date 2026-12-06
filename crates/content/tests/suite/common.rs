//! Shared helpers: parameter sizes, seeds, temp dirs.

use game_content::Params;
use std::path::PathBuf;

/// Seeds checked by the bulk tests.
pub const SEEDS: std::ops::Range<u64> = 0..200;

/// Sizes checked by the bulk tests, from the smallest legal set upward.
pub const SIZES: [Params; 4] = [
    Params { regions: 1, enemies: 1, extra_links: 0 },
    Params { regions: 2, enemies: 1, extra_links: 5 },
    Params { regions: 6, enemies: 4, extra_links: 3 },
    Params { regions: 15, enemies: 8, extra_links: 10 },
];

/// A fresh, empty directory under the system temp dir, unique per process and `name`.
pub fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("game-content-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}
