# game-world

Regions, travel, regional markets (an auction house and an NPC trader in every
region) and enemy spawning. Deterministic and replayable like the rest of the
game. The full rules are in the rustdoc of each module; this page is the overview.

| module | what |
|---|---|
| `state` | the data model: `WorldState`, `WorldAction`, `WorldEvent`, `MarketAccess` |
| `travel` | applying actions, the order of a tick, `Rejection`, building the world |
| `setup` | **setup actions** `Deposit` and `Grant` |
| `market` | auction house (`List`, `Cancel`, `Buy`), the fee, the minimum price, `MarketRules` |
| `trader` | the NPC trader of each region: buys (`SellToTrader`), sells basic materials and potions (`BuyFromTrader`), buybacks (`BuyBack`) |
| `spawn` | enemies spawned by regions from their spawn lists and danger (`Despawn`) |
| `rules` | `WorldRules` = `MarketRules` + `SpawnRules`, chosen when the world is built |
| `events` | the current tick's events, and why the state keeps only those |
| `sim` | `game_core::Sim`: the world's setup (`WorldSetup` = data set + rules) and its fingerprint |

## Actions

Actions are applied in the order given, after arrivals. An invalid action is
ignored: it changes nothing, and `WorldState::apply` reports the `Rejection`.

| action | sent by | effect |
|---|---|---|
| `Spawn { entity, region }` | game | a new entity, idle, with an empty wallet and no items |
| `Travel { entity, to }` | player | start a journey over a direct link |
| `Deposit { entity, cents }` | **game only (setup)** | add money to a wallet |
| `Grant { entity, item, qty }` | **game only (setup)** | add catalog items to an entity's holdings |
| `List { entity, region, item, qty, unit_cents }` | player | put items up for sale on the market of the region the player is in |
| `Cancel { entity, listing }` | player | take one's own listing down; the unsold items come back |
| `Buy { entity, listing, qty }` | player | buy from a listing on the market of the player's region |
| `SellToTrader { entity, region, item, qty }` | player | sell to the NPC trader of the region the player is in |
| `BuyFromTrader { entity, region, item, qty }` | player | buy from the NPC trader's stock (basic materials and potions) |
| `BuyBack { entity, buyback, qty }` | player | buy back one's own sale to a trader, at the price the trader paid, within the window |
| `Despawn { enemy }` | game only | remove a spawned enemy (e.g. after combat defeated it) |

A tick runs: expired buybacks are removed, then arrivals, then the actions in
order, then spawning.

## Events

The state keeps **only the current tick's events** (`WorldState::tick_events`).
`step` clears them at the start of every tick and returns the new ones; the game
reads them after each tick and keeps whatever it needs:

```rust
let events = world.step(&actions); // this tick's events, in order
send_to_clients(events);           // also readable later with world.events()
```

Nothing has to be drained. Reading borrows the state immutably, so it cannot
change the state, the checksum or a replay. The previous tick's events are
discarded by the simulation itself, so the state no longer grows with the length
of the game: it stays about 1.5 KB over 5000 ticks in the tests, where the old
full event list would have added about 82 KB by then. Events not read before the
next `step` are gone; a game that wants a history keeps its own, for example an
`events.txt` log.

Why not the alternatives (details in the `events` module docs):

- **A `drain_events()` that empties the list** mutates checksummed state outside
  an action. A live game that drains and a replay re-run that doesn't would then
  disagree on every checksum. It also relies on the game never forgetting to drain.
- **Keeping events outside the checksummed state** (an outbox, or only a return
  value) would let replays stop checking events: a bug that logs a wrong event
  while updating the state correctly would pass every replay. It also isn't
  possible with `canon_struct!`, and hand-written `Canon` impls are forbidden.
- **One tick's events in the state**, cleared by `step`, keeps memory bounded and
  keeps every event verified: each tick's checksum covers that tick's events, and
  a replay checks every tick.

The field was renamed from `events` to `tick_events` so that code expecting the
old full history fails to compile instead of silently seeing one tick.

### Setup actions

`Deposit` and `Grant` are how money and items enter the world: starting money
(`start_cents` in `characters.txt`), rewards, starting kit, loot, crafting output.
They create value from nothing, so **the game server sends them and never forwards
player input as one of them**. They are actions, not methods, so that replays
record them. They work at any time, also on a travelling entity. Example:

```text
Spawn{entity=1 region=millbrook}
Deposit{entity=1 cents=50000}
Grant{entity=1 item=wolf_pelt qty=3}
```

