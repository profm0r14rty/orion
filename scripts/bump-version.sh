#!/usr/bin/env bash
# Bump the workspace version everywhere it is pinned.
#
#   scripts/bump-version.sh <version> [--dry-run]
#
# <version> is a semantic version with an optional prerelease suffix:
# <major>.<minor>.<patch>[-<prerelease>]. Build metadata is rejected.
#
# The current version is read from [workspace.package] in the root Cargo.toml.
# The new version is written to:
#   * the root Cargo.toml,
#   * every Cargo.toml under crates/ and xtask/ (including exact path pins),
#   * packaging/pypi/pyproject.toml, only when it contains the old version.
# target/ and legacy/ are skipped. Path dependencies inside the workspace are
# aligned to the new version even when an earlier bump missed them, so a stale
# pin cannot survive a version change.
#
# The script then runs `cargo check --workspace` (which updates Cargo.lock),
# fails if the old version is still present in any Cargo.toml outside target/
# and legacy/, fails if a workspace path pin still disagrees with the new
# version, and prints `git diff --stat`. It never commits and never tags.
#
# --dry-run prints the file and line of every change and writes nothing; it
# does not run cargo and does not touch Cargo.lock. Running the script with the
# version already in the workspace is a no-op.
#
# Exit codes: 0 success, 1 a stale version or pin remains, 2 usage/validation
# error, 3 cargo check or another runtime step failed.
set -euo pipefail

usage() {
  printf 'usage: %s <version> [--dry-run]\n' "${0##*/}"
}

die() {
  local status="$1"
  shift
  printf 'bump-version: error: %s\n' "$*" >&2
  exit "$status"
}

version=""
dry_run=0
for argument in "$@"; do
  case "$argument" in
    --dry-run)
      dry_run=1
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    -*)
      die 2 "unknown option: $argument"
      ;;
    *)
      if [[ -n "$version" ]]; then
        die 2 "unexpected argument: $argument"
      fi
      version="$argument"
      ;;
  esac
done

if [[ -z "$version" ]]; then
  usage >&2
  exit 2
fi

semver_re='^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$'
if [[ ! "$version" =~ $semver_re ]]; then
  die 2 "invalid version '$version': expected <major>.<minor>.<patch>[-<prerelease>]"
fi

# Use the workspace in the current directory when it is one (this is how the
# tests exercise a throwaway workspace); otherwise derive it from the script.
script_dir=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
if [[ -f "$PWD/Cargo.toml" ]] && grep -q '^\[workspace\.package\]' "$PWD/Cargo.toml"; then
  repo_root="$PWD"
else
  repo_root=$(CDPATH='' cd -- "$script_dir/.." && pwd -P)
fi
[[ -f "$repo_root/Cargo.toml" ]] || die 2 "no Cargo.toml at $repo_root"

