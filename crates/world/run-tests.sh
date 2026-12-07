#!/usr/bin/env bash
# Hand-check runner for the game-world tests.
#
# For every test in crates/world/tests/suite it prints, in order:
#   1. what the test sets up and checks, with the expected numbers and how they
#      are computed (the descriptions at the bottom of this file);
#   2. the test's source code, exactly as it is in the file;
#   3. the complete cargo output of running that one test.
# The same for the core tests that were added or changed for replay setups
# (the `core` section). Then clippy and the whole workspace test suite
# (complete output), and the planted-bug check: every patch in
# crates/world/mutants/ and the world and core patches in tools/mutants/ is
# applied in turn; the full patch, the complete output of that crate's test
# suite and the tests that caught it are printed, and the sources are restored
# and verified byte for byte before the next one.
#
# Everything printed is also written to target/world-hand-check.log.
#
# Usage:
#   crates/world/run-tests.sh [section ...] [--filter TEXT] [--no-source] [--backtrace]
# Sections (default: all, in this order):
#   env        toolchain versions and paths
#   helpers    source of the shared test helpers (common.rs and the fixtures)
#   tests      every world test: description, source, output
#   core       the core replay tests added or changed for setups: description,
#              source, output
#   clippy     cargo clippy --workspace --all-targets -- -D warnings
#   workspace  cargo test --workspace (all crates, doc tests included)
#   mutants    planted bugs (world and core); each must make its crate's suite fail
#   stress     NOT in the default run: crates/world/stress.sh, the stress tests,
#              hard-capped at 10 minutes (findings: docs/stress-report.md)
#   list       only list the tests with their descriptions (runs nothing)
# Options:
#   --filter TEXT  only tests / mutants whose name contains TEXT
#   --no-source    don't print test source code
#   --backtrace    RUST_BACKTRACE=1 (default 0: panics print message and location only)
#
# Exit code: 0 when every selected section passes.
set -u

WORLD="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$WORLD/../.." && pwd)"
SUITE="$WORLD/tests/suite"
CORE_SUITE="$ROOT/crates/core/tests/suite"
LOG="$ROOT/target/world-hand-check.log"

# shellcheck source=env.sh
. "$WORLD/env.sh" || { echo "toolchain not available (see $WORLD/env.sh)"; exit 2; }
cd "$ROOT" || exit 2

sections=(); filter=""; show_source=1; export RUST_BACKTRACE=0
while [ $# -gt 0 ]; do
  case "$1" in
    --filter) filter="${2:-}"; shift 2 ;;
    --no-source) show_source=0; shift ;;
    --backtrace) export RUST_BACKTRACE=1; shift ;;
    env|helpers|tests|core|clippy|workspace|mutants|stress|list) sections+=("$1"); shift ;;
    -h|--help) sed -n '2,41p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown argument: $1 (see --help)"; exit 2 ;;
  esac
