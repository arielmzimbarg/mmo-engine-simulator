# Contracts — version 0

The contracts are the data every front exchanges: the Rust types in
`crates/contracts/src/types.rs` and the text files that hold them. Sample files
live in `data/sample/`.

**Version rule.** `CONTRACTS_VERSION` (in `crates/contracts/src/lib.rs`) is `0`.
Any change to a contract (a type, field, unit, allowed value, or file format)
must bump it. A test pins a fingerprint of every spec per version, so changing a
spec without bumping the version fails the build's tests. Every file names its
version in its header, and files with a different version are rejected.

The reference tables below are generated from `crates/contracts/src/spec.rs`;
a test fails if they drift. Regenerate them with
`cargo test -p game-contracts -- --ignored regenerate_docs`.

## Units and conventions

| Thing | Representation | Example |
|---|---|---|
| Money | integer **cents** (`game_core::Money`, i64); keys end in `_cents` | `value_cents = 750` is 7.50 |
| Fractions (rates, chances) | `game_core::Fixed`, scale **10 000** (4 decimals), canonical text, 0..=1 | `tax_rate = 0.05` |
| Weight | integer grams; keys end in `_g` | `weight_g = 3200` |
| Time | integer ticks; keys end in `ticks` | `travel_ticks`, `ticks = 5` |
| Stats | integer points (`u32`; bonuses `i32`) | `attack = 12` |
| Counts / quantities | `u32` | `stack_max = 20` |
| Weights (random choice) | relative `u32`; chance = weight / sum of weights | `spawn = wolf 5` |

## IDs

- **Content ids** (`CharacterId`, `ItemId`, `EnemyId`, `DropTableId`, `RecipeId`,
  `RegionId`): slugs of 1..=32 characters, first `a-z`, then `a-z`, `0-9`, `_`.
  Each kind is a separate Rust type. A record's id is its `[id]` header.
- **`EntityId`**: a `u64` naming one runtime instance (a particular character or
  enemy in a running game). Used only in events; assigned by the simulation.

## File format

```text
# Comment lines, only at the very top of the file.
contracts 0 items

[healing_herb]
name = Healing Herb
kind = material

[iron_ore]
name = Iron Ore
kind = material
```

The format is strict so that every valid file has exactly one spelling and
writes back byte-identically:

- UTF-8, LF line endings, a final newline, no tabs, no trailing spaces.
- Optional `#` comments at the top only (`#` or `# text`).
- Header `contracts <version> <kind>`.
- Each record: one blank line, then `[id]`, then `key = value` lines.
- Records sorted by id; no duplicates.
- Keys in the order of the tables below. `1` = exactly once; `1+`/`0+` =
  repeatable, consecutive. Repeated lines keep their order (it matters for drops).
- Numbers are canonical: no leading zeros, no `+`, no `-0`; fractions without
  trailing zeros (`0.5`, not `0.50`).
- References must name ids defined in the data set.

Every error is reported as `file:line: message`, e.g.
`items.txt:14: stack_max: 0 is out of range (must be >= 1)`.

You don't have to type the strict form by hand. Write a file loosely (any
spacing, CRLF, keys and records in any order, `key=value`, `0.50`, `007`,
comments anywhere, even no header) and run

```sh
cargo run -p game-contracts --bin contracts-fmt -- data/sample            # rewrite in place
cargo run -p game-contracts --bin contracts-fmt -- --check data/sample    # exit 1 if not canonical
```

It rewrites the files canonically, but only if the whole directory then passes
the strict loader; errors point at lines of your original file. Comments are
moved to the top (it says so). It never changes ids or the text of values, and
it does not migrate between contract versions. The strict loader itself never
accepts the loose form. Details: `crates/contracts/src/fmt.rs`.

## Shared types

`StatBlock` (characters and enemies): `max_hp`, `attack`, `defense`, `speed`,
`crit_chance`. Stored inline in the record's keys.

`Ingredient`: an item id and a quantity (`<item_id> <qty>`), used by recipes.

## characters.txt — `Character`

Starting stats for a new player character of an archetype.

<!-- BEGIN characters -->
Record id: character archetype id.

