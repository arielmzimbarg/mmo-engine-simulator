#!/usr/bin/env bash
# Scope check for parallel work (CLAUDE.md "Parallel work").
#
# Checks every commit in <base>..<head> (default: main..HEAD):
#   - On a front branch `front/<name>`, a commit touches only `crates/<name>/`,
#     or it is a contract commit.
#   - A contract commit touches only `crates/contracts/`, `docs/contracts.md`
#     and `data/`, and changes the `CONTRACTS_VERSION` line in
#     `crates/contracts/src/lib.rs`.
#   - Any commit that touches contract paths must be a contract commit (on any
#     branch, main included), so contract changes never ride along with code.
#
# Usage: bash tools/check-commits.sh [base] [head]
# Exit code 0 if every commit passes.
set -u
cd "$(dirname "$0")/.."

base=${1:-main}
head=${2:-HEAD}
branch=$(git rev-parse --abbrev-ref "$head" 2>/dev/null || echo "")
[ "$head" = "HEAD" ] || branch=$head
front=""
case "$branch" in front/*) front=${branch#front/};; esac

is_contract_path() {
  case "$1" in crates/contracts/*|docs/contracts.md|data/*) return 0;; *) return 1;; esac
}

bad=0; n=0
for c in $(git rev-list --reverse "$base..$head"); do
  n=$((n+1))
  subject=$(git log -1 --format=%s "$c")
  files=$(git diff-tree --no-commit-id --name-only -r --root "$c")
  contract=0; other=0; outside=""
  for f in $files; do
    if is_contract_path "$f"; then contract=1; else other=1; fi
    if [ -n "$front" ] && ! is_contract_path "$f"; then
      case "$f" in "crates/$front/"*) ;; *) outside="$outside $f";; esac
    fi
  done
  problems=""
  if [ $contract = 1 ]; then
    [ $other = 1 ] && problems="$problems; mixes contract files with other files"
    if ! git diff "$c^" "$c" -- crates/contracts/src/lib.rs 2>/dev/null | grep -q '^+pub const CONTRACTS_VERSION'; then
      problems="$problems; touches contracts but does not bump CONTRACTS_VERSION"
    fi
  elif [ -n "$outside" ]; then
    problems="$problems; front '$front' edits outside crates/$front/:$outside"
  fi
  if [ -n "$problems" ]; then
    echo "FAIL ${c:0:9} $subject${problems}"; bad=$((bad+1))
  else
    echo "ok   ${c:0:9} $subject"
  fi
done
echo "commits checked: $n, failing: $bad"
[ $bad = 0 ]
