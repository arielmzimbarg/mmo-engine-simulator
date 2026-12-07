# Replays that identify their data set and rules

**Status: applied, plus one follow-up (named setup parts, `replay 4`; see the
last section).** This started as a proposal from the world front to the owner
of `game-core`. It has been applied to `crates/core` and `crates/world`. The
contracts and the data files were not touched. This document records the
problem, what changed, the decisions taken, and where the result differs from
the original plan. The sections up to "What still does not work" describe the
first step (`replay 3`); the follow-up replaced its single fingerprint.

## The problem (before)

`Sim::new(seed)` received only the seed, so a simulation built from data files
or options had to hard-code them. The world embedded `data/sample` and used the
default rules. As a result:

1. A world built from any other data set or rules could not be replayed with
   `game_core::replay::verify`: it rebuilt the sample world and reported
   `Divergence { tick: 0 }`.
2. A replay file did not say which data set and rules it belonged to. "Wrong
   data set", "wrong rules" and "the simulation changed" all looked like the
   same tick-0 divergence.
3. Editing `data/sample` silently invalidated every recorded world replay.
4. Every front that loads data would hit the same wall when implementing `Sim`.

As a stopgap, the world wrapped core replays in its own `world-replay 1` file
format and kept its own copy of core's verify loop. That stopgap has been removed
(see below).

## What changed in core (`crates/core/src/replay.rs`)

```rust
pub trait Sim: Canon {
    type Action: Canon + Text + Clone + PartialEq + fmt::Debug;
    /// Everything besides the seed that the initial state is built from (data
    /// files, options). `()` for a simulation that needs nothing.
    type Setup;
    /// Initial state for a global seed and a setup.
    fn new(seed: u64, setup: &Self::Setup) -> Self;
    /// Fingerprint of a setup, recorded in replays. Equal setups must give equal
    /// fingerprints; any difference that changes the simulation must change it.
    fn setup_hash(setup: &Self::Setup) -> u64;
    fn tick(&mut self, actions: &[Self::Action]);
}

pub fn record<S: Sim>(seed: u64, setup: &S::Setup, inputs: &[Vec<S::Action>]) -> (S, Replay<S::Action>);
pub fn verify<S: Sim>(replay: &Replay<S::Action>, setup: &S::Setup) -> Result<S, ReplayError>;
```

- `Replay` has a new field, `setup: u64`.
- The text format is version 3, with a `setup <16 hex digits>` line after `schema`.
- `verify` checks the schema, then the setup fingerprint, and returns
  `ReplayError::SetupMismatch { expected, found }` before building anything.
  After that it runs exactly as before.

Unchanged: snapshots, checksums, schema hashes, the contracts, `CONTRACTS_VERSION`
and the data files. The world's pinned checksums and schema hash did not change.

## Decisions

### Old `replay 2` files: refused with a clear error

The choice was between refusing them and reading them as if recorded with the
sample setup. They are refused, at line 1, with:

> `replay 2` files do not record the setup they were made with, so they can't be
> verified; record the game again (current format: `replay 3`)

Why not read them as the sample setup:

- **None would verify anyway.** Every `replay 2` world replay predates changes to
  the world's state (markets, spawning, per-tick events), so its schema hash no
  longer matches, and it would be refused with `SchemaMismatch` after the guess.
- **Guessing is what this change removes.** A `replay 2` file recorded with other
  data would be attributed to the sample setup without any sign of it.
- **Core has no notion of "the sample setup".** Only the world does, so reading
  old files would need an extra trait method that exists only for legacy files.
- **It would break the replay text's "one spelling per value" rule.** A `replay 2`
  text would parse to a value that writes back as `replay 3`.

### The simulation computes the fingerprint

`setup_hash` belongs to the simulation, instead of a `Setup: Canon` bound with
core hashing it, because the world's setup contains a contracts `DataSet`, which
has no `Canon` impl. Adding one would change the contracts, and hand-written
`Canon` impls are forbidden. The world hashes every record of every data file
(not comments or formatting) plus the canonical encoding of its rules
(`crates/world/src/sim.rs`).

### Only a fingerprint in the replay

A data set is several kilobytes, and whoever verifies needs it anyway to build
the simulation. The fingerprint answers "is this the right data and rules?"
before any tick runs.

### `setup_hash` has no default, and `new` still returns `Self`

A default fingerprint of `0` would silently turn the check off for a simulation
that forgets it. A fallible `new` would be a bigger change. The world's `new`
panics on an invalid setup, and `WorldSetup::build` returns the error for
callers who want it.

## Differences from the plan

| plan | done | why |
|---|---|---|
| Core's test `ToySim` uses `Setup = ()` with fingerprint `0` | `ToySim`'s setup is its starting balance (`Money`), fingerprinted by FNV of its canonical bytes | With `()` every fingerprint is 0, so core's tests could not catch a `record` that stored no fingerprint. With a real setup the new test `replay_records_its_setup_and_refuses_another` can. The starting balance is the same as before, so core's golden checksums are unchanged. |
| The world keeps its `world-replay 1` header for precise errors, and its `verify` delegates to core | The world replay format, its `record`/`verify`, its error type and the copied verify loop are **removed**. The world uses core's `record`/`verify` directly. | Core replays now identify the setup, so a second file format is no longer needed, and generic tools and other fronts can read every replay. Cost: a mismatch is one `SetupMismatch`, not `DataMismatch` or `RulesMismatch`. A game that wants to know which can store `sim::data_hash` and the rules' text next to its replays. |
| `tools/mutants` unchanged | The 40 existing patches still apply with `git apply` and are all caught. Four were added for the new code: `core-25-verify-ignores-setup`, `core-26-record-stores-no-setup`, `core-27-replay-text-drops-setup`, `core-28-old-replay-error-unexplained` (regenerated and extended in the follow-up) | The new behaviour needs its own planted bugs. `core-26` is only catchable because `ToySim` now has a real setup. |
| The replay text refuses unknown versions generically | `replay 2` gets its own explanation; other versions get "unsupported replay version `N` (expected `replay 3`)" | Decision above. |

