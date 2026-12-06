//! Shared deterministic foundation for every front.
//!
//! - [`rng`]: seeded random streams, one per subsystem.
//! - [`fixed`]: the one fixed-point type ([`Fixed`], scale 10 000).
//! - [`money`]: integer money in cents ([`Money`]).
//! - [`canon`]: canonical encoding, [`canon_struct!`] and [`canon_enum!`] for state types.
//! - [`hash`]: FNV-1a and the state [`Checksum`].
//! - [`text`]: canonical readable text of values (replay actions).
//! - [`snapshot`]: snapshot and restore of a whole state.
//! - [`replay`]: the [`Sim`] trait and the replay format.

pub mod canon;
pub mod fixed;
pub mod hash;
pub mod money;
pub mod replay;
pub mod rng;
pub mod snapshot;
pub mod text;

pub use canon::Canon;
pub use fixed::Fixed;
pub use hash::Checksum;
pub use money::Money;
pub use replay::{Replay, Sim};
pub use rng::{Rng, StreamId, Streams};
pub use snapshot::Snapshot;
pub use text::Text;
