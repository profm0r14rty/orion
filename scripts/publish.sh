#!/bin/bash
# Publish the current branch and keep the README commit graph in sync with the
# public history.
#
#   scripts/publish.sh            run every step
#   scripts/publish.sh --dry-run  print every step without running it
#
# The five steps are:
#   1. cargo fmt --check, clippy with warnings denied, and the test suite
#   2. push the local commits
#   3. refresh the commit graph; exit 10 means new artifacts were staged, so
#      commit them as 'docs: refresh commit graph' and push
#   4. check the committed card against the public history
#   5. compare the card's commit count with origin/main
#
# It never force-pushes, never rewrites history, and appends a full log to
# target/publish.log. When a post-commit autopublish hook is installed, the
# guard below stops the refresh commit from starting another publish.
set -euo pipefail

usage() {
  sed -n '2,15p' "$0" | sed 's/^# \{0,1\}//'
}

if [ "$#" -gt 1 ]; then
  usage >&2
  exit 2
fi

dry_run=0
case "${1:-}" in
  "")
    ;;
  --dry-run)
    dry_run=1
    ;;
  --help | -h)
    usage
    exit 0
    ;;
  *)
    echo "error: unknown argument: $1" >&2
    echo "usage: $0 [--dry-run]" >&2
    exit 2
    ;;
esac

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
if [ "$dry_run" -eq 1 ]; then
  # A preview must not read or write git state, so derive the root from the
  # script location instead of asking git.
  repo_root=$(CDPATH= cd -- "$script_dir/.." && pwd)
else
  repo_root=$(git -C "$script_dir" rev-parse --show-toplevel)
fi
cd "$repo_root"

mkdir -p target
log_file="$repo_root/target/publish.log"
exec > >(tee -a "$log_file") 2>&1

export ORION_AUTOPUBLISH_RUNNING="$repo_root"

mode_label=""
if [ "$dry_run" -eq 1 ]; then
  mode_label=" (dry run)"
fi
printf '\n== %s publish%s ==\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$mode_label"

step() {
  printf '\n[%s]\n' "$*"
}

print_command() {
  printf '+'
  printf ' %q' "$@"
  printf '\n'
}

run() {
  print_command "$@"
  if [ "$dry_run" -eq 1 ]; then
    return 0
  fi
  "$@"
}

graph_paths=(
  docs/media/commit-graph.json
  docs/media/commit-graph.svg
  docs/media/commit-graph-narrow.svg
  docs/media/commit-graph-compact.svg
  docs/media/commit-graph-compact-narrow.svg
  README.md
)

step "1/5 Preflight checks"
run cargo fmt --all --check
run cargo clippy --workspace --all-targets -- -D warnings
run cargo nextest run --workspace

step "2/5 Push local commits"
run git push

step "3/5 Refresh the README commit graph"
if [ "$dry_run" -eq 1 ]; then
  print_command scripts/refresh-commit-graph.sh
  printf '  if it exits 10:\n'
  printf '    '
  print_command git commit -m 'docs: refresh commit graph' -- "${graph_paths[@]}"
  printf '    '
  print_command git push
else
  print_command scripts/refresh-commit-graph.sh
  set +e
  scripts/refresh-commit-graph.sh
  refresh_status=$?
  set -e
  case "$refresh_status" in
    0)
      echo "The committed card already tracks the public tip; nothing to commit."
      ;;
    10)
      echo "The refresh staged new artifacts (exit 10); committing and pushing them."
      run git commit -m 'docs: refresh commit graph' -- "${graph_paths[@]}"
      run git push
      ;;
    *)
      echo "error: scripts/refresh-commit-graph.sh failed (exit $refresh_status)." >&2
      exit "$refresh_status"
      ;;
  esac
fi

step "4/5 Check the committed card against public history"
run cargo xtask commit-graph --check --source public

step "5/5 Compare the card with origin/main"
json="docs/media/commit-graph.json"
if [ "$dry_run" -eq 1 ]; then
  printf '  card:        totals.commits from %s\n' "$json"
  printf '  origin/main: git rev-list --count origin/main\n'
  printf '  fail when the card differs by more than its self-counted refresh commit\n'
else
  if [ ! -f "$json" ]; then
    echo "error: $json is missing; the commit graph has not been generated." >&2
    exit 1
  fi

  card_count=$(sed -n 's/^[[:space:]]*"commits": \([0-9][0-9]*\),$/\1/p' "$json" | head -n 1)
  if [ -z "$card_count" ]; then
    echo "error: $json carries no totals.commits value." >&2
    exit 1
  fi

  origin_count=$(git rev-list --count origin/main)
  allowed=0
  if grep -q '^[[:space:]]*"pending_refresh": true,$' "$json"; then
    allowed=1
  fi
  delta=$((card_count - origin_count))

  echo "  card:        $card_count commits"
  echo "  origin/main: $origin_count commits"

  if [ "$delta" -lt 0 ] || [ "$delta" -gt "$allowed" ]; then
    echo "error: the card counts $card_count commits but origin/main has $origin_count" >&2
    echo "error: the mismatch is beyond the self-counted refresh commit ($allowed)." >&2
    exit 1
  fi
  if [ "$allowed" -gt 0 ] && [ "$delta" -eq "$allowed" ]; then
    echo "  The card is one commit ahead: its self-counted refresh commit is not in origin/main yet."
  fi
fi

printf '\nPublish complete.\n'
