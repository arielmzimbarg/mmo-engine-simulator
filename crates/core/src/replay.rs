//! The simulation trait and the replay format.
//!
//! A replay is: the global seed, the schema hash of the state, the named
//! fingerprints of the setup the simulation was built from ([`Sim::setup_parts`]),
//! the checksum of the initial state, and for every tick the actions applied in
//! that tick and the checksum of the full state after it. Re-running a replay
//! must reproduce every checksum; [`verify`] reports the first tick that
//! differs, and refuses a setup whose fingerprints differ before running
//! anything, naming the parts that differ.
//!
//! [`record`] and [`verify`] build the initial state with [`Sim::new`].
//! [`record_from`] and [`verify_from`] do the same from a given initial state
//! and tick function, for states `Sim::new` cannot build (a fight needs its
//! fighters); `record`/`verify` are wrappers around them. The caller names the
//! setup fingerprints, for what the ticks depend on besides the state (a
//! fight's rule constants), and they are recorded and checked the same way.
//!
//! Text format (version 4), one item per line, `\n` line endings:
//!
//! ```text
//! replay 4
//! seed 42
//! schema 0123456789abcdef
//! setup data=0123456789abcdef rules=0123456789abcdef
//! start 0123456789abcdef
//! tick 1 0123456789abcdef
//! tick 2 0123456789abcdef
//!   Transfer{from=1 to=2 amount=500}
//!   Shock{n=2}
//! ```
//!
//! `setup name=hash ...`: [`Sim::setup_parts`] of the setup the replay was
//! recorded with, in the simulation's order, separated by single spaces; just
//! `setup` when there are none. Names are `a-z` then `a-z`, `0-9` or `_`, each
//! at most once; hashes are 16 lowercase hex digits.
//!
//! Older files are refused with an error that says why: version 2 has no
//! `setup` line (the setup it was made with is unknown, and guessing it would
//! defeat the check), and version 3 has one unnamed fingerprint, which can't say
//! which part differs. Both would also fail the schema check of any simulation
//! that changed since.
//!
//! `tick <n> <checksum>`: ticks are numbered from 1 with no gaps; checksums are
//! 16 lowercase hex digits. The actions applied in a tick follow its line, one
//! per line, indented by exactly two spaces, in the canonical [`Text`] form that
//! `canon_enum!` generates (see [`crate::text`]).

use crate::canon::{Canon, schema_hash};
use crate::hash::{Checksum, parse_hex16};
use crate::text::{self, Text};
use std::collections::BTreeSet;
use std::fmt;

/// A deterministic simulation. The whole state, including its random
/// [`crate::Streams`], is the `Canon` value, so checksum and snapshot cover it all.
pub trait Sim: Canon {
    type Action: Canon + Text + Clone + PartialEq + fmt::Debug;

    /// Everything besides the seed that the initial state is built from (data
    /// files, options). `()` for a simulation that needs nothing.
    type Setup;

    /// Initial state for a global seed and a setup.
    fn new(seed: u64, setup: &Self::Setup) -> Self;

    /// Named fingerprints of the parts of a setup (e.g. `data` and `rules`),
    /// recorded in replays, always in the same order. Equal setups must give
    /// equal fingerprints; any difference that changes the simulation must
    /// change at least one. Names: `a-z`, then `a-z`, `0-9` or `_`; each at most
    /// once. Empty for a simulation without a setup.
    fn setup_parts(setup: &Self::Setup) -> Vec<(&'static str, u64)>;

    /// Advance one tick, applying `actions` in order.
    fn tick(&mut self, actions: &[Self::Action]);
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TickRecord<A> {
    pub actions: Vec<A>,
    /// Checksum of the state after this tick.
    pub checksum: Checksum,
}

/// One named fingerprint of a setup (see [`Sim::setup_parts`]).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SetupPart {
    pub name: String,
    pub hash: u64,
}

/// A setup part whose fingerprint differs between the replay and the setup
/// given to [`verify`]; `None` where one side has no part of that name.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SetupDiff {
    pub name: String,
    pub recorded: Option<u64>,
    pub given: Option<u64>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Replay<A> {
    pub seed: u64,
    pub schema: u64,
    /// [`Sim::setup_parts`] of the setup it was recorded with, in that order.
    pub setup: Vec<SetupPart>,
    pub start: Checksum,
    /// `ticks[i]` is tick number `i + 1`.
    pub ticks: Vec<TickRecord<A>>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ReplayError {
    SchemaMismatch { expected: u64, found: u64 },
    /// The setup given to `verify` is not the one the replay was recorded with:
    /// every part that differs, in the replay's order, then parts only the
    /// given setup has.
    SetupMismatch { parts: Vec<SetupDiff> },
    /// Tick 0 is the initial state.
    Divergence { tick: u64, expected: Checksum, actual: Checksum },
}

impl fmt::Display for ReplayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReplayError::SchemaMismatch { expected, found } => {
                write!(f, "replay schema {found:016x} does not match state schema {expected:016x}")
            }
            ReplayError::SetupMismatch { parts } => {
                let hex = |h: &Option<u64>| h.map_or("none".to_string(), |h| format!("{h:016x}"));
                let parts: Vec<String> = parts
                    .iter()
                    .map(|p| format!("{} (replay {}, given {})", p.name, hex(&p.recorded), hex(&p.given)))
                    .collect();
                write!(f, "the setup differs from the replay's: {}", parts.join(", "))
            }
            ReplayError::Divergence { tick, expected, actual } => {
                write!(f, "diverged at tick {tick}: replay has {expected}, re-run gives {actual}")
            }
        }
    }
}