## Market rules

- **Where:** a player lists, buys, cancels and sells to the NPC only on the market of
  the region they are in. `List` and `SellToTrader` name the region and are
  rejected if it is another one. Cancelling also requires being at the listing's
  market, so items can't be moved between regions by cancelling.
- **Escrow:** listed items leave the seller's holdings and sit in the listing
  until bought or cancelled, so they can't be sold twice.
- **Fee:** in a region whose `tax_rate` (from `regions.txt`) is 0 there is no fee.
  Elsewhere every sale costs the seller `fee = max(1 cent, total x tax_rate)`,
  the product rounded to the nearest cent with ties away from zero. The total is
  `unit_cents x qty`. The buyer pays the total, the seller receives `total - fee`
  wherever they are, and the region's treasury receives the fee. The fee is
  charged per sale.
- **Minimum price:** a unit price is allowed only if selling one unit at it leaves
  the seller at least 1 cent after the fee: `unit - fee(unit) >= 1`. Then every
  quantity does too (proof in the `market` docs). `market::min_unit_price(rate)`
  and `WorldState::min_price(region)` compute it: 1 cent at rate 0 (wolfwood), 2
  cents for any other rate below 75% (ashford, millbrook), 3 at 75%, 6 at 90%,
  none at 100%.
- **Sold out:** a listing that reaches 0 units is removed. Listing ids start at 1
  and are never reused.

## NPC traders

Each region has one NPC trader. It has unlimited money and stock.

**It buys** any catalog item (`SellToTrader`) at a share of the item's reference
value (`value_cents` in `items.txt`). It never pays the auction-house price, never
pays below the item's floor in the region's `prices.txt` record, and never pays
more than it sells the item for itself:

```text
offer per unit = min(max(value_cents x npc_buy_rate, floor_cents), stock price)
```

- The product is rounded to the cent. Items without a `prices.txt` entry in that
  region have no floor, and items the trader doesn't stock have no cap.
- The rate is 60% by default; 50-70% is the intended band. A rate of 0 means the
  trader buys nothing: the offer is 0 and the floor does not apply.
- The cap at its own price closes a loop that would create money. At a high rate,
  buying an ingot from ashford's trader at 85 and selling it back at 90 would
  gain money every time.
- Because players can always sell to the trader at that price, it acts as a price
  floor that keeps market prices near an item's average value.
- The sale is an ordinary sale: the seller pays the fee, the treasury receives it,
  and a `Trade` event is logged with the trader as the buyer.
- Offers below the region's minimum price are refused.

**It sells** basic materials and potions (`BuyFromTrader`): the items of kind
`material` or `consumable` on its region's `prices.txt` list, at `base_cents`
(which the contracts keep at or below `ceiling_cents`).

| region | stock |
|---|---|
| ashford | iron_ore 20, iron_ingot 85, health_potion 150 |
| millbrook | wolf_pelt 70, iron_ingot 100, health_potion 120 |
| wolfwood | nothing (no `prices.txt` record) |

- It never sells weapons, armor or tools, and never what it bought.
- The trader pays the region's fee out of the price: the treasury gets the fee,
  and the rest leaves the world.

**Buyback** (`BuyBack`): what a player sells to a trader stays reserved for that
player, who can buy any part of it back **at the unit price the trader paid**,
with no fee, for `buyback_ticks` ticks.

- `buyback_ticks` defaults to 1440, which is 24 hours if a tick is one minute.
  The world doesn't define a tick length, so set it to your own 24 hours.
- A sale at tick `t` can be bought back in ticks `t` to `t + buyback_ticks - 1`.
  At the start of tick `t + buyback_ticks` it is gone for good.
- The sale's fee is not refunded, so selling and buying back costs exactly that fee.
- Open buybacks are in `WorldState::buybacks`; `WorldState::buybacks_of(player)`
  lists one player's.

Traders have reserved entity ids: the `i`-th region in id order gets
`trader::NPC_ID_BASE + i` (2^63 + i). `WorldState::npc_offer(region, item)` and
`npc_price(region, item)` give the current buying and selling prices.

## Enemy spawning

Regions spawn enemies from their own `spawn =` lines in `regions.txt`, at the end
of every tick, drawing only from the `WORLD` random stream. The region's `danger`
(0..=10) drives how many, how often and how strong. `SpawnRules` holds the
factors; these are the defaults:

