#!/usr/bin/env bash
# Planted-bug check: every patch in tools/mutants/ breaks the code on purpose.
# Each one must make the tests fail ("caught"). A mutant that passes ("MISSED")
# means the tests have a hole. Exit code 0 only if every mutant is caught.
#
# Mutant files are named <crate>-NN-<what>.patch; <crate> picks the test target
# (core -> game-core, contracts -> game-contracts). Each mutant runs only that
# crate's integration suite (`tests/suite`, one binary), which is what keeps a
# mutant to a few seconds; doctests and other targets run in `cargo test`.
#
# Usage: bash tools/mutants.sh [filter...]   (a mutant runs if its name contains
#        any filter; no filter = all)
set -u
cd "$(dirname "$0")/.."

if ! git diff --quiet -- crates; then
  echo "refusing to run: uncommitted changes under crates/ (mutants are applied in place)"
  exit 2
fi

current=""
revert() { if [ -n "$current" ]; then git apply -R "$current"; current=""; fi; }
trap 'revert; exit 130' INT TERM

selected() {
  [ $# -le 1 ] && return 0
  local name=$1; shift
  for f in "$@"; do case "$name" in *"$f"*) return 0;; esac; done
  return 1
}

# Baseline must pass, or every mutant would look "caught".
echo "baseline: cargo test --test suite -p game-core -p game-contracts"
if ! cargo test -q --test suite -p game-core -p game-contracts >/dev/null 2>&1; then
  echo "baseline tests fail; fix them first"; exit 2
fi

start=$SECONDS
total=0; caught=0; missed=()
for patch in tools/mutants/*.patch; do
  name=$(basename "$patch" .patch)
  selected "$name" "$@" || continue
  crate="game-${name%%-*}"
  if ! git apply --check "$patch" 2>/dev/null; then
    echo "STALE   $name (patch no longer applies; regenerate it)"; missed+=("$name(stale)"); total=$((total+1)); continue
  fi
  t0=$SECONDS
  git apply "$patch"; current="$patch"
  if cargo test -q -p "$crate" --test suite >/dev/null 2>&1; then
    echo "MISSED  $name"; missed+=("$name")
  else
    echo "caught  $name ($((SECONDS-t0))s)"; caught=$((caught+1))
  fi
  revert
  total=$((total+1))
done

echo "mutants caught: $caught/$total in $((SECONDS-start))s"
if [ ${#missed[@]} -gt 0 ]; then echo "missed: ${missed[*]}"; exit 1; fi