## What changed in the world

- `WorldState` implements `Sim` with `type Setup = WorldSetup` (data set + rules):
  `new` builds from the setup, `setup_hash = sim::setup_hash`.
- `WorldSetup`, `data_hash` and `setup_hash` live in `crates/world/src/sim.rs`.
  The embedded sample data remains for `WorldSetup::sample()`, the setup of tests
  and examples; replays no longer depend on it.
- Removed: `crates/world/src/replay.rs` (the `world-replay 1` format,
  `WorldReplay`, `WorldReplayError`, the copy of core's verify loop) and its tests.
- Kept, because it is not a workaround: `validate_data` and `SetupError`, which
  refuse a `DataSet` the world can't run when the world is built.
- Tests: `tests/suite/replay_setup.rs` checks, through core's `record`/`verify`:
  - a custom setup records and verifies;
  - a different data set or any single changed rule is refused with
    `SetupMismatch` before anything is built;
  - `replay 2` files are refused with the clear error;
  - the fingerprints are pinned (sample data `08d3147989ae01d3`, sample setup
    `034aeafa66c7467d`).

## What still does not work

- ~~A `SetupMismatch` does not say whether the data or the rules differ.~~ Fixed
  by the follow-up below.
- `replay 2` and `replay 3` files can't be verified; they must be recorded again.
- `tools/mutants.sh` uses `git apply`, which silently skips every patch in a
  checkout whose git root is not the workspace root (as here). The patches are
  correct: `crates/world/run-tests.sh mutants` applies them with `patch -p1`,
  and `tools/mutants.sh` works in a checkout rooted at the workspace.
- ~~`cargo doc` reports three broken intra-doc links in `crates/core/src/canon.rs`.~~
  Fixed: they now use the explicit form `[`canon_struct!`](crate::canon_struct)`,
  as `text.rs` already did, and `cargo doc --workspace` passes with warnings as errors.

## Follow-up: named setup parts (`replay 4`)

The first step recorded one fingerprint per setup, so a mismatch could only say
"the setup differs". The world's own `world-replay 1` format had been able to say
whether the data set or the rules differed. That detail was lost when the format
was removed, and it has been brought back in core, for every simulation.

### Change in core

```rust
/// Named fingerprints of the parts of a setup (e.g. `data` and `rules`),
/// recorded in replays, always in the same order. ...
fn setup_parts(setup: &Self::Setup) -> Vec<(&'static str, u64)>;   // replaces setup_hash

pub struct SetupPart { pub name: String, pub hash: u64 }             // Replay::setup: Vec<SetupPart>
pub struct SetupDiff { pub name: String, pub recorded: Option<u64>, pub given: Option<u64> }
ReplayError::SetupMismatch { parts: Vec<SetupDiff> }                 // was { expected, found }
```

- Text format version 4. The `setup` line lists `name=hash` pairs in the
  simulation's order, or is a bare `setup` when there are none:
  `setup data=08d3147989ae01d3 rules=35bce2a97397739b`.
- Names are `a-z`, then `a-z`, `0-9` or `_`, each used once. The parser refuses
  anything else, and `record` panics if a simulation returns bad names.
- `verify` compares the parts **by name**. It reports every part whose
  fingerprint differs, then every part only the given setup has; `None` marks the
  side that lacks a part. The message reads, for example:
  `the setup differs from the replay's: rules (replay 35bce2a97397739b, given 0123...)`.
- `replay 3` files are refused with their own explanation, for the same reasons
  as `replay 2`: "`replay 3` files record the setup as one unnamed fingerprint,
  which can't say what differs; record the game again (current format:
  `replay 4`)".

### Change in the world

`setup_parts` returns `data` (`sim::data_hash`) and `rules` (`sim::rules_hash`,
FNV-1a over the rules' canonical encoding). `sim::setup_hash` is gone. Pinned in
the tests: sample data `08d3147989ae01d3`, default rules `35bce2a97397739b`.

### Why not the alternatives

- **Keep one fingerprint and store the parts in the world:** a world file next
  to the core file means two formats again, which is what the first step removed.
- **Store the full setup:** too large (see above).
- **A fixed pair of fields, `data` and `rules`, in core:** core would then know a
  world concept. Named parts work for any simulation: core's `ToySim` has one
  part (`start`), and a simulation without a setup has none.

### Planted bugs

`core-25` to `core-28` were regenerated for the new code, and two were added:
`core-29-setup-diff-ignores-new-parts` and `core-30-setup-part-names-unchecked`.
`core-16-replay-text-drops-actions` (an original patch) was regenerated with the
same bug: the replay writer's new `setup` code changed the lines around it, and
`git apply` (unlike `patch`) accepts no fuzzy context. The project's
`tools/mutants.sh` catches all 46 patches. `crates/world/run-tests.sh` now also
applies patches with `--fuzz=0`, so it reports a stale patch exactly when
`git apply` would.
