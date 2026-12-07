# Proposal to the owner: two small additions to `game-core`

> **Status.** **A is applied** (on request): `crates/core/src/replay.rs`,
> one new core test, and `tools/mutants/core-15-replay-checks-only-last-tick.patch`
> regenerated (see "A: applied" below). Its patches are kept in
> `proposals/applied/` for the record. **B is still a proposal.**

From the combat front. Both are **additive**: no existing function, type,
encoding, schema hash, golden value or replay changes. Each comes as a patch
that was applied to a scratch copy of the workspace and checked there, alone
and both together: `cargo test --workspace` (every crate) and
`cargo clippy --workspace --all-targets` pass. Nothing under `crates/core` has
been changed in the repository.

| # | change | why | size | without it |
|---|---|---|---|---|
| A | `replay::record_from` / `verify_from` | fights cannot use core's replays | `replay.rs` +29 / −7 lines, 1 test | combat keeps a copy of the replay loop |
| B | `Rng::split` | several fights at once on one COMBAT stream | `rng.rs` +10 lines, 1 test | only one fight at a time may hold the stream |

Not proposed: a `Streams` setter (see "The stream across fights" below).

---

## The stream across fights: no core change needed

**Problem.** A fight draws from its own copy of the COMBAT stream (`Fight.rng`),
so it can be snapshotted on its own. Before this change, nothing copied the
stream back into the game, so every fight started from the same stream
position and repeated the previous fight's draws.

**Fixed in combat, with today's core.** `Streams::get(&mut self, id) -> &mut Rng`
already gives write access, so a setter would add nothing:

```rust
let mut fight = Fight::begin(players, enemies, &mut streams); // takes COMBAT where it stands
fight.run();
let result = fight.finish(&mut streams); // hands it back: *streams.get(COMBAT) = fight.rng
// or: let result = run_fight_in(players, enemies, &mut streams);
```

`FightResult::rng` is the stream where the fight left it. Handing the stream
back **checks** that the game's COMBAT stream has not moved since the fight
took it (`Fight.stream_start`): if another fight or system drew from it
meanwhile, writing back would make draws repeat, so it panics instead. Tests:
`crates/combat/tests/suite/streams.rs`. One of them shows that two fights in a
row continue one stream. Another shows that two fights holding the stream at
once are caught.

A `Streams::set(id, rng)` would be a second way to write `*streams.get(id) = rng`.
It cannot prevent two holders, which is the real limit (B). If you prefer it
for explicitness, it is three lines and combat would switch one line. It is
not needed.

---

## A. Replays that start from a given state

**Problem.** `replay::record` and `verify` build the state with `S::new(seed)`.
`Sim::new` takes no data, so a fight (which needs its fighters) cannot be a
`Sim`, and fights cannot use core's replays. The replay *format* already works
for fights: `Replay<Order>` round-trips as text, because `Order` is a
`canon_struct!`.

**Change** (`crates/core/src/replay.rs`): two functions that start from a
given state and advance with a given tick function. `record` and `verify`
become one-line wrappers around them:

```rust
pub fn record_from<S: Canon, A: Clone>(seed: u64, initial: S, inputs: &[Vec<A>],
    tick: impl FnMut(&mut S, &[A])) -> (S, Replay<A>);
pub fn verify_from<S: Canon, A>(initial: S, replay: &Replay<A>,
    tick: impl FnMut(&mut S, &[A])) -> Result<S, ReplayError>;

pub fn record<S: Sim>(seed: u64, inputs: &[Vec<S::Action>]) -> (S, Replay<S::Action>) {
    record_from(seed, S::new(seed), inputs, S::tick)
}
pub fn verify<S: Sim>(replay: &Replay<S::Action>) -> Result<S, ReplayError> {
    verify_from(S::new(replay.seed), replay, S::tick)
}
```

No new trait, so no coherence questions and nothing for the world to
change. `verify_from` checks the schema, then that the given state's checksum
is the replay's `start` (a different starting fight is reported as divergence
at tick 0, the way a different seed is today), then every tick.