impl std::error::Error for ReplayError {}

/// Run a fresh simulation over `inputs` (one action list per tick) and record it.
pub fn record<S: Sim>(seed: u64, setup: &S::Setup, inputs: &[Vec<S::Action>]) -> (S, Replay<S::Action>) {
    record_from(seed, &S::setup_parts(setup), S::new(seed, setup), inputs, S::tick)
}

/// [`record`] for a state that `Sim::new` cannot build (e.g. a fight, which
/// needs its fighters): start from `initial`, advance with `tick`. `seed` is
/// written in the header for reference. `setup` names the fingerprints of
/// whatever the ticks depend on besides the state (data, rules), as
/// [`Sim::setup_parts`] does; [`verify_from`] checks them. Panics on a bad or
/// repeated part name.
pub fn record_from<S: Canon, A: Clone>(
    seed: u64,
    setup: &[(&str, u64)],
    initial: S,
    inputs: &[Vec<A>],
    mut tick: impl FnMut(&mut S, &[A]),
) -> (S, Replay<A>) {
    if let Err(what) = check_part_names(setup.iter().map(|(n, _)| *n)) {
        panic!("setup parts: {what}");
    }
    let setup = setup.iter().map(|(name, hash)| SetupPart { name: name.to_string(), hash: *hash }).collect();
    let mut sim = initial;
    let start = Checksum::of(&sim);
    let mut ticks = Vec::with_capacity(inputs.len());
    for actions in inputs {
        tick(&mut sim, actions);
        ticks.push(TickRecord { actions: actions.clone(), checksum: Checksum::of(&sim) });
    }
    (sim, Replay { seed, schema: schema_hash::<S>(), setup, start, ticks })
}

/// Every name valid (`a-z`, then `a-z`, `0-9` or `_`) and used once.
fn check_part_names<'a>(names: impl Iterator<Item = &'a str>) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    for n in names {
        let mut chars = n.chars();
        let first_ok = chars.next().is_some_and(|c| c.is_ascii_lowercase());
        if !first_ok || !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
            return Err(format!("bad setup part name `{n}` (a-z, then a-z, 0-9 or _)"));
        }
        if !seen.insert(n) {
            return Err(format!("setup part `{n}` appears twice"));
        }
    }
    Ok(())
}

/// The parts whose fingerprints differ (compared by name): the replay's parts
/// in order, then parts only `given` has.
fn setup_diff(recorded: &[SetupPart], given: &[(&str, u64)]) -> Vec<SetupDiff> {
    let find = |name: &str| given.iter().find(|(n, _)| *n == name).map(|(_, h)| *h);
    let mut diff: Vec<SetupDiff> = recorded
        .iter()
        .filter(|p| find(&p.name) != Some(p.hash))
        .map(|p| SetupDiff { name: p.name.clone(), recorded: Some(p.hash), given: find(&p.name) })
        .collect();
    for (name, hash) in given {
        if !recorded.iter().any(|p| p.name == *name) {
            diff.push(SetupDiff { name: name.to_string(), recorded: None, given: Some(*hash) });
        }
    }
    diff
}

/// Re-run a replay from its seed and `setup`, checking the checksum after every
/// tick. Refuses a `setup` whose fingerprints differ from the recorded ones,
/// naming the parts that differ, before building anything. Returns the final state.
pub fn verify<S: Sim>(replay: &Replay<S::Action>, setup: &S::Setup) -> Result<S, ReplayError> {
    check_header::<S, _>(replay, &S::setup_parts(setup))?;
    run(S::new(replay.seed, setup), replay, S::tick)
}

/// [`verify`] from a given `initial` state (its checksum must be the replay's
/// `start`), advancing with `tick`; `setup` as given to [`record_from`].
/// Returns the final state.
pub fn verify_from<S: Canon, A>(
    initial: S,
    replay: &Replay<A>,
    setup: &[(&str, u64)],
    tick: impl FnMut(&mut S, &[A]),
) -> Result<S, ReplayError> {
    check_header::<S, _>(replay, setup)?;
    run(initial, replay, tick)
}

/// The checks made before running: the state schema, then the setup parts.
fn check_header<S: Canon, A>(replay: &Replay<A>, setup: &[(&str, u64)]) -> Result<(), ReplayError> {
    let expected = schema_hash::<S>();
    if replay.schema != expected {
        return Err(ReplayError::SchemaMismatch { expected, found: replay.schema });
    }
    let parts = setup_diff(&replay.setup, setup);
    if !parts.is_empty() {
        return Err(ReplayError::SetupMismatch { parts });
    }
    Ok(())
}