| key | value | count | meaning (unit) |
|---|---|---|---|
| `name` | `text` | 1 | display name |
| `max_hp` | `u32 >= 1` | 1 | maximum hit points (points) |
| `attack` | `u32` | 1 | attack (points) |
| `defense` | `u32` | 1 | defense (points) |
| `speed` | `u32 >= 1` | 1 | turn order, higher acts first (points) |
| `crit_chance` | `fixed 0..=1` | 1 | critical hit chance per attack (fraction) |
| `carry_g` | `u32` | 1 | carry capacity (grams) |
| `start_cents` | `cents >= 0` | 1 | starting money (cents) |
<!-- END characters -->

## items.txt — `Item`

`ItemKind` is one of `weapon`, `armor`, `consumable`, `material`, `tool`.
Only consumables may have `heal_hp > 0`. `value_cents` is a reference value
for balancing and NPC pricing, not a market price.

<!-- BEGIN items -->
Record id: item id.

| key | value | count | meaning (unit) |
|---|---|---|---|
| `name` | `text` | 1 | display name |
| `kind` | `weapon|armor|consumable|material|tool` | 1 | item category |
| `stack_max` | `u32 >= 1` | 1 | most units per inventory slot (count) |
| `weight_g` | `u32` | 1 | weight of one unit (grams) |
| `value_cents` | `cents >= 0` | 1 | reference value of one unit, not a market price (cents) |
| `attack_bonus` | `i32` | 1 | attack while equipped (points) |
| `defense_bonus` | `i32` | 1 | defense while equipped (points) |
| `heal_hp` | `u32` | 1 | hit points restored when consumed; 0 unless consumable (points) |
<!-- END items -->

## enemies.txt — `Enemy`

<!-- BEGIN enemies -->
Record id: enemy type id.

| key | value | count | meaning (unit) |
|---|---|---|---|
| `name` | `text` | 1 | display name |
| `level` | `u32 >= 1` | 1 | level |
| `max_hp` | `u32 >= 1` | 1 | maximum hit points (points) |
| `attack` | `u32` | 1 | attack (points) |
| `defense` | `u32` | 1 | defense (points) |
| `speed` | `u32 >= 1` | 1 | turn order, higher acts first (points) |
| `crit_chance` | `fixed 0..=1` | 1 | critical hit chance per attack (fraction) |
| `xp` | `u32` | 1 | experience granted when defeated (points) |
| `drops` | `drop_table_id` | 1 | drop table rolled when defeated |
<!-- END enemies -->

## drops.txt — `DropTable`, `DropEntry`

The table is rolled `rolls` times. Each roll picks one `entry` or nothing,
with chance `weight / (sum of entry weights + nothing_weight)`; the quantity is
uniform in `min_qty..=max_qty`. Entry order is significant: it maps the random
draw (from the `LOOT` stream) to an entry.

<!-- BEGIN drops -->
Record id: drop table id.

| key | value | count | meaning (unit) |
|---|---|---|---|
| `rolls` | `u32 >= 1` | 1 | independent rolls (count) |
| `nothing_weight` | `u32` | 1 | relative weight of dropping nothing on a roll |
| `entry` | `<item_id> <weight >= 1> <min_qty >= 1> <max_qty >= min_qty>` | 1+ | item, relative weight, quantity range (count); no item twice |
<!-- END drops -->

## recipes.txt — `Recipe`, `Ingredient`

One craft consumes all `input`s and produces `output` after `ticks` ticks.

<!-- BEGIN recipes -->
Record id: recipe id.

| key | value | count | meaning (unit) |
|---|---|---|---|
| `output` | `<item_id> <qty >= 1>` | 1 | what one craft produces (count) |
| `ticks` | `u32 >= 1` | 1 | time for one craft (ticks) |
| `input` | `<item_id> <qty >= 1>` | 1+ | consumed per craft (count); no item twice; never the output item |
<!-- END recipes -->

## regions.txt — `Region`, `RegionLink`, `Spawn`

Links are two-way: if A links to B, B must link to A with the same
`travel_ticks`. A region with no `spawn` lines is safe.

<!-- BEGIN regions -->
Record id: region id.