| rule | formula | ashford (danger 4) | wolfwood (2) | millbrook (0) |
|---|---|---|---|---|
| most enemies alive | `danger x alive_per_danger` (1) | 4 | 2 | never spawns |
| chance per tick, below the cap | `danger x chance_per_danger` (5%) | 20% | 10% | |
| which enemy | weighted pick from the region's spawn list | bandit 3 : wolf 1 | wolf | |
| level | base level + bonus uniform in `0..=floor(danger x level_bonus_per_danger)` (0.5) | +0..2 | +0..1 | |
| drop rate | `1 + bonus x drop_rate_per_level` (0.1) | x1.0 to x1.2 | x1.0 to x1.1 | |

Regions are processed in id order. A region at its cap draws nothing; otherwise
it draws the chance, and on success the pick and the bonus. Spawned enemies
(`WorldState::enemies`, `EnemyInstance`) belong to their region and never move.
They stay until the game sends `Despawn`, which frees room under the cap. They
are part of the state, so checksums, snapshots and replays cover them. Events:
`EnemySpawned` and `EnemyDespawned`. These have no contracts event kind yet, so
`to_event_record` returns `None` for them and they are not written to `events.txt`.

- **Level** is recorded; the world doesn't change stats. Applying it to combat stats
  (for example the content front's `stats_for_level`) is up to combat.
- **Drop rate** multiplies the weight of every entry in the enemy's drop table
  (`nothing_weight` unchanged). `EnemyInstance::drop_table(&base)` returns the
  adjusted `DropTable`, ready for `game_items::roll_loot`. Example: `wolf_loot`
  (pelt 70, herb 10, nothing 20) at x1.2 becomes pelt 84, herb 12, nothing 20, so
  the chance to drop something goes from 80% to about 83%.
- **Ids:** spawned enemies get `spawn::ENEMY_ID_BASE + n` (2^62 + n), never reused.
  `Spawn` refuses every id from 2^62 up, which covers enemies and traders
  (`ReservedEntity`).

## Options: `WorldRules`

Chosen when the world is built, with `WorldState::from_data_with(seed, &data, &rules)`,
where `rules` is a `WorldRules { market: MarketRules, spawn: SpawnRules }`. Both are canonical
types with a one-line text form, so replays can record them.
`MarketRules`:

| field | default | meaning |
|---|---|---|
| `access` | `MarketAccess::AtMarket` | `AtMarket`: the player has to be at the market (in the region, not travelling). `InRegion`: travelling players may also trade, in the region they are leaving (an entity counts as in its origin region until it arrives). New modes can be appended to the enum. |
| `npc_buy_rate` | 0.6 | the NPC traders' share of `value_cents` (0..=1) |
| `npc_buy_rates` | empty | per-region rates that replace the default (0..=1, regions must exist) |
| `buyback_ticks` | 1440 | how long a sale to a trader can be bought back (ticks; 0 = never); 1440 is 24 hours at one tick per minute |

`SpawnRules` (see the spawning table above): `alive_per_danger` (0..=100),
`chance_per_danger` (0..=1), `level_bonus_per_danger` (0..=10),
`drop_rate_per_level` (0..=10).

Invalid rules (or data) are refused with a `SetupError`. The rules are part of
the world's setup, so replays record them (see Replays).

## Replays

The world is deterministic: a seed, a setup and the actions of every tick
reproduce every state. The setup is a `WorldSetup { data, rules }`, the world's
`Sim::Setup`. Record and verify with core:

```rust
let setup = WorldSetup { data, rules };              // or WorldSetup::sample()
let (end, rep) = game_core::replay::record::<WorldState>(seed, &setup, &inputs);
let again = game_core::replay::verify::<WorldState>(&rep, &setup)?;
```

A replay (`replay 4`) records the setup on its `setup` line as two named
fingerprints (`sim::setup_parts`):

- `data`: `sim::data_hash`, over every record of every file, not the comments or
  the formatting;
- `rules`: `sim::rules_hash`, over the rules' canonical encoding.

`verify` refuses a setup whose fingerprints differ, before building or running
anything, with `ReplayError::SetupMismatch`. The error names each part that
differs, with both fingerprints, so it says whether the data set, the rules or
both changed:

```text
replay 4
seed 20261206
schema e0fa7c729e0809c4
setup data=08d3147989ae01d3 rules=35bce2a97397739b
start ...
```

```text
the setup differs from the replay's: rules (replay 35bce2a97397739b, given ...)
```

Old files are refused with an error that says why. `replay 2` has no `setup`
line, so the data and rules it was made with are unknown. `replay 3` has one
unnamed fingerprint, which can't say which part differs. None of them would
verify anyway, because the world's state schema has changed since.

`Sim::new(seed, &setup)` panics on an invalid setup; `WorldSetup::build(seed)`
returns the `SetupError` instead. `from_data_with` checks the data the world
relies on, so a hand-built `DataSet` that breaks it is refused instead of
panicking or misbehaving mid-game:

- links go to known regions, with `travel_ticks >= 1`;
- tax rates are in 0..=1;
- danger is at most 10;
- spawns name known enemies, with weight >= 1;
- no `prices.txt` floor is above its base price (the floor is a promise, and a
  trader's offer is capped at its base price).

`docs/replay-setup-proposal.md` records how this came about.

## Rejections, in check order

| action | rejections |
|---|---|
| `Spawn` | `ReservedEntity` (id >= 2^62), `EntityExists`, `UnknownRegion` |
| `Travel` | `UnknownEntity`, `NotIdle`, `NotLinked` |
| `Deposit` | `UnknownEntity`, `BadAmount` (< 1 cent), `Overflow` |
| `Grant` | `UnknownEntity`, `UnknownItem`, `ZeroQty`, `Overflow` |
| `List` | `UnknownEntity`, `NotIdle`\*, `WrongRegion`, `ZeroQty`, `BelowMinPrice`, `PriceTooHigh`, `NotEnoughItems` |
| `Cancel` | `UnknownEntity`, `UnknownListing`, `NotSeller`, `NotIdle`\*, `WrongRegion`, `Overflow` |
| `Buy` | `UnknownEntity`, `UnknownListing`, `NotIdle`\*, `WrongRegion`, `OwnListing`, `ZeroQty`, `ExceedsListed`, `InsufficientFunds`, `Overflow` |
| `SellToTrader` | `UnknownEntity`, `NotIdle`\*, `WrongRegion`, `ZeroQty`, `NotEnoughItems`, `BelowMinPrice`, `Overflow` |
| `BuyFromTrader` | `UnknownEntity`, `NotIdle`\*, `WrongRegion`, `ZeroQty`, `NotForSale`, `InsufficientFunds`, `Overflow` |
| `BuyBack` | `UnknownEntity`, `UnknownBuyback` (also when expired), `NotSeller`, `NotIdle`\*, `WrongRegion`, `ZeroQty`, `ExceedsListed`, `InsufficientFunds`, `Overflow` |
| `Despawn` | `UnknownEnemy` |

\* only under `MarketAccess::AtMarket`, the default.

## Not modelled yet

- Item holdings are plain counts per item, with no slots or carry weight (the
  `game-items` inventory is not used yet).
- Enemies don't roam, don't expire on their own and don't fight: combat is
  another front, which reads `WorldState::enemies` and sends `Despawn`.
- Traders have unlimited money and unlimited stock; their prices don't move
  with supply or demand.
- The world has no fixed tick length, so time-based rules (the buyback window)
  are set in ticks.

## Scripts

```sh
. crates/world/env.sh             # Rust toolchain on PATH, by absolute path (source it)
crates/world/run-tests.sh         # hand-check everything (see --help)
crates/world/run-tests.sh list    # only the tests and what they check
crates/world/run-tests.sh tests --filter trader::
crates/world/run-tests.sh mutants --filter spawn
crates/world/run-tests.sh core       # the core replay tests changed for setups
crates/world/stress.sh               # stress tests, hard cap 10 minutes (also: run-tests.sh stress)
```

`run-tests.sh` prints, for every test, what it checks (with the expected numbers
and how they are computed), its source and its complete output. It then runs
clippy, the whole workspace test suite, and the planted bugs: each patch in
`mutants/` breaks the code on purpose and must make at least one test fail. The
output is also saved to `target/world-hand-check.log`.

`stress.sh` runs the stress tests (`tests/stress/`: long runs, 20 000 players,
100 000 listings, hostile input, limits, corrupted files) in release mode,
hard-capped at 10 minutes including the build. They are `#[ignore]`d, so the
normal runs don't include them. Their findings are documented, not fixed, in
`docs/stress-report.md`.

`mutants/` follows the format of `tools/mutants/` (paths from the workspace root).
The `mutants` section also runs the `world-*` and `core-*` patches of
`tools/mutants/` against their crate's suite. It applies them with `patch -p1`,
because `tools/mutants.sh` uses `git apply`, which skips every patch silently
when the git root is not the workspace root, as in this checkout.
