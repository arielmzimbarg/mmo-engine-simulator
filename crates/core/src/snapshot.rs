//! Snapshot and restore of a whole state.
//!
//! Byte layout (all integers little-endian):
//!
//! | bytes | field |
//! |---|---|
//! | 8 | magic `b"GSNAP\0\0\x01"` (format version 1) |
//! | 8 | schema hash of the state type ([`crate::canon::schema_hash`]) |
//! | 8 | payload length `n` |
//! | n | payload: canonical encoding of the state |
//! | 8 | checksum: FNV-1a 64 of the payload (equals [`Checksum::of`] the state) |
//!
//! Restore checks every field and rejects any mismatch, truncation or trailing byte.

use crate::canon::{self, Canon, DecodeError, schema_hash};
use crate::hash::{Checksum, fnv64};
use std::fmt;

pub const SNAPSHOT_MAGIC: [u8; 8] = *b"GSNAP\0\0\x01";

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Snapshot {
    bytes: Vec<u8>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SnapshotError {
    BadMagic,
    SchemaMismatch { expected: u64, found: u64 },
    Truncated,
    TrailingBytes,
    ChecksumMismatch { stored: Checksum, actual: Checksum },
    Decode(DecodeError),
}

impl fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SnapshotError::BadMagic => write!(f, "not a snapshot (bad magic)"),
            SnapshotError::SchemaMismatch { expected, found } => {
                write!(f, "snapshot schema {found:016x} does not match state schema {expected:016x}")
            }
            SnapshotError::Truncated => write!(f, "snapshot truncated"),
            SnapshotError::TrailingBytes => write!(f, "snapshot has trailing bytes"),
            SnapshotError::ChecksumMismatch { stored, actual } => {
                write!(f, "snapshot checksum {stored} but payload hashes to {actual}")
            }
            SnapshotError::Decode(e) => write!(f, "snapshot payload: {e}"),
        }
    }
}

impl std::error::Error for SnapshotError {}

impl Snapshot {
    pub fn take<T: Canon>(state: &T) -> Snapshot {
        let payload = canon::to_bytes(state);
        let mut bytes = Vec::with_capacity(payload.len() + 32);
        bytes.extend_from_slice(&SNAPSHOT_MAGIC);
        bytes.extend_from_slice(&schema_hash::<T>().to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        bytes.extend_from_slice(&payload);
        bytes.extend_from_slice(&fnv64(&payload).to_le_bytes());
        Snapshot { bytes }
    }

    pub fn restore<T: Canon>(&self) -> Result<T, SnapshotError> {
        let b = &self.bytes;
        let word = |at: usize| -> Result<u64, SnapshotError> {
            let s = b.get(at..at + 8).ok_or(SnapshotError::Truncated)?;
            Ok(u64::from_le_bytes(s.try_into().expect("8 bytes")))
        };
        if b.get(0..8).ok_or(SnapshotError::Truncated)? != SNAPSHOT_MAGIC {
            return Err(SnapshotError::BadMagic);
        }
        let expected = schema_hash::<T>();
        let found = word(8)?;
        if found != expected {
            return Err(SnapshotError::SchemaMismatch { expected, found });
        }
        let len = usize::try_from(word(16)?).map_err(|_| SnapshotError::Truncated)?;
        let end = 24usize.checked_add(len).ok_or(SnapshotError::Truncated)?;
        let payload = b.get(24..end).ok_or(SnapshotError::Truncated)?;
        let stored = Checksum(word(end)?);
        if b.len() != end + 8 {
            return Err(SnapshotError::TrailingBytes);
        }
        let actual = Checksum(fnv64(payload));
        if stored != actual {
            return Err(SnapshotError::ChecksumMismatch { stored, actual });
        }
        canon::from_bytes(payload).map_err(SnapshotError::Decode)
    }

    /// Checksum of the captured state (stored in the trailer).
    pub fn checksum(&self) -> Checksum {
        let n = self.bytes.len();
        Checksum(u64::from_le_bytes(self.bytes[n - 8..].try_into().expect("8 bytes")))
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Wrap raw bytes (e.g. read from disk). Validated on [`Snapshot::restore`].
    pub fn from_bytes(bytes: Vec<u8>) -> Snapshot {
        Snapshot { bytes }
    }
}
