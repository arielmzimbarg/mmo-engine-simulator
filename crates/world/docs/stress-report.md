# Stress report: the world (and the core replay and snapshot code it uses)

**What this is.** A stress run of the world simulation: scale, long runs,
hostile input, limits, corrupted files. **Bugs found here are documented, not
fixed** (as requested). Every finding has a reproduction in
`tests/stress/robustness.rs` or `tests/stress/scale.rs`, which fails until it
is fixed.

**How to run:** `crates/world/stress.sh`. One command, **hard-capped at 10
minutes** for everything, including the release build (`timeout 600`). Each
test also has its own time budget and stops early when it runs out. The stress
tests are `#[ignore]`d, so `cargo test` and the normal hand-check run stay fast.
Output: `target/world-stress.log`, with a summary at the end (`FINDING`, `NOTE`
and `METRIC` lines).

**Last run:** 174 s of the 600 s cap, release build, one test at a time. 9
tests passed; **2 failed, with 9 findings**. Numbers below are from that run.

## Results

| test | what it does | result |
|---|---|---|
| `scale::long_runs_stay_deterministic_and_conserve_money_and_items` | 3 seeds x 50 000 ticks of a busy 60-player game (6 actions/tick). Two independent runs are compared every 500 ticks; money and items are checked every 50 ticks (i128 books). | **pass**: 150 000 ticks, always identical, conservation exact |
| `scale::twenty_thousand_players_travel` | 20 000 players, all travelling, 300 ticks; snapshot of the big state | **pass**: 846 673 arrivals, 3.3 ms/tick |
| `scale::a_hundred_thousand_listings` | 100 000 listings on one market, then every one bought | **pass**: 2.3 µs per list, 0.76 µs per buy |
| `scale::buybacks_pile_up_to_the_window_and_stop` | 500 sales to a trader per tick for 1 700 ticks (window 1 440) | **pass**: holds exactly 720 000 and stops (see P2) |
| `scale::two_hundred_regions_full_of_enemies` | 200 regions, danger 10, up to 20 enemies each | **pass**: 4 000 enemies, caps held (see P3) |
| `robustness::hostile_actions_never_panic_and_keep_the_books` | random actions of every kind with extreme values (0, 1, `MAX`, `MIN`, negatives, reserved ids, unknown regions and items), 4 a tick, 200 ticks per seed | **pass**: 4 402 400 actions on 5 503 seeds, 0 panics, every rejection left the state unchanged, conservation exact |
| `robustness::counters_and_ticks_at_their_limits` | the tick counter and id counters at their maximum | **FAIL**: 5 panics (F3) |
| `robustness::inconsistent_states_do_not_crash_the_next_tick` | states whose internal links are broken, restored from a snapshot | **FAIL**: 4 panics (F1) |
| `robustness::mutated_replay_text_never_panics` | every single-character deletion, duplication and replacement of an 8 311-character world replay (24 933 texts); parse, then verify what still parses | **pass** (no panics), but see F2 |
| `robustness::corrupted_snapshots_are_refused_without_panicking` | a 6 092-byte snapshot cut to every length, plus random bit flips and extra bytes (3 264 416 files) | **pass**: 0 accepted, 0 panics |
| `robustness::a_long_replay_round_trips` | record, write, parse and verify a 20 000-tick replay; then refuse it with other rules | **pass** (see P1 for the time) |

## Findings (not fixed)

### F1. A state whose internal links are broken crashes the next tick (medium)

The world relies on invariants that it only enforces while building the state
(`from_data_with`) and while applying actions. But every field of `WorldState`
is public, and `Snapshot::restore` accepts any bytes whose checksum matches (the
checksum catches accidental corruption, but not a save written by buggy code or
edited on purpose). A state that breaks an invariant then **panics** instead of
rejecting the action:

| broken state, then | panics at | message |
|---|---|---|
| a listing (and its buyer) in a region not on the map; `Buy` | `market.rs:267` (`split_sale`) | `sales only happen in known regions` |
| a listing whose seller doesn't exist; `Buy` | `market.rs:245` | `entities are never removed` |
| a region's spawn list names an enemy not in the bestiary; the next tick | `spawn.rs:124` | `validated data: spawns name known enemies` |
| a buyback (and its player) in a region not on the map; `BuyBack` | `trader.rs:266` (`self.regions[&region]`) | `no entry found for key` |