/// Run the ticks from `initial`, checking the start and every tick's checksum.
fn run<S: Canon, A>(initial: S, replay: &Replay<A>, mut tick: impl FnMut(&mut S, &[A])) -> Result<S, ReplayError> {
    let mut sim = initial;
    let actual = Checksum::of(&sim);
    if actual != replay.start {
        return Err(ReplayError::Divergence { tick: 0, expected: replay.start, actual });
    }
    for (i, rec) in replay.ticks.iter().enumerate() {
        tick(&mut sim, &rec.actions);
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

/// The `setup` line: `setup` then ` name=hash` per part (see the module docs).
fn parse_setup(line: Option<&str>) -> Result<Vec<SetupPart>, String> {
    let line = line.ok_or("missing `setup` line")?;
    let rest = line.strip_prefix("setup").ok_or_else(|| format!("expected `setup ...`, found `{line}`"))?;
    if rest.is_empty() {
        return Ok(Vec::new());
    }
    let rest = rest.strip_prefix(' ').ok_or_else(|| format!("expected `setup ...`, found `{line}`"))?;
    let parts = rest
        .split(' ')
        .map(|tok| {
            let (name, hash) = tok.split_once('=').ok_or_else(|| format!("setup part `{tok}` is not `name=hash`"))?;
            let hash = parse_hex16(hash)
                .ok_or_else(|| format!("setup part `{name}`: hash must be 16 lowercase hex digits"))?;
            Ok(SetupPart { name: name.to_string(), hash })
        })
        .collect::<Result<Vec<_>, String>>()?;
    check_part_names(parts.iter().map(|p| p.name.as_str()))?;
    Ok(parts)
}

/// Indentation of an action line.
const ACTION_INDENT: &str = "  ";

impl<A: Text> Replay<A> {
    pub fn to_text(&self) -> String {
        let mut s = format!("replay 4\nseed {}\nschema {:016x}\nsetup", self.seed, self.schema);
        for p in &self.setup {
            s.push_str(&format!(" {}={:016x}", p.name, p.hash));
        }
        s.push_str(&format!("\nstart {}\n", self.start));
        for (i, t) in self.ticks.iter().enumerate() {
            s.push_str(&format!("tick {} {}\n", i + 1, t.checksum));
            for a in &t.actions {
                s.push_str(ACTION_INDENT);
                a.write_text(&mut s);
                s.push('\n');
            }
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
        match header(1, "replay")? {
            "4" => {}
            "2" => {
                return Err(err(
                    1,
                    "`replay 2` files do not record the setup they were made with, so they \
                     can't be verified; record the game again (current format: `replay 4`)"
                        .into(),
                ));
            }
            "3" => {
                return Err(err(
                    1,
                    "`replay 3` files record the setup as one unnamed fingerprint, which can't \
                     say what differs; record the game again (current format: `replay 4`)"
                        .into(),
                ));
            }
            v => return Err(err(1, format!("unsupported replay version `{v}` (expected `replay 4`)"))),
        }
        let seed_s = header(2, "seed")?;
        let seed = seed_s
            .parse::<u64>()
            .ok()
            .filter(|v| v.to_string() == seed_s)
            .ok_or_else(|| err(2, format!("bad seed `{seed_s}`")))?;
        let schema = parse_hex16(header(3, "schema")?)
            .ok_or_else(|| err(3, "schema must be 16 lowercase hex digits".into()))?;
        let setup = parse_setup(lines.get(3).copied()).map_err(|m| err(4, m))?;
        let start = Checksum::parse_hex(header(5, "start")?)
            .ok_or_else(|| err(5, "start checksum must be 16 lowercase hex digits".into()))?;
        let mut ticks: Vec<TickRecord<A>> = Vec::new();
        for (i, line) in lines.iter().enumerate().skip(5) {
            let n = i + 1;
            if let Some(action) = line.strip_prefix(ACTION_INDENT) {
                let Some(tick) = ticks.last_mut() else {
                    return Err(err(n, "action before the first `tick` line".into()));
                };
                let a = text::from_text::<A>(action).map_err(|e| {
                    err(n, format!("action at col {}: {}", e.col + ACTION_INDENT.len(), e.what))
                })?;
                tick.actions.push(a);
                continue;
            }
            let want = ticks.len() + 1;
            let mut parts = line.split(' ');
            if parts.next() != Some("tick") {
                return Err(err(n, format!("expected `tick {want} ...` or an action indented by two spaces")));
            }
            let num = parts.next().unwrap_or("");
            if num != want.to_string() {
                return Err(err(n, format!("expected tick number {want}, found `{num}`")));
            }
            let checksum = parts
                .next()
                .and_then(Checksum::parse_hex)
                .ok_or_else(|| err(n, "tick checksum must be 16 lowercase hex digits".into()))?;
            if let Some(extra) = parts.next() {
                return Err(err(n, format!("unexpected `{extra}` after the checksum (actions go on their own lines)")));
            }
            ticks.push(TickRecord { actions: Vec::new(), checksum });
        }
        Ok(Replay { seed, schema, setup, start, ticks })
    }
}
