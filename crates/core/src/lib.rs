//! Shared deterministic foundation for every front.
//!
//! - [`rng`]: seeded random streams, one per subsystem.
//! - [`fixed`]: the one fixed-point type ([`Fixed`], scale 10 000).
//! - [`money`]: integer money in cents ([`Money`]).
//! - [`canon`]: canonical encoding and [`canon_struct!`] for state structs.
//! - [`hash`]: FNV-1a and the state [`Checksum`].
//! - [`snapshot`]: snapshot and restore of a whole state.
//! - [`replay`]: the [`Sim`] trait and the replay format.

pub mod canon;
pub mod hash;

pub use canon::Canon;
pub use hash::Checksum;