**Compatibility.**
- `record` / `verify`: same signatures, same results. The only difference:
  `verify` now builds `S::new(seed)` before the schema check, which costs a
  little and is not observable.
- Replay text format, `Replay`, `TickRecord`, `ReplayError`: unchanged.
  Existing replay files verify byte for byte.
- Schema hashes, checksums, golden values: unchanged (no state type changes).
- World: untouched; its replay tests pass.
- New core test `replay_from_a_given_state_is_the_same_replay`:
  `record_from(seed, ToySim::new(seed), ..)` gives the same replay text as
  `record`, and a different starting state is caught at tick 0.

**Combat today.** `game_combat::replay::{record, verify}` copy core's loop
(about 30 lines, same format, same checks) so fights can be replayed now.
Tests: `crates/combat/tests/suite/replay.rs`. They cover recording, the text
round trip, verifying, a changed order caught at its round, a different
starting fight caught at round 0, a tampered checksum, a wrong schema, and a
refused round replaying identically.

**Combat after A.** The copy is replaced by wrappers (`replay::record_from(seed,
initial, rounds, tick)`), the public API is unchanged, and its tests pass
unchanged.

Patches: `proposals/applied/core-replay-from.patch` (core) and
`proposals/applied/combat-after-core.patch` (combat, after A).

### A: applied, and how it was verified

