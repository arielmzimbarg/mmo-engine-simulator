//! Stress tests for the world (and the core replay and snapshot code it uses).
//! All are `#[ignore]`d so the normal suite stays fast; run them with
//! `crates/world/stress.sh`, which caps the whole run at 10 minutes. Each test
//! also has its own time budget and stops early when it runs out. A failing
//! test is a finding: see `docs/stress-report.md`.

mod common;

mod robustness;
mod scale;
