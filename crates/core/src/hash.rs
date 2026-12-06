//! FNV-1a 64-bit hashing and the state [`Checksum`].
//!
//! FNV-1a is not cryptographic. It is used to detect desyncs and corruption,
//! and to fingerprint schemas: simple, specified, and identical on every platform.

use crate::canon::{self, Canon};
use std::fmt;

/// FNV-1a 64 offset basis.
pub const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
/// FNV-1a 64 prime.
pub const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// Streaming FNV-1a 64 hasher.
#[derive(Clone, Debug)]
pub struct Fnv64(u64);

impl Fnv64 {
    pub const fn new() -> Self {
        Fnv64(FNV_OFFSET)
    }

    pub fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= b as u64;
            self.0 = self.0.wrapping_mul(FNV_PRIME);
        }
    }

    pub fn finish(&self) -> u64 {
        self.0
    }
}

impl Default for Fnv64 {
    fn default() -> Self {
        Self::new()
    }
}

/// FNV-1a 64 of a byte slice.
pub fn fnv64(bytes: &[u8]) -> u64 {
    let mut h = Fnv64::new();
    h.write(bytes);
    h.finish()
}

/// Checksum of a whole state: FNV-1a 64 over its canonical encoding
/// (fields in declaration order, see [`crate::canon`]).
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Checksum(pub u64);

impl Checksum {
    pub fn of<T: Canon>(value: &T) -> Checksum {
        Checksum(fnv64(&canon::to_bytes(value)))
    }

    /// Parse exactly 16 lowercase hex digits (the `Display` form).
    pub fn parse_hex(s: &str) -> Option<Checksum> {
        parse_hex16(s).map(Checksum)
    }
}

impl fmt::Display for Checksum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

/// Parse exactly 16 lowercase hex digits.
pub fn parse_hex16(s: &str) -> Option<u64> {
    if s.len() != 16 || !s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return None;
    }
    u64::from_str_radix(s, 16).ok()
}
