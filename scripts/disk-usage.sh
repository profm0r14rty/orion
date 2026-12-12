#!/usr/bin/env bash
# Show where build disk space went.
#
#   scripts/disk-usage.sh            # report only; never deletes anything
#   scripts/disk-usage.sh --clean    # report, confirm, then delete regenerable caches
#
# Run from the repository root. Exit codes: 0 success or aborted clean,
# 2 usage error.
set -euo pipefail

# Only these fixed, regenerable paths are ever removed by --clean.
readonly clean_paths=(
  target/debug/incremental
  target/bench-corpus
  target/distrib
  target/package
  target/wiki-repo
  target/nextest
)

die() {
  local status="$1"
  shift
  printf 'error: %s\n' "$*" >&2
  exit "$status"
}

script_dir=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
repo_root=$(CDPATH='' cd -- "$script_dir/.." && pwd -P)
current_dir=$(pwd -P)
if [[ "$current_dir" != "$repo_root" ]]; then
  die 2 "run from the repository root: $repo_root"
fi

clean=false
while [[ $# -gt 0 ]]; do
  case "$1" in
    --clean) clean=true ;;
    *) die 2 "usage: scripts/disk-usage.sh [--clean]" ;;
  esac
  shift
done

printf 'Filesystem (current directory):\n'
df -h .

if [[ -d target ]]; then
  printf '\nTarget directories (direct children of target/):\n'
  while IFS= read -r -d '' dir; do
    du -sh -- "$dir"
  done < <(find target -mindepth 1 -maxdepth 1 -type d -print0 | sort -z)
else
  printf '\nTarget directory: missing (target/)\n'
fi

printf '\nCargo and toolchain caches:\n'
for cache in "$HOME/.cargo/registry" "$HOME/.cargo/git" "$HOME/.rustup/toolchains"; do
  if [[ -e "$cache" ]]; then
    du -sh -- "$cache"
  fi
done

if [[ "$clean" == true ]]; then
  printf '\nPaths that --clean will delete if present:\n'
  for path in "${clean_paths[@]}"; do
    if [[ -e "$path" ]]; then
      du -sh -- "$path"
    else
      printf 'missing  %s\n' "$path"
    fi
  done

  printf '\nDelete these paths? [y/N] '
  answer=""
  if ! read -r answer; then
    answer=""
  fi
  case "$answer" in
    y | Y | yes | YES | Yes) ;;
    *)
      printf 'Nothing deleted.\n'
      exit 0
      ;;
  esac

  for path in "${clean_paths[@]}"; do
    if [[ -e "$path" ]]; then
      rm -rf -- "$path"
    fi
  done
  printf 'Deleted regenerable build caches.\n'
fi