old_version=$(
  awk '
    /^\[workspace\.package\][[:space:]]*$/ { in_package = 1; next }
    /^\[/ { in_package = 0 }
    in_package && /^[[:space:]]*version[[:space:]]*=/ {
      line = $0
      sub(/^[^"]*"/, "", line)
      sub(/".*$/, "", line)
      print line
      exit
    }
  ' "$repo_root/Cargo.toml"
) || old_version=""
[[ -n "$old_version" ]] ||
  die 2 "could not read version from [workspace.package] in $repo_root/Cargo.toml"

if [[ "$old_version" == "$version" ]]; then
  printf 'bump-version: already at %s; no changes\n' "$version" >&2
  exit 0
fi

temp_files=()
cleanup() {
  if ((${#temp_files[@]})); then
    rm -f -- "${temp_files[@]}"
  fi
}
trap cleanup EXIT

# Rewrite one file. A line changes when it contains the old version, or when it
# is an inline dependency table carrying both a version and a path: those are
# the workspace pins, and they must follow the workspace version even if an
# earlier bump left one behind.
process_file() {
  local file="$1"
  local display="$2"
  local normalize_pins="$3"
  local line=""
  local line_number=0
  local original=""
  local changed=0
  local tmp=""
  local pin_re='^([[:space:]]*[A-Za-z0-9_.-]+[[:space:]]*=[[:space:]]*\{.*version[[:space:]]*=[[:space:]]*")([=^~]?)([^"]*)(".*)$'

  if [[ "$dry_run" -eq 0 ]]; then
    tmp=$(mktemp "$(dirname -- "$file")/.bump-version.XXXXXX")
    temp_files+=("$tmp")
  fi

  while IFS= read -r line || [[ -n "$line" ]]; do
    line_number=$((line_number + 1))
    original="$line"

    if [[ "$line" == *"$old_version"* ]]; then
      line=${line//"$old_version"/"$version"}
    fi

    if [[ "$normalize_pins" -eq 1 ]] &&
      [[ "$line" == *"{"* ]] &&
      [[ "$line" == *path[[:space:]]*=* ]] &&
      [[ "$line" =~ $pin_re ]]; then
      line="${BASH_REMATCH[1]}${BASH_REMATCH[2]}${version}${BASH_REMATCH[4]}"
    fi

    if [[ "$line" != "$original" ]]; then
      changed=1
      if [[ "$dry_run" -eq 1 ]]; then
        printf '%s:%s: %s\n' "$display" "$line_number" "$line"
      fi
    fi
    if [[ "$dry_run" -eq 0 ]]; then
      printf '%s\n' "$line" >>"$tmp"
    fi
  done <"$file"

  if [[ "$dry_run" -eq 1 ]]; then
    return 0
  fi
  if [[ "$changed" -eq 0 ]]; then
    rm -f -- "$tmp"
    return 0
  fi

  chmod --reference="$file" -- "$tmp"
  mv -f -- "$tmp" "$file"
  printf 'bump-version: updated %s\n' "$display" >&2
}

manifest_files=("$repo_root/Cargo.toml")
search_roots=()
if [[ -d "$repo_root/crates" ]]; then
  search_roots+=("$repo_root/crates")
fi
if [[ -d "$repo_root/xtask" ]]; then
  search_roots+=("$repo_root/xtask")
fi
if ((${#search_roots[@]})); then
  while IFS= read -r -d '' manifest; do
    manifest_files+=("$manifest")
  done < <(
    find "${search_roots[@]}" -type f -name Cargo.toml \
      -not -path '*/target/*' -not -path '*/legacy/*' -print0 | sort -z
  )
fi

for manifest in "${manifest_files[@]}"; do
  process_file "$manifest" "${manifest#"$repo_root"/}" 1
done

pypi_project="$repo_root/packaging/pypi/pyproject.toml"
if [[ -f "$pypi_project" ]] && grep -qF -- "$old_version" "$pypi_project"; then
  process_file "$pypi_project" "packaging/pypi/pyproject.toml" 0
fi

if [[ "$dry_run" -eq 1 ]]; then
  printf 'bump-version: dry run, no files written\n' >&2
  exit 0
fi

command -v cargo >/dev/null 2>&1 || die 3 "cargo is not on PATH"
printf 'bump-version: running cargo check --workspace\n' >&2
if ! (cd "$repo_root" && cargo check --workspace); then
  die 3 "cargo check --workspace failed; fix the manifests and re-run"
fi

# The old version must not survive anywhere cargo would read it.
remaining=()
while IFS= read -r -d '' manifest; do
  while IFS= read -r hit; do
    remaining+=("${manifest#"$repo_root"/}:$hit")
  done < <(grep -nF -- "$old_version" "$manifest" || true)
done < <(
  find "$repo_root" \( -name target -o -name legacy -o -name .git \) -prune -o \
    -type f -name Cargo.toml -print0
)
if ((${#remaining[@]})); then
  printf 'bump-version: error: the old version %s still appears in:\n' "$old_version" >&2
  printf '  %s\n' "${remaining[@]}" >&2
  exit 1
fi

# A path pin that still disagrees with the workspace version is exactly the
# stale pin a missed bump leaves behind.
stale_pins=()
for manifest in "${manifest_files[@]}"; do
  line_number=0
  while IFS= read -r line || [[ -n "$line" ]]; do
    line_number=$((line_number + 1))
    [[ "$line" == *"{"* && "$line" == *path[[:space:]]*=* ]] || continue
    if [[ "$line" =~ version[[:space:]]*=[[:space:]]*\"([=^~]?)([^\"]*)\" ]]; then
      requirement="${BASH_REMATCH[2]}"
      if [[ "$requirement" != "$version" ]]; then
        stale_pins+=("${manifest#"$repo_root"/}:$line_number: $requirement")
      fi
    fi
  done <"$manifest"
done
if ((${#stale_pins[@]})); then
  printf 'bump-version: error: workspace path pins still disagree with %s:\n' "$version" >&2
  printf '  %s\n' "${stale_pins[@]}" >&2
  exit 1
fi

if git -C "$repo_root" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  git -C "$repo_root" diff --stat
else
  printf 'bump-version: not a git work tree; skipping git diff --stat\n' >&2
fi
printf 'bump-version: %s -> %s\n' "$old_version" "$version" >&2
