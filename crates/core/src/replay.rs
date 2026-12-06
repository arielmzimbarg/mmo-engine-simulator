//! The simulation trait and the replay format.
//!
//! A replay is: the global seed, the schema hash of the state, the checksum of
//! the initial state, and for every tick the actions applied in that tick and the
//! checksum of the full state after it. Re-running a replay must reproduce every
//! checksum; [`verify`] reports the first tick that differs.
//!
//! Text format (version 1), one item per line, `\n` line endings:
//!
//! ```text
//! replay 1
//! seed 42
//! schema 0123456789abcdef
//! start 0123456789abcdef
//! tick 1 0123456789abcdef
//! tick 2 0123456789abcdef 0a0b0c 01
//! ```
//!
//! `tick <n> <checksum> <action>...`: ticks are numbered from 1 with no gaps; each
//! action is the lowercase hex of its canonical encoding. Checksums are 16 hex digits.

use crate::canon::{self, Canon, schema_hash};
use crate::hash::{Checksum, parse_hex16};
use std::fmt;

/// A deterministic simulation. The whole state, including its random
/// [`crate::Streams`], is the `Canon` value, so checksum and snapshot cover it all.
pub trait Sim: Canon {
    type Action: Canon + Clone + PartialEq + fmt::Debug;

    /// Initial state for a global seed.
    fn new(seed: u64) -> Self;

    /// Advance one tick, applying `actions` in order.
    fn tick(&mut self, actions: &[Self::Action]);
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TickRecord<A> {
    pub actions: Vec<A>,
    /// Checksum of the state after this tick.
    pub checksum: Checksum,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Replay<A> {
    pub seed: u64,
    pub schema: u64,
    pub start: Checksum,
    /// `ticks[i]` is tick number `i + 1`.
    pub ticks: Vec<TickRecord<A>>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ReplayError {
    SchemaMismatch { expected: u64, found: u64 },
    /// Tick 0 is the initial state.
    Divergence { tick: u64, expected: Checksum, actual: Checksum },
}

impl fmt::Display for ReplayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReplayError::SchemaMismatch { expected, found } => {
                write!(f, "replay schema {found:016x} does not match state schema {expected:016x}")
            }
            ReplayError::Divergence { tick, expected, actual } => {
                write!(f, "diverged at tick {tick}: replay has {expected}, re-run gives {actual}")
            }
        }
    }
}

impl std::error::Error for ReplayError {}

/// Run a fresh simulation over `inputs` (one action list per tick) and record it.
pub fn record<S: Sim>(seed: u64, inputs: &[Vec<S::Action>]) -> (S, Replay<S::Action>) {
    let mut sim = S::new(seed);
    let start = Checksum::of(&sim);
    let mut ticks = Vec::with_capacity(inputs.len());
    for actions in inputs {
        sim.tick(actions);
        ticks.push(TickRecord { actions: actions.clone(), checksum: Checksum::of(&sim) });
    }
    (sim, Replay { seed, schema: schema_hash::<S>(), start, ticks })
}

/// Re-run a replay from its seed, checking the checksum after every tick.
/// Returns the final state.
pub fn verify<S: Sim>(replay: &Replay<S::Action>) -> Result<S, ReplayError> {
    let expected = schema_hash::<S>();
    if replay.schema != expected {
        return Err(ReplayError::SchemaMismatch { expected, found: replay.schema });
    }
    let mut sim = S::new(replay.seed);
    let actual = Checksum::of(&sim);
    if actual != replay.start {
        return Err(ReplayError::Divergence { tick: 0, expected: replay.start, actual });
    }
    for (i, rec) in replay.ticks.iter().enumerate() {
        sim.tick(&rec.actions);
        let actual = Checksum::of(&sim);
        if actual != rec.checksum {
            return Err(ReplayError::Divergence { tick: i as u64 + 1, expected: rec.checksum, actual });
        }
    }
    Ok(sim)
}

/// Parse error with a 1-based line number.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ReplayParseError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ReplayParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ReplayParseError {}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.is_empty() || !s.len().is_multiple_of(2) {
        return None;
    }
    if !s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

impl<A: Canon> Replay<A> {
    pub fn to_text(&self) -> String {
        let mut s = format!(
            "replay 1\nseed {}\nschema {:016x}\nstart {}\n",
            self.seed, self.schema, self.start
        );
        for (i, t) in self.ticks.iter().enumerate() {
            s.push_str(&format!("tick {} {}", i + 1, t.checksum));
            for a in &t.actions {
                s.push(' ');
                s.push_str(&hex(&canon::to_bytes(a)));
            }
            s.push('\n');
        }
        s
    }

    pub fn from_text(text: &str) -> Result<Replay<A>, ReplayParseError> {
        let err = |line: usize, m: String| ReplayParseError { line, message: m };
        let Some(body) = text.strip_suffix('\n') else {
            return Err(err(text.lines().count().max(1), "file must end with a newline".into()));
        };
        let lines: Vec<&str> = body.split('\n').collect();
        let header = |n: usize, key: &str| -> Result<&str, ReplayParseError> {
            let line = lines.get(n - 1).ok_or_else(|| err(n, format!("missing `{key}` line")))?;
            line.strip_prefix(key)
                .and_then(|r| r.strip_prefix(' '))
                .ok_or_else(|| err(n, format!("expected `{key} ...`, found `{line}`")))
        };
        if header(1, "replay")? != "1" {
            return Err(err(1, "unsupported replay version (expected `replay 1`)".into()));
        }
        let seed_s = header(2, "seed")?;
        let seed = seed_s
            .parse::<u64>()
            .ok()
            .filter(|v| v.to_string() == seed_s)
            .ok_or_else(|| err(2, format!("bad seed `{seed_s}`")))?;
        let schema = parse_hex16(header(3, "schema")?)
            .ok_or_else(|| err(3, "schema must be 16 lowercase hex digits".into()))?;
        let start = Checksum::parse_hex(header(4, "start")?)
            .ok_or_else(|| err(4, "start checksum must be 16 lowercase hex digits".into()))?;
        let mut ticks = Vec::new();
        for (i, line) in lines.iter().enumerate().skip(4) {
            let n = i + 1;
            let want = ticks.len() + 1;
            let mut parts = line.split(' ');
            if parts.next() != Some("tick") {
                return Err(err(n, format!("expected `tick {want} ...`")));
            }
            let num = parts.next().unwrap_or("");
            if num != want.to_string() {
                return Err(err(n, format!("expected tick number {want}, found `{num}`")));
            }
            let checksum = parts
                .next()
                .and_then(Checksum::parse_hex)
                .ok_or_else(|| err(n, "tick checksum must be 16 lowercase hex digits".into()))?;
            let mut actions = Vec::new();
            for (k, tok) in parts.enumerate() {
                let bytes = unhex(tok).ok_or_else(|| err(n, format!("action {} is not hex", k + 1)))?;
                let a = canon::from_bytes::<A>(&bytes)
                    .map_err(|e| err(n, format!("action {}: {e}", k + 1)))?;
                actions.push(a);
            }
            ticks.push(TickRecord { actions, checksum });
        }
        Ok(Replay { seed, schema, start, ticks })
    }
}
