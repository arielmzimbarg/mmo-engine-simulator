//! Shared data contracts: the types every front exchanges, and their text files.
//!
//! See `docs/contracts.md`. **Any change to a contract bumps [`CONTRACTS_VERSION`].**

pub mod error;
pub mod ids;
pub mod spec;
pub mod types;

pub use error::ContractError;
pub use ids::*;
pub use types::*;

/// Contract version. Every data file declares it in its header
/// (`contracts <version> <kind>`) and files with another version are rejected.
pub const CONTRACTS_VERSION: u32 = 0;