- **Replays byte for byte.** Before touching core, a fixed corpus of 9 replays
  was recorded as text with the old code. It holds 3 of core's `ToySim` (the
  test simulation, up to 500 ticks), 2 of the world on the sample map, and 4
  fights with orders (through combat's old copy of the loop). After the
  change it was recorded again: all 9 files have the same sha256, and
  `diff -r` finds nothing. Every replay recorded by the old code also
  verifies with the new code. A corrupted copy is still reported, so the
  checker can tell. The checker is a scratch program outside the repository
  that uses the repository's crates.
- **Tests.** `cargo test --workspace` and `cargo clippy --workspace
  --all-targets` pass. Core's pinned golden values are unchanged, and
  core's new test `replay_from_a_given_state_is_the_same_replay` passes.
- **Core's planted bugs.** All 24 `tools/mutants/core-*.patch` apply and are
  caught, before and after the change. So are the 16 of the other crates.
  One needed regenerating: `core-15-replay-checks-only-last-tick` plants its
  bug in the tick loop, which moved from `verify` into `verify_from`. The
  bug is the same one-line change (`if i + 1 == replay.ticks.len() &&
  actual != rec.checksum`), and only its context lines moved. The old patch is
  stale under `git apply`.
- **A pitfall found on the way.** GNU `patch` still applied the *old* core-15
  patch, because by default it tolerates 2 mismatched context lines ("fuzz").
  `git apply`, which `tools/mutants.sh` uses, does not. A fuzzy apply can plant
  a bug in the wrong place, and then a "caught" result means nothing. The
  combat checks (`crates/combat/check.sh`) now apply every patch with
  `patch --fuzz=0`, as strict as `git apply`.
- **Why `tools/mutants.sh` was not used as is.** In this checkout the git root
  is the directory above the project, so its `git apply` skips every patch
  silently. It also refuses to run with uncommitted changes under `crates/`.
  The same loop was run with `patch -p1 --fuzz=0` instead (apply, run the
  crate's `tests/suite`, revert), with the source backed up and restored.
- **Not from A:** `cargo doc -p game-core` reports 3 pre-existing broken links
  in `crates/core/src/canon.rs` (to `canon_struct!` and `canon_enum!`).

---

## B. `Rng::split`: independent sub-streams

**Problem.** Handing the stream back (above) only works if one fight at a
time holds the COMBAT stream. Two parties fighting in different regions
during the same world ticks would both start from the same position. Combat
now detects that when the second one hands back (panic), but it cannot
prevent it. Preventing it means each fight needs its own sequence, derived
from COMBAT. Deriving streams is core's job: `rng.rs` documents every
derivation, and a careless one could correlate streams. So combat should not
invent one.

**Change** (`crates/core/src/rng.rs`):

```rust
const SPLIT_SALT: u64 = 0x5b1e_75b1_e75b_1e75;

/// A new generator derived from this one with exactly one draw:
/// `Rng::from_state(mix64(self.next_u64() ^ SPLIT_SALT))`. [...]
pub fn split(&mut self) -> Rng {
    Rng { state: mix64(self.next_u64() ^ SPLIT_SALT) }
}
```

**Compatibility.** A new method; nothing calls it unless a front chooses to.
No encoding, schema or golden change. New core test
`split_takes_one_draw_and_gives_an_independent_child`: exactly one parent
draw, deterministic, distinct from the parent and from other splits, and
independent of later parent draws.

**Combat after B.** A second way to start a fight, next to `begin`:

```rust
let fight = Fight::begin_split(players, enemies, &mut streams); // COMBAT moves by one draw
// nothing to hand back; any number of such fights may run at once
```

Trade-off for you to decide: a split fight's draws are a *sub-stream* of
COMBAT, not COMBAT's own sequence. So a game that switches from `begin` to
`begin_split` gets different (equally valid) fights, and its replays change
once. Patches: `proposals/core-rng-split.patch` and
`proposals/combat-after-split.patch`. The combat patch includes a test with
two fights played interleaved, which give the same results in any order.

---

## What does not work until core changes

1. ~~Fights through core's own replays.~~ **Done (A applied):**
   `game_combat::replay::{record, verify}` are now wrappers over
   `game_core::replay::{record_from, verify_from}`.
2. **Several fights at once on one game's COMBAT stream.** Handing the
   stream back detects the overlap (panic) but cannot prevent it. Until B,
   run fights one at a time per game, or give concurrent fights their own
   stream by hand. **Fixed by B.**

Everything else asked of combat works with today's core. That covers
continuing the stream across fights, snapshots of a game with a fight in
progress, and determinism.

## Not core: combat rolling drops without `game-items`

Defeated enemies now roll their drop tables (`crates/combat/src/loot.rs`). The
roll is defined in `docs/contracts.md` and implemented by
`game_items::roll_drops`. Combat does not depend on `game-items`: adding the
dependency changes the workspace `Cargo.lock`, outside `crates/combat`, and
combat was asked not to link to the items crate. So `game_combat::roll_drop_table`
implements the same procedure on core's `Rng::weighted` and
`Rng::range_inclusive`.

Two implementations of one rule can drift apart. What guards them today:

- A cross-check **outside the repository**, a scratch program depending on
  both crates: identical items, quantities and LOOT position on 220,000 rolls
  (200,000 random tables, and 10,000 seeds of each sample table). It fails on
  a planted one-draw divergence.
- In the repository: a reference roll written from the contract's wording
  (team reference, 3,000 fights), and `a_fixed_quantity_is_still_drawn`,
  which pins the draw count independently of any implementation.

If you allow `game-combat -> game-items`, `roll_drop_table` becomes
`game_items::roll_drops` (one line; same draws) and the duplication goes away.
That is a `Cargo.toml` + `Cargo.lock` change, not a core change.

## Not core: needs a contracts change (separate owner approval)

Data the combat front now supports in code, but that the data files cannot
express yet:

- a player **level** (`Character` has none; enemies have `level`, and it is used);
- **elements and affinities** (weapon element; weak or resistant per element);
- an enemy's **tactics** (difficulty) in `enemies.txt`;
- item **effects** beyond `heal_hp` (cures, ailments).

## Applying

```sh
patch -p1 --fuzz=0 < crates/combat/proposals/core-rng-split.patch      # B (core)
patch -p1 --fuzz=0 < crates/combat/proposals/combat-after-split.patch  # B (combat)
cargo test --workspace && cargo clippy --workspace --all-targets
```

B applies on top of A (checked with `--fuzz=0`). Core
commits touch no contract paths, so `tools/check-commits.sh` treats them as
ordinary commits. The combat follow-ups belong on `front/combat`.
