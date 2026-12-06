#!/usr/bin/env bash
# Create one git worktree per front, next to this repository:
#   ../game-world   on branch front/world
#   ../game-combat  on branch front/combat   ... and so on.
# Branches that don't exist yet are created from main. Existing worktrees are left alone.
#
# Usage: bash tools/worktrees.sh [front...]   (default: all five)
set -eu
cd "$(dirname "$0")/.."

fronts=${*:-"world combat items content client"}
for f in $fronts; do
  dir="../game-$f"
  branch="front/$f"
  if [ -e "$dir" ]; then echo "exists  $dir"; continue; fi
  if git show-ref --verify --quiet "refs/heads/$branch"; then
    git worktree add "$dir" "$branch"
  else
    git worktree add -b "$branch" "$dir" main
  fi
  echo "created $dir on $branch"
done
git worktree list
