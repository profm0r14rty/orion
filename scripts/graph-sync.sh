#!/bin/bash
# Refresh the committed commit-graph card from LOCAL history, then commit it.
#
#   scripts/graph-sync.sh            check, regenerate and commit
#   scripts/graph-sync.sh --dry-run  print every command without running it
#
# This is the repair path for a card that is stale before a push, and for a
# commit that edits docs/readme-config.toml. It:
#   1. checks that origin is the repository named by source_url
#   2. requires a clean tree, or exactly one change to docs/readme-config.toml
#   3. runs cargo xtask commit-graph --auto --source local
#   4. commits the staged artifacts (and the configuration edit) when it changed
#
# It never pushes: its last line names the next command. Exit status 0 means
# the card was current or the refresh was committed; 2 is a usage or validation
# error; any other status is the generator's failure.
set -euo pipefail

usage() {
  sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//'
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

script_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
# Derive the root from the script location: a dry run must not call git at all.
repo_root=$(CDPATH='' cd -- "$script_dir/.." && pwd)
cd "$repo_root"

config_path="docs/readme-config.toml"

step() {
  printf '\n[%s]\n' "$*"
}

print_command() {
  printf '+'
  printf ' %q' "$@"
  printf '\n'
}

if [ "$dry_run" -eq 1 ]; then
  printf 'graph-sync (dry run): commands that would run, in order\n'
  step "1/4 Check the origin remote against source_url"
  print_command git remote get-url origin
  printf '  compare the normalised URL with source_url in %s\n' "$config_path"
  step "2/4 Inspect the working tree"
  print_command git status --porcelain
  printf '  clean -> normal mode; only %s changed -> config-edit mode\n' "$config_path"
  printf '  any other path -> error, because it would be swept into the commit\n'
  step "3/4 Refresh the card from local history"
  print_command cargo xtask commit-graph --auto --source local
  printf '  exit 0 -> the card is up to date\n'
  printf '  exit 10 -> the artifacts are staged; commit them in step 4\n'
  printf '  any other exit -> error that shows the generator output\n'
  step "4/4 Commit the staged refresh (only after exit 10)"
  print_command git commit -m 'docs: refresh commit graph'
  printf '  or, in config-edit mode:\n'
  print_command git add -- "$config_path"
  print_command git commit -m 'docs: update graph configuration and refresh commit graph'
  printf '\nnext: git push (or scripts/publish.sh)\n'
  exit 0
fi

# Lowercase, turn the scp-like git@host:owner/repo form into https, and strip a
# trailing .git and trailing slash, so the two URLs compare as a clone would.
normalize_url() {
  local url="$1"
  local rest host path
  url="${url#"${url%%[![:space:]]*}"}"
  url="${url%"${url##*[![:space:]]}"}"
  url="${url,,}"
  case "$url" in
    git@*:*)
      rest="${url#git@}"
      host="${rest%%:*}"
      path="${rest#*:}"
      url="https://${host}/${path}"
      ;;
    ssh://git@*)
      url="https://${url#ssh://git@}"
      ;;
  esac
  while [ "${url%/}" != "$url" ]; do
    url="${url%/}"
  done
  case "$url" in
    *.git)
      url="${url%.git}"
      ;;
  esac
  while [ "${url%/}" != "$url" ]; do
    url="${url%/}"
  done
  printf '%s\n' "$url"
}

step "1/4 Check the origin remote against source_url"
if [ ! -f "$config_path" ]; then
  echo "error: $config_path is missing" >&2
  exit 2
fi
source_url=$(sed -n 's/^[[:space:]]*source_url[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$config_path" | head -n 1)
if [ -z "$source_url" ]; then
  echo "error: $config_path has no source_url" >&2
  exit 2
fi
if ! origin_url=$(git remote get-url origin 2>/dev/null); then
  echo "error: this checkout has no origin remote" >&2
  echo "add it with: git remote add origin $source_url" >&2
  exit 2
fi
if [ "$(normalize_url "$origin_url")" != "$(normalize_url "$source_url")" ]; then
  echo "error: origin is not the repository named by $config_path" >&2
  echo "  origin:     $origin_url" >&2
  echo "  source_url: $source_url" >&2
  echo "fix it with: git remote set-url origin $source_url" >&2
  exit 2
fi

step "2/4 Inspect the working tree"
status_output=$(git status --porcelain)
mode="normal"
if [ -n "$status_output" ]; then
  changed_count=$(printf '%s\n' "$status_output" | wc -l | tr -d ' ')
  only_path=""
  if [ "$changed_count" -eq 1 ]; then
    only_path=$(printf '%s\n' "$status_output" | cut -c4-)
  fi
  if [ "$changed_count" -eq 1 ] && [ "$only_path" = "$config_path" ]; then
    mode="config-edit"
  else
    echo "error: the working tree must be clean, or contain exactly one change to $config_path." >&2
    echo "error: these paths would otherwise be swept into the refresh commit:" >&2
    while IFS= read -r line; do
      [ -n "$line" ] || continue
      printf '  %s\n' "$(printf '%s' "$line" | cut -c4-)" >&2
    done <<<"$status_output"
    exit 2
  fi
fi

# Stop an installed post-commit autopublish hook from starting a publish.
export ORION_AUTOPUBLISH_RUNNING="$repo_root"

step "3/4 Refresh the card from local history"
print_command cargo xtask commit-graph --auto --source local
status=0
output=$(cargo xtask commit-graph --auto --source local 2>&1) || status=$?
printf '%s\n' "$output"

case "$status" in
  0)
    echo ""
    echo "The card is up to date; nothing was staged or committed."
    ;;
  10)
    echo ""
    if [ "$mode" = "config-edit" ]; then
      echo "The refresh staged new artifacts (exit 10); committing them with the configuration edit."
      step "4/4 Commit the refresh"
      print_command git add -- "$config_path"
      git add -- "$config_path"
      print_command git commit -m 'docs: update graph configuration and refresh commit graph'
      git commit -m 'docs: update graph configuration and refresh commit graph'
    else
      echo "The refresh staged new artifacts (exit 10); committing them."
      step "4/4 Commit the refresh"
      print_command git commit -m 'docs: refresh commit graph'
      git commit -m 'docs: refresh commit graph'
    fi
    ;;
  *)
    echo "" >&2
    echo "error: the generator failed (exit $status); nothing was committed." >&2
    echo "the generator output is above" >&2
    exit "$status"
    ;;
esac

printf '\nnext: git push (or scripts/publish.sh)\n'