One similar case did **not** panic: spawn rules far outside their range (a
spawn chance of 1 000 000 per danger level), because `Rng::chance` clamps the
chance to 1.

**Impact:** a corrupted or hand-edited save, or a caller that mutates the public
fields, can crash the server. Normal play through actions can't reach these
states: 4.4 million hostile actions never did.

**Directions (not done):**
- validate a restored state's invariants, e.g. a `WorldState::check` run after
  `restore`;
- turn these `expect`s into rejections;
- make the fields private behind accessors.

### F2. A replay verifies states, not its action list (medium, for audit/anti-cheat)

**3 036 of the 4 932 mutated replays that still parse also verify
successfully.** The mutations change actions that were *rejected* in the
recorded game, for example:

```text
  List{entity=2 region=wolfwood ...}   ->  List{entity=22 region=wolfwood ...}   (no player 22)
  List{entity=2 region=wolfwood ...}   ->  List{entity=2 region=olfwood ...}     (no such region)
```

A rejected action changes nothing, so every checksum still matches. Changing a
rejected action into another rejected one, adding one, or removing one is
invisible to `verify`.

**Impact:**
- "This replay verifies" proves the sequence of states, not that the file's
  action list is the one that was recorded.
- For a replay used as evidence (disputes, anti-cheat, audit logs), the rejected
  actions in it can't be trusted.
- A replay can't be tampered with to reach a different state.

**Directions (not done):** this is a `game-core` format question, so it would
need your approval.
- include a hash of each tick's actions in the tick line, next to the state
  checksum; or
- fold the actions into the checksum chain.

### F3. Counters and the tick panic at their limits (low)

| case | panics at | message |
|---|---|---|
| `Travel` when `tick + travel_ticks` overflows `u64` | `travel.rs:192` | `arrive_tick overflow` |
| `step` when `tick` is `u64::MAX` | `travel.rs:158` | `tick overflow` |
| `List` when `next_listing` is `u64::MAX` | `market.rs:190` | `listing id overflow` |
| `SellToTrader` when `next_buyback` is `u64::MAX` | `trader.rs:188` | `buyback id overflow` |
| the spawn step after 2^62 enemies (id range used up) | `spawn.rs:129` | `enemy id range exhausted` |

**Impact:** unreachable in practice. It would take 2^64 ticks, listings or sales,
or 2^62 spawns: at a million a second, about 146 000 years for 2^62. They are
deliberate `expect`s that turn an impossible overflow into a loud stop. They are
reachable only by setting the public fields (see F1).

**Direction (not done):** leave them, or reject instead of panicking (`Travel`
could return a rejection when the arrival tick overflows).

## Performance findings (not fixed)

Speeds are from the last run on this machine. The ratios matter more than the
absolute values.

### P1. Replays spend almost all their time checksumming the whole state

`replay::record` and `verify` (core, `replay.rs:141-145` and `:203-209`) encode
and hash the **entire** state after every tick. In the 20 000-tick replay (final
state 0.5 MB):

| step | time |
|---|---|
| record | 19.8 s |
| verify | 13.6 s, **about 680 µs per tick** |
| the simulation alone, for comparison | 3-7 µs per tick (150 000-330 000 ticks/s in the long runs, with a 1.5 MB state) |

So **about 99% of replay time is checksumming**, and it grows with the size of the
state. At the sizes this run reached:
- a 5.5 MB state (100 000 listings) costs 16.7 ms per checksum;
- a 44.7 MB state (a full buyback window, P2) costs 132 ms just to encode.

A long replay of a big world becomes impractical.

**Directions (not done, core):** incremental or structural hashing (hash only
what changed), or checksum every N ticks plus the final one.

### P2. Buyback expiry scans every open buyback every tick

`expire_buybacks` (`trader.rs:291`) runs `retain` over all open buybacks at the
start of every tick.
- With 500 sales to traders per tick and the 1 440-tick window, 720 000
  buybacks are open.
