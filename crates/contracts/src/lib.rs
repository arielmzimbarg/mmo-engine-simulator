//! Shared data contracts: the types every front exchanges, and their text files.
//!
//! See `docs/contracts.md`. **Any change to a contract bumps [`CONTRACTS_VERSION`].**

pub mod dataset;
pub mod error;
pub mod events;
pub mod fmt;
pub mod fmt_cli;
pub mod format;
pub mod ids;
pub mod records;
pub mod spec;
pub mod types;

pub use error::ContractError;
pub use ids::*;
pub use types::*;

/// Contract version. Every data file declares it in its header
/// (`contracts <version> <kind>`) and files with another version are rejected.
pub const CONTRACTS_VERSION: u32 = 0;
