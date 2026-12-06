//! Seeded random streams, one per subsystem.
//!
//! Generator: SplitMix64 (64-bit state, `state += GAMMA; output = mix64(state)`).
//! Stream derivation: the initial state of stream `id` under global seed `seed`
//! is `mix64(mix64(seed ^ SEED_SALT) ^ mix64(id ^ STREAM_SALT))`. It depends only
//! on `(seed, id)`, so streams never affect each other: drawing from one, or
//! creating them in a different order, leaves every other sequence unchanged.

use crate::canon::{Canon, DecodeError, Reader};
use crate::canon_struct;
use crate::fixed::{Fixed, SCALE};
use crate::text::{Text, TextError, TextReader};
use std::collections::BTreeMap;

/// SplitMix64 increment (golden ratio).
pub const GAMMA: u64 = 0x9e37_79b9_7f4a_7c15;
const SEED_SALT: u64 = 0x5eed_5eed_5eed_5eed;
const STREAM_SALT: u64 = 0x57e4_a457_e4a5_7e4a;

/// SplitMix64 finalizer.
pub const fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Identifies one random stream. The registry below is the only place new
/// ids are minted; never reuse or renumber one (that changes every replay).
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct StreamId(pub u64);

impl StreamId {
    /// World simulation: weather, travel events, spawns.
    pub const WORLD: StreamId = StreamId(1);
    /// Economy: NPC market behaviour.
    pub const ECONOMY: StreamId = StreamId(2);
    /// Combat: hit, crit, turn-order ties.
    pub const COMBAT: StreamId = StreamId(3);
    /// Loot: drop-table rolls.
    pub const LOOT: StreamId = StreamId(4);
    /// Crafting: crafting outcomes.
    pub const CRAFTING: StreamId = StreamId(5);
    /// Content generation (run-time generated content only).
    pub const CONTENT: StreamId = StreamId(6);
}

impl Canon for StreamId {
    fn encode(&self, out: &mut Vec<u8>) {
        self.0.encode(out)
    }
    fn decode(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        Ok(StreamId(u64::decode(r)?))
    }
    fn schema(out: &mut String) {
        out.push_str("StreamId");
    }
}

impl Text for StreamId {
    fn write_text(&self, out: &mut String) {
        self.0.write_text(out)
    }
    fn read_text(r: &mut TextReader<'_>) -> Result<Self, TextError> {
        Ok(StreamId(u64::read_text(r)?))
    }
}

/// One SplitMix64 generator.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// Raw SplitMix64 with the given state (used for reference test vectors).
    pub const fn from_state(state: u64) -> Rng {
        Rng { state }
    }

    /// The stream `id` under global seed `seed`.
    pub const fn for_stream(seed: u64, id: StreamId) -> Rng {
        Rng { state: mix64(mix64(seed ^ SEED_SALT) ^ mix64(id.0 ^ STREAM_SALT)) }
    }

    pub const fn state(&self) -> u64 {
        self.state
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(GAMMA);
        mix64(self.state)
    }

    /// Uniform in `0..n` without modulo bias (rejects the lowest `2^64 mod n` values).
    /// Panics if `n == 0`.
    pub fn below(&mut self, n: u64) -> u64 {
        assert!(n > 0, "Rng::below(0)");
        let threshold = n.wrapping_neg() % n;
        loop {
            let x = self.next_u64();
            if x >= threshold {
                return x % n;
            }
        }
    }

    /// Uniform in `lo..=hi`. Panics if `lo > hi`.
    pub fn range_inclusive(&mut self, lo: i64, hi: i64) -> i64 {
        assert!(lo <= hi, "Rng::range_inclusive({lo}, {hi})");
        let span = (hi as i128 - lo as i128 + 1) as u128;
        if span > u64::MAX as u128 {
            return self.next_u64() as i64;
        }
        (lo as i128 + self.below(span as u64) as i128) as i64
    }

    /// True with probability `p` (clamped to 0..=1), resolved to 1/SCALE.
    pub fn chance(&mut self, p: Fixed) -> bool {
        (self.below(SCALE as u64) as i64) < p.raw()
    }

    /// Index chosen with probability proportional to its weight.
    /// `None` if the weights sum to zero. Consumes exactly one `below` draw otherwise.
    pub fn weighted(&mut self, weights: &[u32]) -> Option<usize> {
        let total: u64 = weights.iter().map(|&w| w as u64).sum();
        if total == 0 {
            return None;
        }
        let mut r = self.below(total);
        for (i, &w) in weights.iter().enumerate() {
            if r < w as u64 {
                return Some(i);
            }
            r -= w as u64;
        }
        unreachable!("r < total")
    }
}

impl Canon for Rng {
    fn encode(&self, out: &mut Vec<u8>) {
        self.state.encode(out)
    }
    fn decode(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        Ok(Rng { state: u64::decode(r)? })
    }
    fn schema(out: &mut String) {
        out.push_str("Rng");
    }
}

/// Text: the generator state as a decimal `u64`.
impl Text for Rng {
    fn write_text(&self, out: &mut String) {
        self.state.write_text(out)
    }
    fn read_text(r: &mut TextReader<'_>) -> Result<Self, TextError> {
        Ok(Rng { state: u64::read_text(r)? })
    }
}

canon_struct! {
    /// All random streams of one game, created on first use from the global seed.
    /// Part of the game state: checksummed and snapshotted with it.
    #[derive(Clone, PartialEq, Eq, Debug)]
    pub struct Streams {
        seed: u64,
        streams: BTreeMap<StreamId, Rng>,
    }
}

impl Streams {
    pub fn new(seed: u64) -> Streams {
        Streams { seed, streams: BTreeMap::new() }
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// The stream for `id`, created from `(seed, id)` on first use.
    pub fn get(&mut self, id: StreamId) -> &mut Rng {
        let seed = self.seed;
        self.streams.entry(id).or_insert_with(|| Rng::for_stream(seed, id))
    }
}