done
[ ${#sections[@]} -eq 0 ] && sections=(env helpers tests core clippy workspace mutants)

mkdir -p "$ROOT/target"
exec > >(tee "$LOG") 2>&1

rule() { printf '%s\n' "================================================================================"; }
thin() { printf '%s\n' "--------------------------------------------------------------------------------"; }
title() { echo; rule; echo "$*"; rule; }

declare -A result

# ---------------------------------------------------------------------------
# Descriptions: "@@ <module>::<test>" starts a block, the block runs until the
# next "@@". Printed verbatim.
# ---------------------------------------------------------------------------
describe() {
  awk -v want="@@ $1" '
    /^@@ / { on = ($0 == want); next }
    /^@@END/ { on = 0 }
    on { print }
  ' "${BASH_SOURCE[0]}"
}

# Described world tests (`@@ module::test`) and core tests (`@@ core::module::test`).
described_tests() {
  sed -n '/^__DESCRIPTIONS__$/,$p' "${BASH_SOURCE[0]}" | sed -n 's/^@@ \(.*\)$/\1/p' | grep -v '^core::'
}

described_core_tests() {
  sed -n '/^__DESCRIPTIONS__$/,$p' "${BASH_SOURCE[0]}" | sed -n 's/^@@ core::\(.*\)$/\1/p'
}

# Source of one test (in the world suite, or the suite directory given as $2):
# its doc comments and attributes, then `fn name(` up to the first line that is
# exactly `}`.
test_source() {
  local module=${1%%::*} name=${1#*::} dir=${2:-$SUITE}
  awk -v name="$name" '
    { line[NR] = $0 }
    $0 ~ "^(pub )?fn " name "\\(" { start = NR }
    start && !stop && NR >= start && $0 == "}" { stop = NR }
    END {
      if (!start) { print "(source not found)"; exit }
      s = start
      while (s > 1 && (line[s-1] ~ /^(\/\/\/|#\[)/)) s--
      for (i = s; i <= stop; i++) printf "%5d | %s\n", i, line[i]
    }
  ' "$dir/$module.rs"
}

all_tests() {
  cargo test -q -p game-world --test suite -- --list 2>/dev/null | sed -n 's/: test$//p'
}

# ---------------------------------------------------------------------------
section_env() {
  title "ENVIRONMENT"
  echo "workspace:        $ROOT"
  echo "world crate:      $WORLD"
  echo "log file:         $LOG"
  echo "RUSTUP_HOME:      $RUSTUP_HOME"
  echo "CARGO_HOME:       $CARGO_HOME"
  echo "RUSTUP_TOOLCHAIN: $RUSTUP_TOOLCHAIN"
  echo "RUST_BACKTRACE:   $RUST_BACKTRACE"
  echo "PATH:             $PATH"
  echo "cargo:            $(command -v cargo)  ($(cargo --version))"
  echo "rustc:            $(command -v rustc)  ($(rustc --version))"
  echo "clippy:           $(cargo clippy --version)"
  echo "patch:            $(command -v patch)  ($(patch --version | head -1))"
  result[env]=ok
}

section_helpers() {
  title "SHARED TEST HELPERS (tests/suite/common.rs, complete)"
  nl -ba "$SUITE/common.rs"
  for f in market::millbrook_pair market::market_world market::held market::wallet market::treasury \
           spawn::alive spawn::despawn_all spawn::always; do
    echo; thin; echo "fixture $f (tests/suite/${f%%::*}.rs)"; thin
    test_source "$f"
  done
  result[helpers]=ok
}

section_list() {
  title "TESTS AND WHAT THEY CHECK"
  local n=0
  for t in $(all_tests); do
    [ -n "$filter" ] && [[ "$t" != *"$filter"* ]] && continue
    n=$((n+1)); echo; thin; echo "[$n] $t"; thin
    describe "$t"
  done
  result[list]=ok
}

section_tests() {
  title "BUILDING THE TEST SUITE"
  if ! cargo test -p game-world --test suite --no-run; then
    result[tests]="FAILED (does not compile)"; return
  fi
  local tests; tests=$(all_tests)
  # Every test has a description and every description names a test.
  local missing="" stale=""
  for t in $tests; do [ -z "$(describe "$t")" ] && missing="$missing $t"; done
  for d in $(described_tests); do grep -qx "$d" <<<"$tests" || stale="$stale $d"; done
  [ -n "$missing" ] && echo "WARNING: tests without a description:$missing"
  [ -n "$stale" ] && echo "WARNING: descriptions of tests that don't exist:$stale"

  local n=0 pass=0 fail=0 failed=""
  local total; total=$(wc -w <<<"$tests")
  for t in $tests; do
    [ -n "$filter" ] && [[ "$t" != *"$filter"* ]] && continue
    n=$((n+1))
    title "TEST $n/$total  $t"
    echo "WHAT IT CHECKS"; thin
    describe "$t"
    if [ $show_source = 1 ]; then
      echo; echo "SOURCE (tests/suite/${t%%::*}.rs)"; thin
      test_source "$t"
    fi
    echo; echo "OUTPUT: cargo test -p game-world --test suite -- --exact $t --nocapture"; thin
    if cargo test -p game-world --test suite -- --exact "$t" --nocapture 2>&1; then
      echo ">>> PASS  $t"; pass=$((pass+1))
    else
      echo ">>> FAIL  $t"; fail=$((fail+1)); failed="$failed $t"
    fi
  done
  title "TESTS: $pass passed, $fail failed, $n run"
  [ $fail -gt 0 ] && echo "failed:$failed"
  if [ $fail -eq 0 ] && [ -z "$missing" ] && [ -z "$stale" ]; then result[tests]="ok ($pass passed)"
  else result[tests]="FAILED ($fail failed${missing:+, undescribed:$missing}${stale:+, stale descriptions:$stale})"; fi
}

section_core() {
  title "CORE REPLAY TESTS (added or changed for replay setups)"
  if ! cargo test -p game-core --test suite --no-run; then
    result[core]="FAILED (does not compile)"; return
  fi
  local all; all=$(cargo test -q -p game-core --test suite -- --list 2>/dev/null | sed -n 's/: test$//p')
  local n=0 pass=0 fail=0 failed="" stale=""
  for t in $(described_core_tests); do
    [ -n "$filter" ] && [[ "$t" != *"$filter"* ]] && continue
    if ! grep -qx "$t" <<<"$all"; then echo "WARNING: described core test $t does not exist"; stale="$stale $t"; continue; fi
    n=$((n+1))
    title "CORE TEST $n  $t"
    echo "WHAT IT CHECKS"; thin
    describe "core::$t"
    if [ $show_source = 1 ]; then
      echo; echo "SOURCE (crates/core/tests/suite/${t%%::*}.rs)"; thin
      test_source "$t" "$CORE_SUITE"
    fi
    echo; echo "OUTPUT: cargo test -p game-core --test suite -- --exact $t --nocapture"; thin
    if cargo test -p game-core --test suite -- --exact "$t" --nocapture 2>&1; then
      echo ">>> PASS  $t"; pass=$((pass+1))
    else
      echo ">>> FAIL  $t"; fail=$((fail+1)); failed="$failed $t"
    fi
  done
  echo; echo "ToySim (the core test simulation and its setup), crates/core/tests/suite/common.rs:"; thin
  nl -ba "$CORE_SUITE/common.rs"
  title "CORE TESTS: $pass passed, $fail failed, $n run"
  if [ $fail -eq 0 ] && [ -z "$stale" ]; then result[core]="ok ($pass passed)"
  else result[core]="FAILED ($fail failed${stale:+, stale descriptions:$stale})"; fi
}

section_stress() {
  title "STRESS: crates/world/stress.sh (hard cap 10 minutes; findings are documented in docs/stress-report.md)"
  # Run without the log tee of this script's own exec: stress.sh prints everything.
  if "$WORLD/stress.sh"; then result[stress]=ok
  else result[stress]="FAILED (see the findings above and docs/stress-report.md)"; fi
}

section_clippy() {
  title "CLIPPY: cargo clippy --workspace --all-targets -- -D warnings"
  if cargo clippy --workspace --all-targets -- -D warnings 2>&1; then result[clippy]=ok; else result[clippy]=FAILED; fi
}

section_workspace() {
  title "WHOLE WORKSPACE: cargo test --workspace"
  if cargo test --workspace 2>&1; then result[workspace]=ok; else result[workspace]=FAILED; fi
}

section_mutants() {
  title "PLANTED BUGS (mutants)"
  echo "Each patch breaks the code on purpose; the test suite must fail (\"caught\")."
  echo "A patch that leaves every test passing (\"MISSED\") means the tests have a hole."
  echo "Patches are applied with 'patch -p1 -d $ROOT --no-backup-if-mismatch --fuzz=0': as strict as 'git apply'"
  echo "(no fuzzy context), and it works whether or not the git"
  echo "root is the workspace root) and reverted with 'patch -R'."
  local src_files=("$WORLD"/src/*.rs "$ROOT"/crates/core/src/*.rs)
  local before; before=$(sha256sum "${src_files[@]}")
  local backup; backup=$(mktemp -d)
  mkdir -p "$backup/world" "$backup/core"
  cp -p "$WORLD"/src/*.rs "$backup/world/"
  cp -p "$ROOT"/crates/core/src/*.rs "$backup/core/"
  restore() { cp -p "$backup"/world/*.rs "$WORLD/src/"; cp -p "$backup"/core/*.rs "$ROOT/crates/core/src/"; }
  trap 'restore; echo "interrupted: sources restored"; exit 130' INT TERM

  echo; echo "Baseline (must pass first): cargo test -p game-world -p game-core --test suite"
  if ! cargo test -q -p game-world -p game-core --test suite 2>&1; then
    echo "baseline fails; fix the tests first"; result[mutants]="NOT RUN (baseline fails)"; rm -rf "$backup"; return
  fi

  local patches=("$WORLD"/mutants/*.patch "$ROOT"/tools/mutants/world-*.patch "$ROOT"/tools/mutants/core-*.patch)
  local n=0 caught=0 missed="" stale=""
  for p in "${patches[@]}"; do
    local name; name=$(basename "$p" .patch)
    [ -n "$filter" ] && [[ "$name" != *"$filter"* ]] && continue
    n=$((n+1))
    title "MUTANT $n  $name  (${p#"$ROOT"/})"
    cat "$p"
    thin
    if ! patch -p1 -d "$ROOT" --no-backup-if-mismatch --fuzz=0 --dry-run --silent < "$p" >/dev/null 2>&1; then
      echo ">>> STALE  $name (the patch no longer applies; regenerate it)"; stale="$stale $name"; continue
    fi
    # The crate is the name's prefix, as in tools/mutants.sh (core -> game-core).
    local crate="game-${name%%-*}"
    patch -p1 -d "$ROOT" --no-backup-if-mismatch --fuzz=0 --silent < "$p"
    echo "OUTPUT: cargo test -p $crate --test suite (with the bug in place)"; thin
    local out; out=$(cargo test -p "$crate" --test suite 2>&1); local rc=$?
    printf '%s\n' "$out"
    patch -R -p1 -d "$ROOT" --no-backup-if-mismatch --fuzz=0 --silent < "$p"
    if [ "$(sha256sum "${src_files[@]}")" != "$before" ]; then
      restore; echo "ERROR: sources differed after reverting $name; restored from backup"
    fi
    thin
    if [ $rc -ne 0 ]; then
      local by; by=$(grep -E '^test .* \.\.\. FAILED$' <<<"$out" | sed 's/^test \(.*\) \.\.\. FAILED$/\1/')
      if [ -z "$by" ]; then by="(no test failed: the build failed)"; fi
      echo ">>> caught  $name  by $(wc -l <<<"$by") test(s):"; sed 's/^/      /' <<<"$by"
      caught=$((caught+1))
    else
      echo ">>> MISSED  $name (every test passed with the bug)"; missed="$missed $name"
    fi
  done
  trap - INT TERM
  rm -rf "$backup"
  if [ "$(sha256sum "${src_files[@]}")" = "$before" ]; then echo; echo "sources verified unchanged after all mutants"; fi
  local leftovers; leftovers=$(find "$WORLD" "$ROOT/tools" -name '*.orig' -o -name '*.rej')
  if [ -n "$leftovers" ]; then echo "ERROR: patch left files behind:"; echo "$leftovers"; missed="$missed leftovers"; fi
  title "MUTANTS: $caught/$n caught${missed:+, missed:$missed}${stale:+, stale:$stale}"
  if [ -z "$missed" ] && [ -z "$stale" ] && [ $n -gt 0 ]; then result[mutants]="ok ($caught/$n caught)"
  else result[mutants]="FAILED ($caught/$n caught${missed:+; missed:$missed}${stale:+; stale:$stale})"; fi
}

for s in "${sections[@]}"; do "section_$s"; done

title "SUMMARY"
status=0
for s in "${sections[@]}"; do
  printf '  %-10s %s\n' "$s" "${result[$s]:-not run}"
  case "${result[$s]:-}" in ok*) ;; *) status=1 ;; esac
done
echo "  log: $LOG"
exit $status

# The descriptions follow, inside a quoted here-document so the file stays valid
# shell (`bash -n`); the script never runs past `exit` above anyway.
: <<'__END_OF_DESCRIPTIONS__'
__DESCRIPTIONS__

Note on fixtures: `world()` (common.rs) is the sample map with default rules
except that no enemies spawn (spawn chance 0), so travel/market/trader unit tests
see only their own events. `sample_world()` / `Sim::new` is the real game with
spawning; the spawn, replay and reference tests (and the conservation test) use it.

Note on events: the state keeps only the current tick's events (`tick_events`,
read with `events()`; `step` clears it first and returns the new tick's events).
Tests that need a history collect the events after every step, the way a game
does (`run_logged` in common.rs).

@@ market::regions_get_their_tax_rate_trader_and_an_empty_treasury
Setup: world() (sample data, default market rules).
Checks, per region (id order):
  ashford   tax 0.02 (raw 200), treasury 0, trader id 2^63,     NPC buy rate 0.6
  millbrook tax 0.05 (raw 500), treasury 0, trader id 2^63 + 1, NPC buy rate 0.6
  wolfwood  tax 0    (raw 0),   treasury 0, trader id 2^63 + 2, NPC buy rate 0.6
  DEFAULT_NPC_BUY_RATE is 0.6; market access is AtMarket.
  The catalog is every item of data/sample/items.txt with its value_cents:
  healing_herb 15, health_potion 120, iron_ingot 90, iron_ore 25, iron_sword 750,
  leather_armor 540, pickaxe 300, wolf_pelt 60.
  NPC floors = floor_cents from prices.txt:
    ashford   health_potion 90, iron_ingot 50, iron_ore 10
    millbrook health_potion 80, iron_ingot 60, iron_sword 500, leather_armor 350, wolf_pelt 40
    wolfwood  none (no prices.txt record)
  next_listing starts at 1.

@@ market::listing_moves_items_into_escrow_on_the_local_market
Setup (millbrook_pair): tick 1, entities 1 and 2 in millbrook; 1 has 5 wolf_pelt,
2 has 10.00 (1000 cents).
Checks:
  List 3 pelts at 65 in millbrook -> accepted; 1 now holds 2 pelts.
  listings == {1: seller 1, millbrook, wolf_pelt, qty 3, 65 cents}.
  market(millbrook) yields exactly listing 1; market(ashford) is empty.
  next_listing is 2.
  Listing 3 more pelts -> NotEnoughItems (the 3 listed are in escrow, only 2 held).
  Listing the last 2 at 70 -> accepted, and 1's holdings map becomes empty
  (no wolf_pelt=0 entry).
  No events: listing is not a trade.

@@ market::buyer_pays_seller_receives_total_minus_tax_and_the_region_keeps_the_tax
The same trade as data/sample/events.txt (2 wolf_pelt at 0.65 in millbrook).
Setup (millbrook_pair), tick 2: 1 lists 3 pelts at 65 (listing 1); tick 3: 2 buys 2.
Checks:
  buyer 2 pays 2 x 65 = 130: wallet 1000 - 130 = 870; holds 2 pelts.
  fee = 130 x 0.05 = 6.5 -> rounded half away from zero = 7.
  seller 1 receives 130 - 7 = 123; millbrook treasury = 7.
  listing 1 has 1 pelt left.
  tick 3's events are exactly one: Trade{millbrook, seller 1, buyer 2, wolf_pelt,
  qty 2, unit 65, tax 7}, and to_game_event gives Some(the identical contracts
  GameEvent::Trade).

@@ market::buying_the_last_units_closes_the_listing
Setup (millbrook_pair), one tick: list 3 pelts at 65, buy 1, buy 2.
Checks:
  the listing is removed once sold out; buyer holds 3 pelts.
  fee per purchase: 65 x 0.05 = 3.25 -> 3, then 130 x 0.05 = 6.5 -> 7; treasury 10.
  seller receives 195 - 10 = 185.
  buying from listing 1 again -> UnknownListing.

@@ market::tax_depends_on_the_region
Setup, one tick: 1 (ashford) and 3 (wolfwood) each get 10 iron_ingot and list all
10 at 85; 2 (ashford) and 4 (wolfwood) each deposit 100.00 and buy all 10.
Checks:
  ashford 2%: total 850, fee 850 x 0.02 = 17 -> seller 833, ashford treasury 17.
  wolfwood 0%: no fee -> seller 850, wolfwood treasury 0.
  millbrook treasury stays 0.

@@ market::a_buyer_may_spend_exactly_their_whole_wallet
Setup: 1 and 2 in millbrook; 1 gets 2 pelts, 2 deposits 130; tick 2: 1 lists 2 at 65.
Checks:
  2 buys both (total 130 = whole wallet) -> accepted, wallet 0.
  From the same state but with 129 cents -> InsufficientFunds, state unchanged.

@@ market::cancel_returns_the_unsold_units
Setup (millbrook_pair), tick 2: 1 lists 4 pelts at 65; 2 buys 1.
Checks:
  1 holds 1 pelt (5 - 4 listed).
  1 cancels listing 1 -> accepted; 1 holds 4 (1 kept + 3 unsold); no listings.
  cancelling listing 1 again -> UnknownListing.
  listing again gets id 2 (ids are never reused).

@@ market::the_seller_is_paid_while_away
Setup (millbrook_pair), tick 2: 1 lists 5 pelts at 1.00 in millbrook and leaves
for wolfwood (arrives tick 5).
  tick 3: 2 buys 2 (200, fee 10): 1 is still travelling; wallet 190.
  tick 5: 1 has arrived in wolfwood.
  tick 6: 2 buys the other 3 (300, fee 15): 1's wallet 475 = 500 - 25.
Both fees go to the region of the sale: millbrook treasury 25; wolfwood and
ashford 0 (not where the seller is).

@@ market::list_cancel_and_buy_work_in_each_region
For each region (ashford 2%, millbrook 5%, wolfwood 0%): 1 and 2 spawn there; 1
has 5 iron_ingot, 2 has 10.00. 1 lists 3 at 1.00 (listing 1) and 2 at 1.00
(listing 2): both accepted, 1 holds 0, the region's market shows 2 listings.
1 cancels listing 2: 2 ingots come back. 2 buys listing 1 (3 x 100 = 300): 2
holds 3 and has 700; 1 receives 300 - fee. Fee: ashford 300 x 0.02 = 6,
millbrook 300 x 0.05 = 15, wolfwood 0. That region's treasury holds the fee, the
other two hold 0. No listings left.

@@ market::an_arrival_can_trade_in_the_same_tick
Setup, tick 1: 1 in wolfwood with 1 pelt listed at 60; 2 in millbrook with 1.00
leaves for wolfwood (3 ticks, arrives at tick 4).
Checks:
  at tick 3 a buy by 2 -> NotIdle (still on the road).
  at tick 4 the same buy is accepted: arrivals happen before actions.
  2 holds 1 pelt; events are Moved then Trade, both at tick 4.

@@ market::invalid_market_actions_are_rejected_and_change_nothing
Setup (market_world), tick 1:
  1 in millbrook: 8 pelts granted, 3 listed at 65 (listing 1) -> holds 5; 10.00.
  2 in millbrook: 1.00.
  3 in ashford: 3 ingots granted, 1 listed at 90 (listing 2) -> holds 2; 100.00.
  4 travelling millbrook -> ashford: 100.00 and 1 health_potion.
Each action below must be rejected with exactly this reason and leave the whole
state identical (compared with ==):
  List  1 in ashford (is in millbrook)              WrongRegion
  List  1 in nowhere                                WrongRegion
  List  4 (travelling, default AtMarket)            NotIdle
  List  by unknown entity 9                         UnknownEntity
  List  qty 0                                       ZeroQty
  List  at 1 cent (millbrook minimum is 2)          BelowMinPrice
  List  at 0 cents                                  BelowMinPrice
  List  at -5 cents                                 BelowMinPrice
  List  2 at i64::MAX (total overflows)             PriceTooHigh
  List  6 pelts (holds 5)                           NotEnoughItems
  List  iron_ingot (holds none)                     NotEnoughItems
  List  unobtainium (not an item)                   NotEnoughItems
  Buy   1 from own listing 1                        OwnListing
  Buy   4 from listing 1 (3 left)                   ExceedsListed
  Buy   2 pelts = 130 with 100 cents                InsufficientFunds
  Buy   qty 0                                       ZeroQty
  Buy   2 from listing 2 (ashford market)           WrongRegion
  Buy   4 (travelling)                              NotIdle
  Buy   listing 99                                  UnknownListing
  Buy   by unknown entity 9                         UnknownEntity
  Cancel listing 1 by 2                             NotSeller
  Cancel listing 1 by 3                             NotSeller
  Cancel listing 99                                 UnknownListing
  Cancel by unknown entity 9                        UnknownEntity
  Deposit 0                                         BadAmount
  Deposit -1                                        BadAmount
  Deposit i64::MAX onto 10.00                       Overflow
  Deposit to unknown entity 9                       UnknownEntity
  Grant unobtainium                                 UnknownItem
  Grant qty 0                                       ZeroQty
  Grant u32::MAX pelts onto 5                       Overflow
  Grant to unknown entity 9                         UnknownEntity
Then 3 leaves ashford for wolfwood: cancelling listing 2 while travelling ->
NotIdle; after arriving in wolfwood (4 ticks) -> WrongRegion (must be at the
listing's market). Both leave the state unchanged.

@@ market::overflowing_wallets_and_counts_are_refused_before_anything_changes
Setup (market_world); 3 travels ashford -> millbrook (6 ticks) and arrives.
Checks:
  3 holds u32::MAX pelts; buying 1 from listing 1 -> Overflow, state unchanged
  (nothing was paid or moved).
  3's pelts cleared, seller 1's wallet set to i64::MAX: the same buy -> Overflow
  (seller can't receive the proceeds), state unchanged.

@@ market::rejected_market_actions_do_not_affect_the_checksum
Setup: two copies of market_world.
  a: one tick with [2 buys 1 from listing 1].
  b: one tick with [1 buys own listing, 2 buys 9 (too many), 2 lists at 1 cent,
     2 buys 1 from listing 1, 2 cancels 1's listing, 2 buys from ashford's listing].
Checks: both states have the same checksum (only the valid buy had an effect).

@@ market::money_and_items_are_conserved_on_random_scripts
Runs market_script (random actions of every kind, including Despawn,
BuyFromTrader and BuyBack) on the real game (Sim::new(seed, sample setup),
enemies spawning) for seeds 1..=40, 300 ticks each. Each tick is step(no
actions) then apply() per action, to see which deposits, grants and buybacks
were accepted; that puts the spawn step before the actions instead of after,
which can't affect money or items. Each tick's events are read after it.
After every tick:
  sum of wallets + sum of treasuries ==
    accepted deposits
    + everything traders paid when buying (money created)
    - what traders kept when selling: total - fee (money destroyed);
  no wallet is negative;
  items held + items listed == accepted grants - items sold to traders
    + items sold by traders (stock and buybacks), per item;
  no holdings entry has count 0, no listing has qty 0.
For every Trade event: the fee is exactly 0 in a region with tax rate 0, at
least 1 cent elsewhere except on buybacks (fee-free trader sales in taxed regions
are at most the number of buybacks accepted that tick); the seller kept
total - fee >= 1 cent.
Also: more than 100 trades, more than 20 sales to traders, more than 20 sales by
traders and more than 5 buybacks happened in total.

@@ market::taxed_sales_pay_at_least_one_cent_and_untaxed_sales_nothing
Setup, one tick: 1 (millbrook) lists 1 healing_herb at 10 (listing 1) and 1 at 2
(listing 2); 3 (wolfwood) lists 1 at 1 cent (listing 3); 2 (millbrook) buys 1 and
2, 4 (wolfwood) buys 3.
Checks (region, unit, fee):
  (millbrook, 10, 1)   10 x 0.05 = 0.5 -> rounds to 1
  (millbrook, 2, 1)    2 x 0.05 = 0.1 -> 0 -> raised to the 1-cent minimum
  (wolfwood, 1, 0)     rate 0 -> no fee (1 cent is allowed there: minimum price 1)
  seller 1 receives 9 + 1 = 10; seller 3 receives 1;
  treasuries: millbrook 2, wolfwood 0.

@@ market::fee_formula_examples
fee(total, rate) = 0 when rate = 0, else max(1 cent, round(total x rate)), ties
away from zero:
  total 130,  rate 0.05 -> 7     (6.5)
  total 65,   rate 0.05 -> 3     (3.25)
  total 10,   rate 0.05 -> 1     (0.5)
  total 2,    rate 0.05 -> 1     (0.1 -> 0 -> minimum)
  total 850,  rate 0.02 -> 17
  total 850,  rate 0    -> 0     (no fee at rate 0)
  total 1,    rate 0    -> 0
  total 1,    rate 0.05 -> 1     (the minimum takes the whole cent, which is why
                                  the minimum price exists)
  total 1000, rate 1    -> 1000

@@ market::min_unit_price_examples
min_unit_price(rate) = smallest unit price u with u - fee(u) >= 1.
Sample regions: ashford 2, millbrook 2, wolfwood 1 (tax-free); none for "nowhere".
  rate 0       -> 1      no fee: 1 cent keeps 1 cent
  rate 0.0001  -> 2      fee(1) = minimum 1 leaves 0; fee(2) = 1 leaves 1
  rate 0.05    -> 2
  rate 0.7499  -> 2      fee(2) = round(1.4998) = 1
  rate 0.75    -> 3      fee(2) = round(1.5) = 2 leaves 0; fee(3) = round(2.25) = 2 leaves 1
  rate 0.9     -> 6      fee(5) = round(4.5) = 5 leaves 0; fee(6) = round(5.4) = 5 leaves 1
  rate 0.9999  -> 5001   fee(5000) = round(4999.5) = 5000; fee(5001) = round(5000.4999) = 5000
  rate 1       -> none   the fee is always the whole total

@@ market::min_unit_price_matches_a_linear_scan_and_holds_for_every_quantity
For every rate from 0 to 0.9999 in steps of 0.0001 (10 000 rates):
  min_unit_price (binary search) == the first u = 1, 2, 3, ... with
  u - fee >= 1, where fee = 0 at rate 0 else max(1, (u x raw + 5000) / 10000),
  computed with plain integers.
For every 37th rate and the last 40 rates: for each unit price from the minimum to
minimum + 39 and each quantity 1..=60, the seller keeps total - fee >= 1 cent
(the claim in the market module docs that checking one unit is enough).
Rate 1 -> none.

@@ market::with_in_region_access_travellers_can_trade_in_their_origin_region
Setup with MarketRules { access: InRegion } (no spawning): 1 and 2 in millbrook; 1
gets 6 pelts, 2 deposits 10.00; 1 lists 2 at 65 (listing 1); both leave for
wolfwood (arrive tick 4).
Checks while both are travelling (still counted in millbrook):
  1 lists 1 at 70, 2 buys 1 from listing 1, 1 cancels listing 1,
  1 sells 1 to millbrook's trader -> all accepted.
  Listing or selling in wolfwood before arriving -> WrongRegion, state unchanged.
The same list and sell under the default rules (AtMarket) while travelling ->
NotIdle, state unchanged.

@@ market::market_rules_are_validated
Checks WorldState::from_data_with errors (SetupError) for MarketRules:
  default NPC rate 1.0001          -> NpcRateOutOfRange { region: None, rate 1.0001 }
  default NPC rate -0.0001         -> NpcRateOutOfRange { region: None, rate -0.0001 }
  millbrook override 1.0001        -> NpcRateOutOfRange { region: millbrook, ... }
  override for "nowhere"           -> UnknownRegion(nowhere)
Valid: default 1, wolfwood 0, millbrook 0.7 (bounds inclusive) -> rates per region
ashford 1, millbrook 0.7, wolfwood 0.
from_data_with(WorldRules::default()) == Sim::new(7, sample setup) == from_data(7).

@@ trader::offers_are_a_share_of_the_reference_value_but_never_below_the_floor
Offer = min(max(round(value_cents x NPC rate), floor from prices.txt), the
trader's own price if it stocks the item), default rate 0.6 (at 0.6 no offer
reaches a stock price; the cap has its own test):
  millbrook healing_herb    15 x 0.6 = 9    (no floor)
  ashford   iron_sword     750 x 0.6 = 450  (no floor in ashford)
  wolfwood  health_potion  120 x 0.6 = 72   (wolfwood has no prices record)
  ashford   leather_armor  540 x 0.6 = 324  (no floor in ashford)
  ashford   iron_ore        25 x 0.6 = 15   >= floor 10
  ashford   iron_ingot      90 x 0.6 = 54   >= floor 50
  millbrook wolf_pelt       60 x 0.6 = 36   < floor 40  -> 40
  millbrook iron_sword     750 x 0.6 = 450  < floor 500 -> 500
  millbrook iron_ingot      90 x 0.6 = 54   < floor 60  -> 60
  millbrook health_potion  120 x 0.6 = 72   < floor 80  -> 80
  ashford   health_potion  120 x 0.6 = 72   < floor 90  -> 90
  millbrook leather_armor  540 x 0.6 = 324  < floor 350 -> 350
  unknown region or unknown item -> none.
With default rate 0.5, millbrook 0.7, wolfwood 0:
  millbrook wolf_pelt 60 x 0.7 = 42 (>= 40); millbrook iron_sword 750 x 0.7 = 525
  (>= 500); ashford wolf_pelt 30 (no floor); ashford iron_ore 12.5 -> 13 (>= 10);
  ashford health_potion 60 -> floor 90; wolfwood (rate 0) -> 0.
With millbrook rate 0: wolf_pelt -> 0 even though millbrook has a floor of 40
(rate 0 means the trader buys nothing).

@@ trader::selling_to_the_trader_pays_the_offer_minus_the_fee
Setup: 1 in millbrook with 5 pelts; tick 2: sells 2 to millbrook's trader.
Checks:
  offer max(36, floor 40) = 40; total 80; fee 80 x 0.05 = 4; 1 receives 76 and
  holds 3 pelts; millbrook treasury 4.
  millbrook's trader id is 2^63 + 1 and is_npc says so.
  tick 2's events are exactly one: Trade{millbrook, seller 1, buyer trader,
  wolf_pelt, qty 2, unit 40, tax 4}.

@@ trader::the_fee_rules_apply_to_trader_sales
Setup: 1 in wolfwood and 2 in ashford, 1 healing_herb each (no floors); both sell
it to their region's trader (offer 15 x 0.6 = 9).
Checks:
  wolfwood 0%: no fee -> 1 receives 9; wolfwood treasury 0.
  ashford 2%: 9 x 0.02 = 0.18 -> 0 -> minimum 1 -> 2 receives 8; ashford treasury 1.

@@ trader::the_trader_ignores_auction_house_prices
Setup, tick 1: 1 lists 5 pelts at 500 and 2 buys them all (auction price 500);
3 has 1 pelt. Tick 2: 3 sells it to millbrook's trader.
Checks: the trade's unit price is 40 (max(60% of 60, floor 40)), not based on
500; 3 receives 40 - fee(40 x 0.05 = 2) = 38.

@@ trader::the_trader_creates_money_and_removes_items
Setup: 1 in ashford with 1 iron_sword; sells it to ashford's trader.
Checks: offer 750 x 0.6 = 450 (no floor in ashford), fee 450 x 0.02 = 9; 1's
wallet 441 (new money); 1 holds nothing and there are no listings (the sword left
the world).

@@ trader::invalid_trader_sales_are_rejected_and_change_nothing
Setup with NPC rates wolfwood 0 (no trader) and ashford 0.02; tick 1:
  1 in millbrook, 3 pelts; 2 in wolfwood, 3 pelts; 3 in ashford, 3 iron_ore and
  3 healing_herb; 4 travelling millbrook -> ashford with 3 pelts.
Each must be rejected with this reason and leave the state identical:
  sell by unknown entity 9                      UnknownEntity
  4 sells (travelling, AtMarket)                NotIdle
  1 sells in ashford (is in millbrook)          WrongRegion
  1 sells in nowhere                            WrongRegion
  1 sells qty 0                                 ZeroQty
  1 sells 4 pelts (holds 3)                     NotEnoughItems
  1 sells iron_sword (holds none)               NotEnoughItems
  1 sells unobtainium                           NotEnoughItems
  2 sells in wolfwood: no trader, offer 0 < minimum 1                 BelowMinPrice
  3 sells healing_herb in ashford: 15 x 0.02 = 0.3 -> 0 < minimum 2   BelowMinPrice
Then 1 selling all 3 pelts in millbrook is accepted, and 3 selling 1 iron_ore in
ashford is accepted: 25 x 0.02 = 0.5 -> 1, but the floor 10 applies; fee
10 x 0.02 = 0.2 -> 0 -> minimum 1 (Trade unit 10, tax 1).

@@ trader::trader_ids_are_reserved
Checks: Spawn with id 2^63, 2^63 + 1 or u64::MAX -> ReservedEntity, state
unchanged. is_npc(2^63 - 1) is false (that id is in the enemy range), is_npc(2^63)
is true. A Deposit to trader id 2^63 -> UnknownEntity (traders are not entities
and can't act).

@@ spawn::regions_load_danger_spawn_lists_and_the_bestiary
Setup: sample_world() (Sim::new(7, sample setup)).
Checks:
  ashford   danger 4, spawns [bandit 3, wolf 1] (regions.txt order kept)
  millbrook danger 0, no spawns
  wolfwood  danger 2, spawns [wolf 5]
  bestiary: bandit level 3, drops bandit_loot; wolf level 1, drops wolf_loot.
  spawn_rules == defaults: alive_per_danger 1, chance_per_danger 0.05,
  level_bonus_per_danger 0.5, drop_rate_per_level 0.1.
  no enemies yet, next_enemy 0.

@@ spawn::spawns_follow_the_documented_draws_on_the_world_stream
For seeds 1..=20, 200 ticks each, compares the real world with a model written in
the test from the documented rules, hard-coded for the sample map and run on its
own Rng::for_stream(seed, WORLD):
  per tick, ashford then wolfwood (region id order; millbrook never spawns):
    skip if alive >= cap (ashford 4, wolfwood 2) - no draw;
    chance(0.2 ashford / 0.1 wolfwood) - if false, stop for this region;
    weighted([3 bandit, 1 wolf]) or weighted([5 wolf]);
    bonus = range_inclusive(0, 2 ashford / 1 wolfwood);
    level = base level (bandit 3, wolf 1) + bonus; drop rate = 1 + 0.1 x bonus;
    id = ENEMY_ID_BASE + running count.
  every 7th tick the oldest enemy is despawned (in both), so regions keep spawning.
After every tick, the list (id, region, kind, level, drop rate) must be identical.
More than 300 spawns must happen in total.

@@ spawn::only_the_world_stream_is_used
For seeds 1, 7, 99: 300 ticks of market_script (every action kind: trades,
trader sales, buybacks, travel, spawn, despawn...), plus despawning everything
each tick (so every region rolls every tick). Then the world's Streams must
equal a fresh Streams(seed) that holds only the WORLD stream (at its current
position): no other stream was created or drawn from. The WORLD stream's state
differs from a fresh one (it was used). More than 20 enemies spawned.

@@ spawn::caps_hold_every_tick_and_are_reached
For seeds 1..=10, 300 ticks without actions:
  every tick: ashford <= 4, wolfwood <= 2, millbrook 0 (danger 0).
  at the end: ashford exactly 4, wolfwood exactly 2.
  the events collected after every step are exactly one EnemySpawned per enemy,
  in id order, with the same tick, id, kind, region and level as the stored
  instance; to_game_event is None for all of them (no contracts kind).

@@ spawn::choice_chance_levels_and_drop_rates_follow_the_rules
40 seeds x 500 ticks on the real game, despawning everything every tick, so each
region rolls its chance every tick (20 000 rolls per region). Checks:
  ashford spawns on 18%..22% of ticks (rule: 4 x 5% = 20%);
  wolfwood spawns on 8%..12% of ticks (rule: 2 x 5% = 10%); millbrook never.
  ashford bandits are 72%..78% of ashford spawns (weights 3 : 1 = 75%).
  wolfwood spawns only wolves (each region only its own list).
  levels seen with their drop rates, exactly:
    ashford bandit: (3, 1.0) (4, 1.1) (5, 1.2)
    ashford wolf:   (1, 1.0) (2, 1.1) (3, 1.2)
    wolfwood wolf:  (1, 1.0) (2, 1.1)
  bonus uniform: each of 0, 1, 2 is 30.33%..36.33% of ashford spawns; each of
  0, 1 is 47%..53% of wolfwood spawns.
(Observed when written: ashford 20.1%, bandits 75.0%, ashford bonuses
32.1/34.6/33.3%, wolfwood 9.8%, wolfwood bonuses 51.7/48.3%.)

@@ spawn::despawn_removes_the_enemy_frees_room_and_spawns_come_after_actions
Rules: chance_per_danger 1 (a region below its cap spawns every tick).
  Tick 1: Despawn(enemy 0) is rejected (it doesn't exist yet), then the spawn step
  creates enemy 0 (ashford) and 1 (wolfwood): spawns come after actions.
  Ticks 2..5: ids 2 ashford, 3 wolfwood, 4 ashford, 5 ashford (spawned tick 4);
  then caps: ashford 4, wolfwood 2; next_enemy 6.
  Tick 6: Despawn(enemy 2) -> removed; ashford has room -> enemy 6 spawns in
  ashford in the same tick. The events step returns for tick 6, in order:
  EnemyDespawned{2, ashford}, EnemySpawned{6, ...}; all at tick 6.
  Despawn of enemy 2 again, of never-spawned enemy 99, of player 1 and of trader
  2^63 -> UnknownEnemy, state unchanged. Id 2 is not reused.

@@ spawn::custom_spawn_rules_change_caps_levels_and_drop_rates
  alive_per_danger 2, chance 1 (always), level bonus 0, drop 0.5 per level:
    tick t: ashford holds min(t, 8), wolfwood min(t, 4); all enemies at base
    level with drop rate exactly 1.
  level_bonus_per_danger 1, drop 0.5 per level, always (30 seeds x 50 ticks,
  despawning everything each tick): ashford bonuses seen are exactly 0..=4 and
  drop rate = 1 + 0.5 x bonus for every enemy.
  chance_per_danger 0: nothing spawns, and every one of 200 steps returns no events.

@@ spawn::spawn_rules_are_validated
Each is refused with SetupError::SpawnRuleOutOfRange { field }:
  alive_per_danger 101; chance_per_danger 1.0001 and -0.0001;
  level_bonus_per_danger 10.0001 and -0.0001; drop_rate_per_level 10.0001 and -0.0001.
The bounds (100, 1, 10, 10) are accepted: after 50 ticks ashford holds 50 enemies
(cap 400, always spawning) and every drop rate is <= 1001 (1 + 100 x 10).

@@ spawn::drop_table_scales_entry_weights_by_the_drop_rate
EnemyInstance::drop_table(base): entry weights x drop rate, rounded half away
from zero, at least 1, at most u32::MAX; nothing_weight, rolls, items, quantities
and id unchanged.
  wolf_loot (wolf_pelt 70, healing_herb 10; nothing 20; 1 roll):
    x1.0  -> identical table
    x1.2  -> 84, 12
    x1.15 -> 80.5 -> 81, 11.5 -> 12
  bandit_loot (iron_ingot 30, health_potion 15, iron_sword 5; nothing 50; 2 rolls):
    x1.1  -> 33, 16.5 -> 17, 5.5 -> 6
  a u32::MAX weight x2 stays u32::MAX.

@@ spawn::enemy_ids_are_reserved
  is_reserved / is_enemy: 2^62 - 1 neither; 2^62 both; 2^63 - 1 is an enemy id;
  2^63 is reserved but not an enemy id (trader range).
  Spawn with 2^62, 2^62 + 5 or 2^63 - 1 -> ReservedEntity, state unchanged;
  Spawn with 2^62 - 1 -> accepted.

@@ spawn::spawned_enemies_are_part_of_the_checksum_and_snapshot
Two copies of Sim::new(7, sample setup), 100 ticks: always equal. On every tick with a spawn
(at least 4): the checksum changed and a snapshot restores an identical state.
The enemies (tick, kind, level) after 100 ticks differ between seeds 1 and 2.

@@ reference::matches_naive_simulator_on_random_scripts
Compares WorldState with a separate naive simulator (written in the test file:
per-entity countdown, list scans, i128 money, its own spawn step on its own copy
of the WORLD stream) on the travel-only script for seeds 1..=40, 200 ticks each,
with enemies spawning. After every tick it compares: each entity's region,
destination, wallet and items; every listing; next_listing; every treasury; the
full event history (moves, trades, spawns, despawns), where the real side's
history is built by reading what step returns each tick (and each tick's events
must all carry that tick and equal events()); every enemy (id, kind, region,
level, drop rate, spawn tick); next_enemy. Each seed must produce at least one move.

@@ reference::matches_naive_simulator_on_random_market_scripts
The same comparison on market_script (every action kind including Despawn,
BuyFromTrader and BuyBack; many invalid on purpose), seeds 1..=40, 300 ticks,
default rules. The naive simulator computes fees (0 at rate 0, else max(1,
(total x raw + 5000) / 10000)), the minimum price (one unit must leave 1 cent),
NPC offers with floors and the cap at the stock price, the stock (prices.txt
materials and consumables at base_cents), buybacks (a flat list, expiring when
tick >= sale tick + window) and spawns with plain integer arithmetic,
independently of the real code. After every tick it also compares every open
buyback (id, player, region, item, qty, unit, sale tick) and next_buyback.
Also checks from_data_with(default) == Sim::new for every seed.
Must see more than 100 auction trades, 20 sales to traders, 100 sales from
trader stock, 5 buybacks, 20 fees above 1 cent, 10 fee-free trades, 20 moves,
200 spawns and 50 despawns in total. (With a 1440-tick window nothing expires
in 300 ticks.)

@@ reference::matches_naive_simulator_with_custom_rules
The same comparison with non-default rules:
  market: access InRegion, NPC rate 0.5 default, wolfwood 0.7, buyback window
          12 ticks (so buybacks expire during the run);
  spawn:  alive_per_danger 2, chance_per_danger 0.15, level_bonus_per_danger 1.25,
          drop_rate_per_level 0.25.
Same minimum activity as above, plus more than 20 expired buybacks.
(Measured when written: 10 buybacks and 122 expired.)

@@ replay::replay_records_and_verifies_through_text
Records the travel script (seed 20261206, 300 ticks, enemies spawning) as a
replay, writes it as text, parses it back (equal to the original) and re-runs it:
every tick's checksum matches and the final state is the same.

@@ replay::market_replay_records_and_verifies_through_text
The same with market_script. A game run of the same script that reads the events
after every tick (run_logged) ends in exactly the recorded state, and its events
contain at least one Trade. The replay text contains
Buy, List, Cancel, SellToTrader, Deposit and Grant lines; text round trip is
exact and verification reproduces the final state.

@@ replay::tampered_replay_reports_the_tick
Adds a Spawn of entity 99 to tick 150 of a recorded replay: verification reports
divergence at exactly tick 150.

@@ replay::seed_is_part_of_state
Sim::new(1) and Sim::new(2) have different checksums.

@@ replay::snapshot_round_trips_mid_journey
After 50 ticks of the travel script, a snapshot restores to an identical state.

@@ replay::snapshot_round_trips_with_open_listings
Runs market_script (300 ticks); at every tick with open listings, a fee in some
treasury and an entity with both money and items, a snapshot restores to an
identical state. More than 50 such ticks must occur.

@@ replay::golden_checksums
Pinned values (same on every run and machine):
  travel script final checksum   998fc85a6e8a767b
  market script final checksum   6c510e1ac50af31a
  WorldState schema hash         e0fa7c729e0809c4 (the schema text is printed on failure)
Any change to the state layout or to simulation results changes these; they
were re-pinned when markets, enemy spawning, per-tick events and trader
selling (stock, buybacks) were added.

@@ replay::event_log_is_a_valid_contract_file
For the travel script and the market script, with the events collected after
every tick (run_logged, whose final state must equal replay::record's): every
event except EnemySpawned /
EnemyDespawned converts to a contract event record, and exactly those two kinds
don't (no contracts kind yet). The converted records are written as events.txt
with the contracts writer and parsed back with the contracts parser against the
sample data (moves over real links; trades with known region and item, seller !=
buyer, tax <= total). The parsed log equals the written one.

@@ events::events_hold_only_the_current_tick_and_step_returns_them
40 seeds x 300 ticks of market_script on the real game. After every step:
  the slice step returned == events() == tick_events;
  every event carries the current tick (nothing from an earlier tick survives);
  within the tick the order is arrivals (Moved), then action events (Trade,
  EnemyDespawned), then spawns (EnemySpawned).
More than 1500 events and more than 50 ticks mixing phases must occur.

@@ events::reading_events_changes_neither_the_checksum_nor_the_replay
Records a replay of market_script (seed 20261206, 300 ticks). Then plays the same
script as a live game that reads the events after every tick (step's return
value, events() twice, a copy): the checksum is the same before and after
reading, equals the replay's checksum for that tick at every tick, the final
state equals the recorded one, and replay::verify passes.

@@ events::the_checksum_still_covers_the_current_tick_events
Adding one fake event to tick_events changes the checksum, so replays (which
compare checksums every tick) still check every event. On every tick with
events in 300 ticks of market_script, a snapshot restores the same events and
an identical state.

@@ events::events_from_apply_join_the_current_tick_and_are_cleared_by_the_next_step
world() (no spawning), tick 1: spawn 1 and 2 in millbrook, 2 pelts, 10.00 -> no
events. apply() List and Buy outside step: events() is one Trade at tick 1.
The next step returns no events, events() is empty and the tick is 2.

@@ events::state_size_does_not_grow_with_the_number_of_ticks
Seeds 1..=3, 5000 ticks of the travel script on the real game: no tick holds
more than 8 events (6 arrivals + 2 spawns); the largest encoded state in ticks
4501..=5000 is at most 128 bytes bigger than in ticks 501..=1000; more than
1500 events happened (which the old design would all have kept).
(Measured when written: state about 1.5 KB throughout; the game's events add
up to about 82 KB, which used to stay in the state.)

@@ replay_setup::the_sample_setup_is_what_the_sample_constructors_build
For seeds 0, 1, 7 and 20261206: Sim::new(seed, &WorldSetup::sample()),
WorldSetup::sample().build(seed) and WorldState::from_data(seed, sample data)
are identical.

@@ replay_setup::a_custom_setup_records_and_verifies_through_text
Custom setup: sample data with millbrook tax 0.1 and ashford danger 6; rules
InRegion, NPC rate 0.55 (wolfwood 0.7), buyback window 100, alive_per_danger 2.
Checks:
  Sim::new(seed, custom) == custom.build(seed), and it really uses the setup:
  market access InRegion, alive_per_danger 2, millbrook tax 0.1;
  core replay::record of 200 ticks of market_script stores the setup parts
  [data = data_hash(custom data), rules = rules_hash(custom rules)];
  the text starts "replay 4" and line 4 is "setup data=<hex> rules=<hex>";
  text -> parse -> equal replay -> identical text;
  core replay::verify with the same setup returns the recorded final state;
  that state differs from the sample setup's (the setup really matters).

@@ replay_setup::a_different_data_set_is_refused_before_running
Replay recorded with the custom setup (travel script, 200 ticks). core verify
refuses each with SetupMismatch naming exactly the `data` part, with both
fingerprints (recorded, given):
  wolfwood tax changed to 0.01;
  a recipe's ticks + 1 (the world doesn't read recipes: still another data set);
  the sample data with the same rules;
  data the world can't even run (wolfwood danger 11): refused with
  SetupMismatch, not a panic or SetupError (nothing is built before the check).
The sample setup (other data and other rules) names both parts, data first; the
message starts "the setup differs from the replay's: data (replay " and
continues "), rules (replay ".
Accepted: the same data with an extra comment line (same fingerprints).

@@ replay_setup::different_rules_are_refused_before_running
Replay recorded with the custom setup. Changing any single rule field changes
rules_hash and core verify refuses it with SetupMismatch naming exactly the
`rules` part: access, npc_buy_rate, npc_buy_rates, buyback_ticks,
alive_per_danger, chance_per_danger, level_bonus_per_danger,
drop_rate_per_level. The default rules with the custom data are refused the same way.

@@ replay_setup::tampering_is_still_reported_at_the_right_tick
Custom setup, market_script, 200 ticks, core verify with the right setup:
  an extra Spawn added to tick 100   -> Divergence { tick: 100 }
  start checksum replaced            -> Divergence { tick: 0 }
  schema hash flipped                -> SchemaMismatch

@@ replay_setup::old_replay_files_are_refused_with_a_clear_error
A recorded replay rewritten as "replay 2" (no setup line) is refused at line 1
with exactly: "`replay 2` files do not record the setup they were made with, so
they can't be verified; record the game again (current format: `replay 4`)".
Rewritten as "replay 3" (one unnamed fingerprint "setup 0123456789abcdef"): line
1, exactly "`replay 3` files record the setup as one unnamed fingerprint, which
can't say what differs; record the game again (current format: `replay 4`)".

@@ replay_setup::sim_new_panics_on_an_invalid_setup_and_build_says_why
Sample setup with wolfwood danger 11: build() returns
InvalidData("region `wolfwood`: danger 11 is above 10"); Sim::new panics with a
message starting "invalid world setup: InvalidData".

@@ replay_setup::rules_have_a_canonical_one_line_text
The default rules' text is exactly
  {market={access=AtMarket npc_buy_rate=0.6 npc_buy_rates={} buyback_ticks=1440}
  spawn={alive_per_danger=1 chance_per_danger=0.05 level_bonus_per_danger=0.5
  drop_rate_per_level=0.1}}
(one line), and parses back to the defaults; the custom rules round-trip and
contain npc_buy_rates={wolfwood=0.7}.

@@ replay_setup::fingerprints_are_stable_and_ignore_comments_and_formatting
Pinned: data_hash(sample data) = 08d3147989ae01d3 and
rules_hash(default rules) = 35bce2a97397739b (they change whenever a record in
data/sample, or a default rule or the rules' layout, changes).
  writing the files with to_texts and loading them back: same data hash;
  removing comments: same data hash;
  changing a character (carry_g + 1) or a drop table (nothing_weight + 1)
  changes the data hash;
  setup_parts(sample) is exactly [("data", data hash), ("rules", rules hash)];
  other rules change only the rules part, other data only the data part;
  WorldState's Sim::setup_parts is sim::setup_parts.

@@ replay_setup::from_data_with_refuses_data_the_world_cannot_run
The sample data passes validate_data. Each change is refused by from_data_with
with InvalidData and exactly this message:
  ashford link 0 to "nowhere"   -> region `ashford`: link to unknown region `nowhere`
  ashford link 0 travel 0       -> region `ashford`: link to `millbrook` has travel_ticks 0
  millbrook tax 1.0001          -> region `millbrook`: tax_rate 1.0001 is outside 0..=1
  millbrook tax -0.0001         -> region `millbrook`: tax_rate -0.0001 is outside 0..=1
  wolfwood danger 11            -> region `wolfwood`: danger 11 is above 10
  wolfwood spawn enemy "dragon" -> region `wolfwood`: spawn of unknown enemy `dragon`
  ashford spawn 1 weight 0      -> region `ashford`: spawn `wolf` has weight 0
  millbrook wolf_pelt floor 80  -> prices `millbrook`: `wolf_pelt` floor_cents 80 is above base_cents 70
                                   (the trader's offer is capped at its price 70,
                                   so it would buy below the floor)
Data is checked before rules (danger 11 with invalid rules -> InvalidData).
The edges are accepted: danger 10, tax rate 1.

@@ core::determinism::replay_records_verifies_and_round_trips_as_text
ToySim (setup = START, 1000.00 per account), 500 ticks of random inputs:
record gives one tick record per tick whose last checksum is the final state's;
text -> parse -> equal replay -> byte-identical text; verify with START returns
the final state. Setup parts [data=0123456789abcdef, rules_v2=fedcba9876543210]
write "setup data=0123456789abcdef rules_v2=fedcba9876543210" and parse back
equal (in order); no parts at all write a bare "setup" line and parse back equal.

@@ core::determinism::replay_detects_divergence_at_the_exact_tick
100 ticks recorded with START. For ticks 1, 37 and 100: an extra action, or a
flipped checksum bit, is reported as Divergence at exactly that tick. A changed
seed -> Divergence { tick: 0 }; a flipped schema bit -> SchemaMismatch; a
flipped bit in the `start` setup part -> SetupMismatch { parts: [start:
recorded = hash ^ 1, given = start_hash(START)] }, before running.

@@ core::determinism::replay_records_its_setup_and_refuses_another
50 ticks recorded with START: the setup parts are exactly [start =
start_hash(START)] (FNV-1a of the balance's canonical bytes). Verifying with
another setup (0.01 per account) -> SetupMismatch { parts: [start: recorded
START's hash, given the other's] }, displayed as "the setup differs from the
replay's: start (replay <hex>, given <hex>)". Recorded with that setup: its part
is stored, its start checksum differs (the setup changes the initial state), it
verifies with that setup and is refused with START. The START replay still
verifies with START.

@@ core::determinism::replay_actions_are_readable_text
A 3-tick replay's text is exactly: "replay 4", "seed <SEED>", "schema <golden>",
"setup start=<start_hash(START)>", "start <checksum>", then the tick lines with
their actions indented by two spaces; it parses back equal.

@@ core::determinism::replay_text_errors_carry_line_numbers
The 3-tick replay text has 11 lines. Each edit is rejected at this line:
  1 "replay 2" -> "`replay 2` files do not record the setup they were made with"
  1 "replay 3" -> "`replay 3` files record the setup as one unnamed fingerprint"
  1 "replay 1" -> "unsupported replay version `1` (expected `replay 4`)"
  2 "seed 01" -> bad seed; 3 "schema XYZ" -> schema
  4 "setup XYZ" -> "setup part `XYZ` is not `name=hash`"
  4 "setup start=XYZ" -> "setup part `start`: hash must be 16 lowercase hex digits"
  4 "setup Start=..." -> "bad setup part name `Start`"
  4 "setup a=... a=..." -> "setup part `a` appears twice"
  4 "setup " (trailing space) -> "setup part `` is not `name=hash`"
  4 "setupx" and "start 0" -> expected `setup ...`
  5 "begin 0" -> expected `start`; 6..8 tick and action errors (numbering,
  action before the first tick, bad checksum, action on a tick line, column
  numbers of action text errors); 11 an unindented action -> expected `tick 4`.
A text without the final newline is refused.

@@ trader::traders_stock_the_basic_materials_and_potions_of_their_price_list
Stock = the region's prices.txt items of kind material or consumable, at base_cents:
  ashford   health_potion 150, iron_ingot 85, iron_ore 20
  millbrook health_potion 120, iron_ingot 100, wolf_pelt 70
  wolfwood  nothing (no prices.txt record)
millbrook's iron_sword (weapon) and leather_armor (armor) are on its price list
but not sold (npc_price -> none). npc_price(millbrook, health_potion) = 120;
unknown region -> none.

@@ trader::buying_from_a_trader_pays_its_price_and_the_trader_pays_the_fee
1 in millbrook and 2 in ashford, 10.00 each; tick 2: 1 buys 2 health_potion,
2 buys 3 iron_ore.
  millbrook: 2 x 120 = 240 -> 1 has 760 and 2 potions; the trader pays the fee
  240 x 0.05 = 12 to the treasury (millbrook treasury 12).
  ashford: 3 x 20 = 60 -> 2 has 940 and 3 ore; fee 60 x 0.02 = 1.2 -> 1.
  Events: Trade{millbrook, seller trader 2^63 + 1, buyer 1, health_potion, qty 2,
  unit 120, tax 12}, then Trade{seller trader 2^63, unit 20, tax 1}.

@@ trader::invalid_purchases_from_traders_are_rejected_and_change_nothing
1 in millbrook with 2.40; 2 in wolfwood with 10.00; 4 travelling millbrook ->
ashford with 10.00. Each must be rejected with this reason and leave the state identical:
  BuyFromTrader by unknown entity 9               UnknownEntity
  4 (travelling, AtMarket)                        NotIdle
  1 in ashford (is in millbrook)                  WrongRegion
  qty 0                                           ZeroQty
  iron_sword (weapon, not stocked)                NotForSale
  healing_herb (not on millbrook's price list)    NotForSale
  unobtainium (not an item)                       NotForSale
  2 in wolfwood (stocks nothing)                  NotForSale
  3 potions = 360 with 240                        InsufficientFunds
  u32::MAX potions (total overflows)              InsufficientFunds
Then 2 potions = exactly 240 is accepted (wallet 0). With u32::MAX potions held,
buying 1 more -> Overflow, state unchanged.

@@ trader::traders_never_resell_what_they_bought
1 sells an iron_sword to millbrook's trader. Player 2 can't buy it: iron_sword
is not for sale (NotForSale, npc_price none), and buying back 1's sale ->
NotSeller. What a trader buys never becomes stock.

@@ trader::the_seller_can_buy_back_at_the_price_the_trader_paid
1 in millbrook with 3 pelts and 1.00. Tick 2: sells 3 to the trader at 40
(max(36, floor 40)): 120 - fee 6 = 114 -> wallet 214.
  buybacks == {1: player 1, millbrook, wolf_pelt, qty 3, unit 40, expires
  2 + 1440 = 1442}; buybacks_of(1) yields it, buybacks_of(2) nothing;
  next_buyback 2.
Tick 3: buys back 2 at 40 each, no fee: pays 80 -> 134, holds 2; the treasury
stays 6 (only the sale's fee); 1 left; event Trade{millbrook, seller trader,
buyer 1, wolf_pelt, qty 2, unit 40, tax 0}.
Tick 4: buys back the last one -> the buyback is removed; buying back again ->
UnknownBuyback. End: wallet 94 = 100 - 6 (the round trip cost exactly the fee),
3 pelts held, treasury 6.

@@ trader::buybacks_expire_after_the_window
Rules buyback_ticks 10. 1 sells 5 pelts at tick 2: expires 12 (window: ticks
2..=11). At tick 11 (the last tick inside) buying back 1 works. A copy whose
clock was set to 12 without stepping refuses with UnknownBuyback (the action
checks the window itself). At tick 12 the buyback is removed at the start of the
tick, so the buy back in that tick is refused: still 1 pelt held, no buybacks.
With buyback_ticks 0: selling creates no buyback (next_buyback stays 1).

@@ trader::invalid_buybacks_are_rejected_and_change_nothing
Tick 1: 1 sells 3 pelts (buyback 1, gets 114), 2 sells 1 pelt (buyback 2, gets 38).
Each must be rejected with this reason and leave the state identical:
  BuyBack by unknown entity 9         UnknownEntity
  buyback 99                          UnknownBuyback
  1 buys back 2's sale                NotSeller
  2 buys back 1's sale                NotSeller
  qty 0                               ZeroQty
  4 units of 1's 3                    ExceedsListed
  2 buys back 1 for 40 with 38        InsufficientFunds
Then 1 leaves for wolfwood: while travelling -> NotIdle; in wolfwood ->
WrongRegion (must be at that trader). Back in millbrook with u32::MAX pelts ->
Overflow. All leave the state unchanged.

@@ trader::traders_never_pay_more_than_they_charge
Rules: NPC rate 1.0, no buybacks. ashford's offer for iron_ingot is
min(90 x 1.0, ashford's price 85) = 85, not 90; millbrook's is 90 (it sells
ingots at 100); iron_sword is not stocked, so no cap: 750.
1 in ashford with 10.00 buys an ingot from the trader and sells it back, 5
times: each loop pays 85 and gets 85 - fee(1.7 -> 2) = 83, so the wallet ends at
1000 - 5 x 2 = 990. Without the cap each loop would gain 90 - 2 - 85 = 3.

@@ core::determinism::setup_parts_are_compared_by_name
Parts are compared by name, not position:
  a replay with an extra part "older"=7 before "start" -> SetupMismatch naming
  only older (recorded Some(7), given None); start matches and is not reported;
  a replay with no parts -> SetupMismatch naming start (recorded None, given
  Some(hash)), displayed as "start (replay none, given <hex>)";
  the untouched replay still verifies.

@@ trader::the_trader_never_buys_below_the_floor_at_any_rate
For every NPC rate from 0.0001 to 1 in steps of 0.0097, plus 0.0001 and 1 (105
rates): every region's prices.txt entry (8 per rate, more than 800 checks) has
npc_offer >= its floor_cents. And a real sale at rate 0.1: a wolf_pelt in
millbrook (60 x 0.1 = 6, floor 40) trades at unit price 40.

@@ travel::sample_map_is_loaded_two_way
3 regions; ashford <-> millbrook 6 ticks both ways; millbrook -> wolfwood 3;
no link from ashford to itself.

@@ travel::travel_arrives_after_exactly_travel_ticks
world() (no spawning). Tick 1: 1 spawns in millbrook and leaves for wolfwood
(3 ticks): journey {to wolfwood, arrive_tick 4}. Ticks 2 and 3: still in
millbrook, no events. Tick 4: in wolfwood, no journey, one
Moved{1, millbrook -> wolfwood} at tick 4.

@@ travel::arrival_then_leave_in_same_tick
1 arrives in wolfwood at tick 4 and, in the same tick, leaves for ashford
(4 ticks): journey {to ashford, arrive_tick 8}.

@@ travel::invalid_actions_are_rejected_and_change_nothing
With 1 in millbrook, each is rejected and changes nothing:
  Spawn 1 again -> EntityExists; Spawn 2 in nowhere -> UnknownRegion;
  Travel 9 -> UnknownEntity; Travel 1 to millbrook -> NotLinked;
  Travel 1 to nowhere -> NotLinked.
Then 1 leaves for ashford; a second Travel -> NotIdle, state unchanged.

@@ travel::ignored_actions_do_not_affect_the_checksum
a: [Spawn 1 ashford, Travel 1 wolfwood]; b: the same plus invalid spawns and
travels before and after. Both states have the same checksum.

@@ travel::simultaneous_arrivals_are_logged_in_entity_order
5 (ashford -> millbrook) and 2 (millbrook -> ashford) both arrive at tick 7;
the Moved events are in entity order: 2, then 5.
@@END
__END_OF_DESCRIPTIONS__
