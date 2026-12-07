#!/usr/bin/env bash
# Stress tests for the world (crates/world/tests/stress), hard-capped at
# 10 minutes for everything: the release build and all the tests.
#
# Each test also has its own time budget and stops early when it runs out, so
# the cap is normally not reached; if it is, the run is killed and reported as
# TIMEOUT. A failing test is a finding (see docs/stress-report.md): findings
# are documented, not fixed.
#
# Prints the complete output, then a summary: each test's result, the FINDING
# lines (what broke, how to reproduce) and the METRIC lines (speeds, sizes).
# Everything is also written to target/world-stress.log.
#
# Usage: crates/world/stress.sh [cap_seconds]   (default 600)
set -u
WORLD="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$WORLD/../.." && pwd)"
CAP="${1:-600}"
LOG="$ROOT/target/world-stress.log"
# shellcheck source=env.sh
. "$WORLD/env.sh" || { echo "toolchain not available (see $WORLD/env.sh)"; exit 2; }
cd "$ROOT" || exit 2
mkdir -p "$ROOT/target"

start=$SECONDS
echo "stress run: hard cap ${CAP}s (build + tests), release mode, one test at a time"
timeout --kill-after=5 "$CAP" \
  cargo test --release -p game-world --test stress -- --ignored --nocapture --test-threads=1 >"$LOG" 2>&1
rc=$?
elapsed=$((SECONDS - start))
cat "$LOG"

echo
echo "================================================================================"
echo "STRESS SUMMARY (${elapsed}s of ${CAP}s)"
echo "================================================================================"
if [ $rc -eq 124 ] || [ $rc -eq 137 ]; then
  echo "TIMEOUT: the run hit the ${CAP}s cap and was killed; tests not listed below did not finish."
fi
grep -E '^test result:' "$LOG" | sed 's/^/  /'
echo "  tests that failed:"
# cargo's own list, after the last "failures:" line; with --nocapture a test's
# output shares lines with "test name ...", so the list is the reliable source.
awk '/^failures:$/ { list = ""; on = 1; next } on && /^    / { list = list "    " $1 "\n"; next } on && !/^    / { on = 0 } END { printf "%s", list }' "$LOG"
grep -qE '^failures:$' "$LOG" || echo "    none"
echo
echo "Findings:"
grep -oE 'FINDING .*' "$LOG" | sed 's/^/  /'
grep -qE 'FINDING ' "$LOG" || echo "  none"
echo
echo "Notes:"
grep -oE 'NOTE .*' "$LOG" | sed 's/^/  /'
grep -qE 'NOTE ' "$LOG" || echo "  none"
echo
echo "Metrics:"
grep -oE 'METRIC .*' "$LOG" | sed 's/^METRIC /  /'
echo
echo "log: $LOG"
{
  echo
  echo "STRESS SUMMARY (${elapsed}s of ${CAP}s), exit code $rc"
} >>"$LOG"
exit $rc
