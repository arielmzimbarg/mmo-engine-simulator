# mmo-engine-simulator

A deterministic RPG engine in Rust, building toward a **provable tower**: a seed
generates floors, puzzles and an economy (crafting, vendors, a market), and the
engine proves that every puzzle is solvable, that every character build can
clear its floor, and that the economy has no money-printing loop, or returns the
shortest replay of one. A web client plays the same replays the prover checks.

See [docs/roadmap.md](docs/roadmap.md) for the plan, the success criteria and
the stack.

## What is already here

| Crate | Path | What it does |
|---|---|---|
| `game-core` | `crates/core` | fixed-point maths, integer money, one seeded random stream per subsystem, canonical state with checksums, snapshots and replays |
| `game-contracts` | `crates/contracts` | shared data types and their canonical text formats ([docs/contracts.md](docs/contracts.md)) |
| `game-world` | `crates/world` | travel, markets, traders, events, spawning |
| `game-combat` | `crates/combat` | team fights: skills, ailments, tactics, loot, XP, replays |
| `game-items` | `crates/items` | inventory, drop rolls |
| `game-content` | `crates/content` | generated data sets |
| `game-client` | `crates/client` | the front end; may use every other crate |

Everything is deterministic: no floats, no clock and no unordered maps in game
state, so a game is its seed plus the actions taken, checked after every tick.

## Commands

No external crates: everything builds offline.

```sh
cargo test --workspace                  # all tests
cargo clippy --workspace --all-targets  # determinism lints
bash tools/mutants.sh [filter]          # planted bugs: every one must be caught
bash tools/check-commits.sh             # commit rules for unpushed commits
```

## License

MIT, see [LICENSE](LICENSE).
