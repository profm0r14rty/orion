#!/bin/bash
# Publish the current branch, repairing the commit-graph card from LOCAL
# history before the push so the pre-push hook can never block the repair.
#
#   scripts/publish.sh              run every step
#   scripts/publish.sh --dry-run    print every step and command, run nothing
#   scripts/publish.sh --graph-only skip the preflight checks
#   scripts/publish.sh --no-push    stop after the docs check
#   scripts/publish.sh --trace      trace every command with set -x
#
# The steps are, in order:
#   0. read source_ref and source_url, check origin, inspect the working tree
#   1. cargo fmt --check, clippy with warnings denied, nextest on the ci profile
#   2. run scripts/graph-sync.sh, which may create the refresh commit
#   3. cargo xtask docs-check against the now consistent card
#   4. git push (never forced)
#   5. fetch source_ref, check the card, and compare its count with origin
#
# The dry run calls no git at all. It never force-pushes, never rewrites
# history, and appends a full log to target/publish.log. When a post-commit
# autopublish hook is installed, the exported ORION_AUTOPUBLISH_RUNNING
# variable stops the refresh commit from starting another publish.
set -euo pipefail

usage() {
  sed -n '2,22p' "$0" | sed 's/^# \{0,1\}//'
}

dry_run=0
graph_only=0
no_push=0
trace=0
while [ "$#" -gt 0 ]; do
  case "$1" in
    --dry-run)
      dry_run=1
      ;;
    --graph-only)
      graph_only=1
      ;;
    --no-push)
      no_push=1
      ;;
    --trace)
      trace=1
      ;;
    --help | -h)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      echo "usage: $0 [--dry-run] [--graph-only] [--no-push] [--trace]" >&2
      exit 2
      ;;
  esac
  shift
done

script_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
if [ "$dry_run" -eq 1 ]; then
  # A preview must not read or write git state, so derive the root from the
  # script location instead of asking git.
  repo_root=$(CDPATH='' cd -- "$script_dir/.." && pwd)
else
  repo_root=$(git -C "$script_dir" rev-parse --show-toplevel)
fi
cd "$repo_root"

mkdir -p target
log_file="$repo_root/target/publish.log"
exec > >(tee -a "$log_file") 2>&1

export ORION_AUTOPUBLISH_RUNNING="$repo_root"

if [ "$trace" -eq 1 ]; then
  set -x
fi

mode_label=""
if [ "$dry_run" -eq 1 ]; then
  mode_label=" (dry run)"
fi
printf '\n== %s publish%s ==\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$mode_label"

step_name=""
step_remedy=""

step() {
  step_name="$1"
  step_remedy="$2"
  printf '\n[%s]\n' "$step_name"
}

print_command() {
  printf '+'
  printf ' %q' "$@"
  printf '\n'
}

fail_command() {
  local status="$1"
  shift
  {
    printf 'error: step %s failed (exit %s)\n' "$step_name" "$status"
    printf 'error: command:'
    printf ' %q' "$@"
    printf '\n'
    printf 'error: remedy: %s\n' "$step_remedy"
  } >&2
  exit "$status"
}

fail_message() {
  local status="$1"
  local command="$2"
  local remedy="$3"
  {
    printf 'error: step %s failed (exit %s)\n' "$step_name" "$status"
    printf 'error: command: %s\n' "$command"
    printf 'error: remedy: %s\n' "$remedy"
  } >&2
  exit "$status"
}

run() {
  print_command "$@"
  if [ "$dry_run" -eq 1 ]; then
    return 0
  fi
  local status=0
  "$@" || status=$?
  if [ "$status" -ne 0 ]; then
    fail_command "$status" "$@"
  fi
}

# Lowercase, turn the scp-like git@host:owner/repo form into https, and strip a
# trailing .git and trailing slash, so the two URLs compare as a clone would.
# This is the same normalisation scripts/graph-sync.sh uses.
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

config_path="docs/readme-config.toml"
json_path="docs/media/commit-graph.json"

step "0/5 Context" "commit or stash those paths, leaving at most an edit to $config_path"

if [ ! -f "$config_path" ]; then
  fail_message 2 "test -f $config_path" "restore $config_path from git"
