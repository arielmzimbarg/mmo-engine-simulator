//! All `game-core` integration tests, in one test binary (one link instead of
//! one per file keeps `cargo test` and `tools/mutants.sh` fast).

mod common;

mod canon;
mod determinism;
mod enums;
mod hand_impls;
mod numbers;
mod rng;
mod text;
