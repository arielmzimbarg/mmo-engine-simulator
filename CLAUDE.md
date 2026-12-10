# CLAUDE.md — rules for the whole project

Turn-based RPG with a player-driven economy. Rust cargo workspace.

| Crate | Path | Owner |
|---|---|---|
| `game-core` | `crates/core` | shared foundation: RNG streams, fixed point, money, checksum, snapshot, replay |
| `game-contracts` | `crates/contracts` | shared data types and their text file formats (`docs/contracts.md`) |
| `game-world` | `crates/world` | front 1: world and economy |
| `game-combat` | `crates/combat` | front 2: combat |
| `game-items` | `crates/items` | front 3: items and crafting |
| `game-content` | `crates/content` | front 4: content generation |
| `game-client` | `crates/client` | front 5: client and social; wires the fronts into the playable game |

Fronts depend on `game-core` and `game-contracts`, never on each other, unless the
owner approves a new edge. The one exception is `game-client`: it is where the
game is played, so it may depend on every front. No front depends on the client.

## Goal: a provable tower, playable in a web client

The core we are building (plan, success criteria, sessions and stack in
`docs/roadmap.md`): a seed generates a tower of floors, puzzles and economy
rules (crafting, vendors, market), and the engine **proves** it sound:

- every puzzle is solvable, and every character build can clear its floor;
  a floor that fails is rejected;
- the economy has no money-printing loop, or the prover returns the shortest
  replay of one.

Proofs, exploits and played sessions are all replays in the `game_core::replay`
format, so each can be re-run and verified bit for bit.

Deliver it **playable and testable end to end**, not as engine code that only its
unit tests exercise: a piece is done when its rules have the checks of section 5,
the web client can play it, and a scripted session through the client ends on a
replay that verifies. Every prover gets planted exploits and unsolvable puzzles
it must catch. Prefer a thin slice that works end to end over a deep one that
can't be played yet; when reporting a step, say what a player can do now.

Out of scope for now: native, Android and iOS builds; networked multiplayer.

## Dependencies

Keep them minimal. **Ask the owner before adding any external crate** (including
dev-dependencies). Internal path dependencies on `game-core`/`game-contracts` are fine.

Approved outside cargo: Node 22 with `@playwright/test` (pinned to the version
installed on the desktop) for the web client's browser tests only, driving the
installed Chrome. The game itself never needs Node.

## 1. Determinism (the simulation must be bit-identical everywhere)

- **No floats in game state or in any code that changes it.** `f32`/`f64` have no
  `Canon` impl, so they cannot appear in a state struct (compile error), and
  clippy denies `float_arithmetic`. Use `game_core::Fixed` or integers.
- **No clock.** Never read `SystemTime`/`Instant` in simulation code (banned in
  `clippy.toml`). Time is the tick counter.
- **No `HashMap`/`HashSet` iteration into state.** Use `BTreeMap`/`BTreeSet`
  (banned in `clippy.toml`; they also have no `Canon` impl).
- **One seeded random stream per subsystem.** Get it from
  `game_core::Streams::get(StreamId::X)`. A stream is derived from the global seed
  plus its stream id, so drawing from one never shifts another. Never share a
  stream between subsystems and never seed from anything but the global seed.
  New stream ids are added to the registry in `crates/core/src/rng.rs`.
- Iterate in a defined order only (BTreeMap order, Vec order, sorted ids).
- Integer overflow panics (deterministically) rather than wrapping silently: use
  the checked/operator methods on `Fixed`/`Money`, never `wrapping_*` on game values.
- Run `cargo clippy --workspace --all-targets` before committing. The client may
  `#[allow]` a determinism lint only in presentation code that never touches state.

## 2. Numbers

- **Money is integer cents:** `game_core::Money` (i64 cents). Never store money as
  `Fixed` or as a float. Splitting money uses `Money::split`, which never loses a cent.
- **Fractions are fixed point with one scale:** `game_core::Fixed` = i64 with
  **`SCALE = 10_000`** (4 decimal places; `1.25` is raw `12_500`).
  Multiplication and division round **half away from zero**. There is no other scale.
- Units are written in names: `weight_g`, `value_cents`, `travel_ticks`, `tax_rate`
  (a `Fixed` fraction 0..1).

## 3. State, checksum, snapshot, replay

- Every state struct is declared with `game_core::canon_struct!` and every state
  or action enum with `game_core::canon_enum!`. The macros generate the encoding
  from the field and variant lists, so **a field or variant cannot be added
  without being checksummed and snapshotted**. Hand-written `Canon` impls are
  forbidden: `crates/core/tests/hand_impls.rs` scans the workspace and fails on
  any impl outside its allowlist of leaf newtypes (adding to it needs the owner).
- Enum tags are declaration order: append new variants, never reorder.
- Checksum = FNV-1a 64 over the canonical encoding, in field declaration order.
- A top-level simulation implements `game_core::Sim`; replays (seed, actions per
  tick, checksum per tick) come from `game_core::replay`.

## 4. Contracts

- Shared data types live only in `game-contracts`. **Any change to a contract
  (type, field, unit, file format) bumps `CONTRACTS_VERSION`**, updates
  `docs/contracts.md`, and re-pins the fingerprint; tests fail otherwise.
- Data files are canonical text: they must load, validate, and write back
  byte-identically. Validation errors give `file:line`. Write them loosely if you
  like and run `contracts-fmt` (below) to make them canonical; the strict loader
  never accepts the loose form.

## 5. How we work

1. **Data model first.** Define the types (state structs, actions, events, file
   fields) and show them to the owner **before writing logic**.
2. **Every hard part gets an independent check**: a simple reference version or a
   brute force over small inputs, compared against the real one.
3. **Planted bugs prove the tests can fail.** Each hard part adds at least one
   mutant to `tools/mutants/` (a patch that breaks the code). `tools/mutants.sh`
   must report every mutant caught.
4. **Small pieces.** One reviewable piece per commit; commit after every piece.
5. **End every step on checks with numbers**: tests passed, mutants caught/total,
   golden checksums, sample files round-tripped. Report them and stop.

## 6. One project, separate crates

All work happens on `main`, in one checkout. The crates stay separate: that is
what keeps each part reviewable and testable on its own.

- **Crate boundaries hold.** A front depends only on `game-core` and
  `game-contracts`, never on another front; only `game-client` may depend on
  the fronts (table above). Shared logic goes in
  `game-core`; shared data types go in `game-contracts`.
- **One crate's work per commit.** A commit touches at most one front crate
  (`crates/<front>/`). A change to `game-core` or `tools/` that a front needs
  comes in its own commit before the front code that uses it.
- **Contract changes go in their own commit.** A commit that touches
  `crates/contracts/`, `docs/contracts.md` or `data/` touches nothing else and
  bumps `CONTRACTS_VERSION` (with the docs and the re-pinned fingerprint). Code
  that uses the new contract comes in a later commit.
- `bash tools/check-commits.sh` checks these rules for every commit not yet
  pushed (`@{upstream}..HEAD`) and must pass before pushing.

## Commands

```sh
cargo test --workspace                       # all tests
cargo clippy --workspace --all-targets       # determinism lints
bash tools/mutants.sh                        # planted bugs must all be caught
bash tools/check-commits.sh                  # commit rules for unpushed commits (section 6)
cargo run -p game-contracts --bin contracts-fmt -- [--check] data/sample
                                             # rewrite loose data files canonically
```