fi
source_url=$(sed -n 's/^[[:space:]]*source_url[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$config_path" | head -n 1)
source_ref=$(sed -n 's/^[[:space:]]*source_ref[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$config_path" | head -n 1)
if [ -z "$source_url" ]; then
  fail_message 2 "read source_url from $config_path" "add source_url to [commit_graph] in $config_path"
fi
if [ -z "$source_ref" ]; then
  fail_message 2 "read source_ref from $config_path" "add source_ref to [commit_graph] in $config_path"
fi
printf 'source ref: %s\n' "$source_ref"

if [ "$dry_run" -eq 1 ]; then
  print_command git remote get-url origin
  printf '  compare the normalised URL with source_url: %s\n' "$source_url"
else
  print_command git remote get-url origin
  origin_status=0
  origin_url=$(git remote get-url origin 2>/dev/null) || origin_status=$?
  if [ "$origin_status" -ne 0 ]; then
    fail_message 2 "git remote get-url origin" "add it with: git remote add origin $source_url"
  fi
  if [ "$(normalize_url "$origin_url")" != "$(normalize_url "$source_url")" ]; then
    printf '  origin:     %s\n' "$origin_url" >&2
    printf '  source_url: %s\n' "$source_url" >&2
    fail_message 2 "compare the origin URL with source_url" "fix it with: git remote set-url origin $source_url"
  fi
fi

if [ "$dry_run" -eq 1 ]; then
  print_command git status --porcelain
  printf '  clean -> continue; only %s changed -> config-edit mode\n' "$config_path"
  printf '  any other path -> error, because it would be swept into the refresh commit\n'
else
  print_command git status --porcelain
  status_status=0
  status_output=$(git status --porcelain) || status_status=$?
  if [ "$status_status" -ne 0 ]; then
    fail_message "$status_status" "git status --porcelain" "fix the repository state, then re-run scripts/publish.sh"
  fi
  if [ -n "$status_output" ]; then
    changed_count=$(printf '%s\n' "$status_output" | wc -l | tr -d ' ')
    only_path=""
    if [ "$changed_count" -eq 1 ]; then
      only_path=$(printf '%s\n' "$status_output" | cut -c4-)
    fi
    if [ "$changed_count" -eq 1 ] && [ "$only_path" = "$config_path" ]; then
      printf '  Config-edit mode: only %s is modified; graph-sync.sh will commit it.\n' "$config_path"
    else
      printf 'error: the working tree must be clean, or contain exactly one change to %s.\n' "$config_path" >&2
      printf 'error: these paths would otherwise be swept into the refresh commit:\n' >&2
      while IFS= read -r line; do
        [ -n "$line" ] || continue
        printf '  %s\n' "$(printf '%s' "$line" | cut -c4-)" >&2
      done <<<"$status_output"
      fail_message 2 "git status --porcelain" "commit or stash those paths, leaving at most an edit to $config_path"
    fi
  fi
fi

if [ "$graph_only" -eq 0 ]; then
  step "1/5 Preflight checks" "fix the failing check; do not disable a lint or skip a test"
  step_remedy="run cargo fmt --all, commit the result, then re-run scripts/publish.sh"
  run cargo fmt --all --check
  step_remedy="fix the clippy warning without disabling the lint, then re-run scripts/publish.sh"
  run cargo clippy --workspace --all-targets -- -D warnings
  step_remedy="fix the failing test, then re-run scripts/publish.sh"
  run cargo nextest run --workspace --profile ci
fi

step "2/5 Graph sync" "run scripts/graph-sync.sh on a clean tree and fix the generator error it prints"
run scripts/graph-sync.sh

step "3/5 Docs check" "update the docs, or re-run scripts/graph-sync.sh, then re-run scripts/publish.sh"
run cargo xtask docs-check

if [ "$no_push" -eq 0 ]; then
  step "4/5 Push" "check the remote and network, then re-run scripts/publish.sh"
  print_command git push
  if [ "$dry_run" -eq 0 ]; then
    push_status=0
    push_output=$(git push 2>&1) || push_status=$?
    printf '%s\n' "$push_output"
    if [ "$push_status" -ne 0 ]; then
      if grep -qiE 'non-fast-forward|\[rejected\]|fetch first' <<<"$push_output"; then
        fail_message "$push_status" "git push" "git pull --rebase rewrites commits the card may reference; after it, re-run scripts/publish.sh (it will resync). Never force-push."
      fi
      fail_message "$push_status" "git push" "check the remote and network, then re-run scripts/publish.sh"
    fi
  fi

  step "5/5 Verify the card against origin" "check the remote, then re-run scripts/publish.sh"
  run git fetch origin "$source_ref"
  step_remedy="run scripts/graph-sync.sh, then re-run scripts/publish.sh"
  run cargo xtask commit-graph --check

  if [ "$dry_run" -eq 1 ]; then
    printf '  read totals.commits from %s and compare it with:\n' "$json_path"
    print_command git rev-list --count "origin/$source_ref"
    printf '  equal -> success; origin ahead -> stale warning (exit 0); card ahead -> error\n'
  else
    if [ ! -f "$json_path" ]; then
      fail_message 1 "read $json_path" "run scripts/graph-sync.sh, then re-run scripts/publish.sh"
    fi
    card_count=$(sed -n '/^[[:space:]]*"totals"[[:space:]]*:/,/^[[:space:]]*}/ s/^[[:space:]]*"commits"[[:space:]]*:[[:space:]]*\([0-9][0-9]*\).*/\1/p' "$json_path" | head -n 1)
    if [ -z "$card_count" ]; then
      fail_message 1 "read totals.commits from $json_path" "run scripts/graph-sync.sh, then re-run scripts/publish.sh"
    fi

    print_command git rev-list --count "origin/$source_ref"
    origin_count_status=0
    origin_count=$(git rev-list --count "origin/$source_ref") || origin_count_status=$?
    if [ "$origin_count_status" -ne 0 ]; then
      fail_message "$origin_count_status" "git rev-list --count origin/$source_ref" "run git fetch origin $source_ref, then re-run scripts/publish.sh"
    fi

    printf '  card:                %s commits\n' "$card_count"
    printf '  origin/%s: %s commits\n' "$source_ref" "$origin_count"

    if [ "$card_count" -eq "$origin_count" ]; then
      printf '  The card matches origin/%s.\n' "$source_ref"
    elif [ "$origin_count" -gt "$card_count" ]; then
      printf 'warning: origin/%s is ahead of the card by %s commit(s); the card is stale.\n' \
        "$source_ref" "$((origin_count - card_count))" >&2
      printf 'warning: run scripts/publish.sh again to resync the card.\n' >&2
    else
      fail_message 1 "compare totals.commits with git rev-list --count origin/$source_ref" "run scripts/publish.sh again; the refresh commit was not pushed"
    fi
  fi
else
  printf '\nStopped after step 3 (--no-push); nothing was pushed.\n'
fi

if [ "$no_push" -eq 0 ]; then
  printf '\nPublish complete.\n'
fi