| key | value | count | meaning (unit) |
|---|---|---|---|
| `name` | `text` | 1 | display name |
| `tax_rate` | `fixed 0..=1` | 1 | tax on each trade's value, paid by the seller (fraction) |
| `danger` | `u32 0..=10` | 1 | danger level |
| `link` | `<region_id> <travel_ticks >= 1>` | 0+ | travel link (ticks); no region twice, not itself |
| `spawn` | `<enemy_id> <weight >= 1>` | 0+ | enemy that can appear, relative weight; no enemy twice |
<!-- END regions -->

## prices.txt — `RegionPrices`, `PriceEntry`

One record per region (the record id is a region id). The economy is
player-driven: players set actual prices; these bands bound what NPC traders
pay and charge.

<!-- BEGIN prices -->
Record id: region id (must exist in regions.txt).

| key | value | count | meaning (unit) |
|---|---|---|---|
| `price` | `<item_id> <base_cents> <floor_cents> <ceiling_cents>` | 1+ | price band for one unit (cents); 0 <= floor <= base <= ceiling; no item twice |
<!-- END prices -->

## events.txt — `EventRecord`, `GameEvent`

An event log: one event per line, `<tick> <kind> key=value ...`, keys in the
order below, ticks never decreasing. Header and comments as in other files;
one blank line after the header if there are events.

```text
contracts 0 events

5 defeated entity=1001 by=1
12 trade region=millbrook seller=1 buyer=2 item=wolf_pelt qty=2 unit_cents=65 tax_cents=7
```

<!-- BEGIN events -->
### `moved` — an entity finished travelling between linked regions

| key | value | count | meaning (unit) |
|---|---|---|---|
| `entity` | `entity_id` | 1 | who moved |
| `from` | `region_id` | 1 | origin |
| `to` | `region_id` | 1 | destination (linked to origin) |

### `damage` — damage dealt after defense

| key | value | count | meaning (unit) |
|---|---|---|---|
| `attacker` | `entity_id` | 1 | who hit |
| `target` | `entity_id` | 1 | who was hit |
| `amount` | `u32` | 1 | hit points lost (points) |
| `crit` | `true|false` | 1 | critical hit |

### `defeated` — an entity reached 0 hit points

| key | value | count | meaning (unit) |
|---|---|---|---|
| `entity` | `entity_id` | 1 | who fell |
| `by` | `entity_id` | 1 | who dealt the last hit |

### `item_dropped` — items dropped into a region

| key | value | count | meaning (unit) |
|---|---|---|---|
| `region` | `region_id` | 1 | where |
| `source` | `entity_id` | 1 | who dropped them (e.g. a defeated enemy) |
| `item` | `item_id` | 1 | what |
| `qty` | `u32 >= 1` | 1 | how many (count) |

### `item_crafted` — a craft finished

| key | value | count | meaning (unit) |
|---|---|---|---|
| `crafter` | `entity_id` | 1 | who crafted |
| `recipe` | `recipe_id` | 1 | recipe used |
| `qty` | `u32 >= 1` | 1 | output items created (count) |

### `trade` — a completed trade; buyer pays unit_cents * qty, seller receives that minus tax_cents

| key | value | count | meaning (unit) |
|---|---|---|---|
| `region` | `region_id` | 1 | market region |
| `seller` | `entity_id` | 1 | seller |
| `buyer` | `entity_id` | 1 | buyer (not the seller) |
| `item` | `item_id` | 1 | item traded |
| `qty` | `u32 >= 1` | 1 | units (count) |
| `unit_cents` | `cents >= 0` | 1 | price per unit (cents) |
| `tax_cents` | `cents 0..=unit_cents*qty` | 1 | tax paid by the seller (cents) |
<!-- END events -->

## Changing a contract

1. Edit `types.rs`, `spec.rs`, the parser/writer, and the sample files.
2. Bump `CONTRACTS_VERSION` and update the headers of all data files.
3. Run `cargo test -p game-contracts`. The fingerprint test prints the new
   fingerprint; add it to the pinned list. Regenerate the docs tables.
4. Show the owner the change before writing logic that depends on it.
