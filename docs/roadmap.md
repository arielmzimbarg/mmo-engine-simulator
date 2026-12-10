# Roadmap: the provable tower

## The idea

A seed generates a tower: floors, the puzzles on them, and the rules of its
economy (crafting recipes, vendor prices, market rules). The engine does not
just generate it, it **proves it sound**:

- **Every puzzle is solvable.** The solver finds a solution, or the floor is
  rejected.
- **Every character build can clear its floor.** A search over the build's
  moves finds a clear, or the floor is rejected.
- **The economy cannot print money.** A search over the craft/vendor/market
  rules either proves that no sequence of trades ends with more currency than it
  started with, or returns the **shortest replay** of one that does.

Everything the prover finds is a replay in the engine's existing format
(`game_core::replay`): bit-identical on every machine, checksummed every tick.
The web client is a front end over those same replays: a player plays a floor,
and the proofs, the exploits and the played sessions are all replays you can
re-run and verify.

The engine underneath already exists: fixed-point maths and integer money
(`game_core::Fixed`, `Money`), one seeded random stream per subsystem,
canonical state with checksums, snapshots and replays, plus the world, combat,
items, content and client crates.

## Success

1. **Generated towers pass their proofs.** For many seeds, every generated floor
   passes the solvability and clearability checks; a floor that fails is
   rejected, never shipped.
2. **The exploit prover catches every planted exploit** (a deliberately broken
   recipe, price or market rule), each with the shortest replay that shows it,
   and reports none on the clean rules.
3. **Currency is conserved** and every replay is bit-identical: re-running any
   proof, exploit or played session reproduces every checksum.
4. **A short session is playable in the web client** and its replay verifies
   with matching checksums.
5. The project's usual checks stay green: tests, planted bugs all caught
   (`tools/mutants.sh`), clippy, `tools/check-commits.sh`.

**First ~8 hours:** the generator and the provers on 3 or 4 floors, with
planted exploits and unsolvable puzzles that the provers must catch. Scaling to
100+ floors comes after.

## Sessions

Each session starts from its data model (types shown before logic, CLAUDE.md
section 5), ends on checks with numbers, and is committed.

| # | Session | Proves / delivers |
|---|---|---|
| 1 | Floor and puzzle generator | a seed gives the same floors, puzzles and economy rules everywhere |
| 2 | Puzzle solver | each puzzle solved, or rejected; planted unsolvable puzzles caught |
| 3 | Build-clear search | each build clears its floor, or the floor is rejected |
| 4 | Economy graph and exploit prover | no money-printing loop, or the shortest replay of one; planted exploits caught |
| 5 | Web client | a floor played in the browser, and its replay re-run with matching checksums |
| 6 | Mutation tests and benchmarks | planted bugs across the new code; proof times per floor |

Every hard part gets an independent check: a brute force over small floors and
small economies, compared against the real solver and prover.

## Stack

- **Rust with cargo** for the engine, generator and provers. No external crates
  (CLAUDE.md "Dependencies"), so it builds offline.
- **Web client:** HTML, CSS and plain JavaScript, no framework and no build
  step. It only presents the game; all state lives in Rust. It runs the engine
  either as **WebAssembly** (see below) or through a **local Rust server** built
  on the standard library, with the same commands and replays either way.
- **Browser tests:** Node 22 and Playwright, driving the installed Chrome
  (`channel: 'chrome'`, so no browser download).

### Desktop limits

The desktop is Linux with no internet, no GPU, no Docker and no sound; each
workspace belongs to one engineer.

- **WebAssembly offline:** works if the `wasm32-unknown-unknown` target is
  already installed (`rustup target add` needs internet). Check with
  `rustup target list --installed`. All crates compile for that target as they
  are (checked offline). No `wasm-bindgen` is needed: the engine exports a few
  plain functions and the page loads them with `WebAssembly.instantiate`. Chrome
  does not load `.wasm` from `file://`, so serve the folder locally
  (`python3 -m http.server`) or embed the module. Node 22 runs WebAssembly with
  nothing installed, so a test can require the native and WebAssembly runs of
  the same replay to give the same checksums.
- **If the target is missing:** the client calls the local Rust server instead.
- **Packages** come from a mirror that may lack some; Rust needs none, and the
  browser tests need only `@playwright/test`, pinned to the installed version.
- **Time:** the full planted-bug run takes about an hour; a session runs its own
  crate's mutants (`bash tools/mutants.sh <crate>/`) and the full run is kept
  for milestones.

## Open decisions (session 1)

- **Where the tower lives.** Recommended: a new crate `crates/tower`
  (`game-tower`) for the generator and provers, depending only on `game-core`
  and `game-contracts`, like every front; the client wires it in.
- **Puzzle kinds** for the first floors, and how a "build" is described.
- **Whether floor and economy definitions become contracts** (text files in
  `data/`, versioned) or stay generated in memory until the format settles.

## Out of scope for these sessions

Native desktop, Android and iOS builds; networked multiplayer.
