#!/usr/bin/env bash
# Commit rules (CLAUDE.md section 6, "One project, separate crates").
#
# Checks every commit in <base>..<head> (default: @{upstream}..HEAD, the
# commits not yet pushed; main..HEAD on a branch without an upstream):
#   - A commit touches at most one front crate (crates/world, combat, items,
#     content, client).
#   - A contract commit touches only `crates/contracts/`, `docs/contracts.md`
#     and `data/`, and changes the `CONTRACTS_VERSION` line in
#     `crates/contracts/src/lib.rs`. Any commit that touches contract paths
#     must be a contract commit, so contract changes never ride along with code.
# And, at <head>: no front crate depends on another front crate, except that
# game-client (where the game is played) may depend on every other front.
#
# Usage: bash tools/check-commits.sh [base] [head]
# Exit code 0 if everything passes.
set -u
cd "$(dirname "$0")/.."

FRONTS="world combat items content client"

head=${2:-HEAD}
if [ $# -ge 1 ]; then
  base=$1
elif base=$(git rev-parse --abbrev-ref --symbolic-full-name '@{upstream}' 2>/dev/null); then
  :
else
  base=main
fi

is_contract_path() {
  case "$1" in crates/contracts/*|docs/contracts.md|data/*) return 0;; *) return 1;; esac
}

bad=0; n=0
for c in $(git rev-list --reverse "$base..$head"); do
  n=$((n+1))
  subject=$(git log -1 --format=%s "$c")
  files=$(git diff-tree --no-commit-id --name-only -r --root "$c")
  contract=0; other=0; touched=""
  for f in $files; do
    if is_contract_path "$f"; then contract=1; else other=1; fi
    for fr in $FRONTS; do
      case "$f" in "crates/$fr/"*) case " $touched " in *" $fr "*) ;; *) touched="$touched $fr";; esac;; esac
    done
  done
  problems=""
  if [ $contract = 1 ]; then
    [ $other = 1 ] && problems="$problems; mixes contract files with other files"
    if ! git diff "$c^" "$c" -- crates/contracts/src/lib.rs 2>/dev/null | grep -q '^+pub const CONTRACTS_VERSION'; then
      problems="$problems; touches contracts but does not bump CONTRACTS_VERSION"
    fi
  fi
  if [ "$(echo $touched | wc -w)" -gt 1 ]; then
    problems="$problems; touches more than one front crate:$touched"
  fi
  if [ -n "$problems" ]; then
    echo "FAIL ${c:0:9} $subject${problems}"; bad=$((bad+1))
  else
    echo "ok   ${c:0:9} $subject"
  fi
done
echo "commits checked: $n ($base..$head), failing: $bad"

# Crate boundaries at <head>: a front's manifest names no other front
# (client excepted, above).
edges=0
for fr in $FRONTS; do
  [ "$fr" = client ] && continue   # the client wires the fronts together
  manifest=$(git show "$head:crates/$fr/Cargo.toml" 2>/dev/null) || continue
  for other in $FRONTS; do
    [ "$other" = "$fr" ] && continue
    if printf '%s\n' "$manifest" | grep -Eq "^[[:space:]]*game-$other[[:space:]]*[.=]"; then
      echo "FAIL crate boundary: game-$fr depends on game-$other"; edges=$((edges+1))
    fi
  done
done
echo "front-to-front dependencies: $edges"
[ $bad = 0 ] && [ $edges = 0 ]