- The tick then costs 22.6 ms, against 2.95 ms while the window was filling.
- The state is 44.7 MB.

The count is bounded (window x sales per tick, as designed and checked), but the
scan is O(open buybacks) per tick.

**Direction (not done):** keep buybacks ordered by expiry tick and remove from the
front.

### P3. The spawn step is O(regions x enemies)

For each region, `spawn.rs:107` counts its enemies by scanning all enemies. With
200 regions and 4 000 enemies a tick costs 5.7 ms, against 2.0 ms on the empty
map, and it grows with both numbers.

**Direction (not done):** keep a per-region count.

### P4. Unsold listings never expire, so a long game's state keeps growing

Nothing removes a listing except a purchase or its seller's `Cancel`.
- In the busy 50 000-tick games, 27 500 unsold listings accumulated (about 0.55 per
  tick) and the state reached 1.5 MB.
- Ticks slowed from about 290 000/s to about 150 000/s (first vs last 2 000 ticks).
- Checksums, snapshots and replays (P1) grow with it.

This is not a bug against any requirement (listings were never specified to
expire), but it is unbounded growth. Events do **not** grow: the current tick
held 0-3 events at the end of every long run.

**Direction (not done):** a listing lifetime (like the buyback window) that
returns unsold items, or a cap per seller.

### P5. `market(region)` scans every listing of every region

3.6 ms with 100 000 listings. It's a query, not part of the tick.

**Direction (not done):** index listings by region.

## Observations (working as designed)

- **Hostile input:** 4 402 400 actions with extreme values, 0 panics. Every
  rejection left the state identical, and money and items were conserved exactly
  (checked with i128 books).
- **Determinism:** 3 x 50 000 ticks, two independent runs identical at every
  checkpoint.
- **Corrupted snapshots:** 3 264 416 corruptions (every truncation, random bit
  flips, extra bytes): none accepted, none panicked.
- **Replay text:** no mutation made the parser or `verify` panic. The 1 896 that
  still parse but don't verify are refused with a schema, setup or divergence
  error, as they should be.
- **A replay against other rules** is refused before running (`SetupMismatch`).
- **A region treasury at `i64::MAX`** rejects every taxed sale in that region
  (`Overflow`), which is consistent, but a full treasury blocks its market. It
  would take about 9.2 x 10^18 cents of fees.
- **A sale to a trader at tick `u64::MAX - 1`** gets a buyback that never expires
  (`expires` saturates at `u64::MAX`). Unreachable.

## Test-harness problems found and fixed during the run

These were in my stress-test code, not in the engine, and had to be fixed for
the results to be valid:

1. **The whole run aborted (SIGABRT) when a test failed.** A guard that silenced
   the panic hook for a whole test restored it in `Drop` while the failing test
   was unwinding. `std::panic::set_hook` panics on a panicking thread, so it was a
   double panic. Now `no_panic` silences the hook only around each guarded call.
2. **A false "12 corrupted snapshots accepted".** Random bit flips sometimes
   flipped the same bit twice, which gives back the original bytes. Those are now
   skipped.
3. **The long-run test only covered one seed.** A conservation check after every
   tick scanned the growing listings (P4) and used up the shared budget. Each seed
   now has its own budget, and conservation is checked every 50 ticks and at the
   end; every tick's trades are still booked.
4. **One inconsistent-state case never reached its target.** The player couldn't
   afford the buyback, so the action was rejected before the lookup that panics.
5. **The summary missed the first finding of each failing test.** With
   `--nocapture` it shares a line with `test name ...`. The summary now matches
   anywhere on a line.

## Time budget

Per-test budgets (seconds):
- long runs 3 x 28
- 20 000 players 30
- listings 40
- buybacks 60
- regions 30
- hostile actions 60
- replay-text fuzz 45
- snapshot fuzz 30
- long replay 60

That is 439 s at most, plus the build, inside the 600 s hard cap. The last run
took 174 s in total, because most tests finish their work before their budget.
The long replay's recording step is not budget-limited (about 20 s here); on a
much slower machine the hard cap still stops the run, and the summary says
`TIMEOUT`.
