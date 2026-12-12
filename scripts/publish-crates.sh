#!/usr/bin/env bash
# Publish the two crates in dependency order.
#
#   scripts/publish-crates.sh
#
# The script:
#   1. refuses a dirty working tree,
#   2. requires the release tag v<workspace version> to exist,
#   3. dry-runs orion-scan-core,
#   4. publishes orion-scan-core,
#   5. polls the crates.io sparse index until the new core version appears,
#   6. publishes orion-scan.
#
# It never passes --allow-dirty: a release must be built from a committed tree.
#
# Environment overrides:
#   CRATES_IO_INDEX_URL  sparse index base (default https://index.crates.io)
#   PUBLISH_TIMEOUT      seconds to wait for the index (default 600)
#   PUBLISH_INTERVAL     seconds between index polls (default 5)
#
# Exit codes: 0 success, 2 precondition/usage error, 3 runtime error.
set -euo pipefail

core_package="orion-scan-core"
cli_package="orion-scan"
index_url="${CRATES_IO_INDEX_URL:-https://index.crates.io}"
poll_timeout="${PUBLISH_TIMEOUT:-600}"
poll_interval="${PUBLISH_INTERVAL:-5}"

repo_root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$repo_root"

die() {
  local status="$1"
  shift
  printf 'error: %s\n' "$*" >&2
  exit "$status"
}

workspace_version() {
  awk '
    /^\[workspace\.package\]/ { in_package = 1; next }
    /^\[/ { in_package = 0 }
    in_package && /^[[:space:]]*version[[:space:]]*=/ {
      line = $0
      sub(/^[^"]*"/, "", line)
      sub(/".*$/, "", line)
      print line
      exit
    }
  ' Cargo.toml
}

index_path_for() {
  local name="$1"
  local length="${#name}"
  case "$length" in
    1) printf '1/%s\n' "$name" ;;
    2) printf '2/%s\n' "$name" ;;
    3) printf '3/%s/%s\n' "${name:0:1}" "$name" ;;
    *) printf '%s/%s/%s\n' "${name:0:2}" "${name:2:2}" "$name" ;;
  esac
}

case "$poll_timeout" in
  '' | *[!0-9]*) die 2 "PUBLISH_TIMEOUT must be a non-negative integer, got '$poll_timeout'" ;;
esac
case "$poll_interval" in
  '' | *[!0-9]*) die 2 "PUBLISH_INTERVAL must be a non-negative integer, got '$poll_interval'" ;;
esac

version=$(workspace_version)
[ -n "$version" ] || die 2 "could not read version from [workspace.package] in Cargo.toml"

core_requirement=$(
  sed -n 's/^[[:space:]]*orion-scan-core[[:space:]]*=[[:space:]]*{[^}]*version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' \
    crates/orion-scan/Cargo.toml | head -n 1
)
if [ "$core_requirement" != "=$version" ]; then
  die 2 "orion-scan pins orion-scan-core as '${core_requirement:-<missing>}', expected '=$version'; bump the pin with the workspace version"
fi

command -v cargo >/dev/null 2>&1 || die 2 "cargo is not on PATH"
command -v curl >/dev/null 2>&1 || die 2 "curl is required to poll the crates.io index"
git rev-parse --is-inside-work-tree >/dev/null 2>&1 || die 2 "not inside a git repository"

dirty=$(git status --porcelain)
if [ -n "$dirty" ]; then
  printf 'error: the working tree is dirty; commit or stash these paths first:\n' >&2
  printf '%s\n' "$dirty" >&2
  exit 2
fi

tag="v$version"
if ! git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
  die 2 "missing git tag $tag; tag the release commit before publishing"
fi

printf 'Publishing %s %s and %s %s (tag %s)\n' \
  "$core_package" "$version" "$cli_package" "$version" "$tag" >&2

printf '\n[1/4] Dry-run %s\n' "$core_package" >&2
cargo publish --dry-run -p "$core_package"

printf '\n[2/4] Publish %s\n' "$core_package" >&2
cargo publish -p "$core_package"

printf '\n[3/4] Wait for %s %s in the index\n' "$core_package" "$version" >&2
index_path=$(index_path_for "$core_package")
version_url="${index_url%/}/$index_path"
deadline=$((SECONDS + poll_timeout))
while :; do
  if curl -fsSL --max-time 15 "$version_url" \
    | grep -q "\"vers\":\"$version\""; then
    break
  fi
  if [ "$SECONDS" -ge "$deadline" ]; then
    die 3 "$core_package $version did not appear in $version_url within ${poll_timeout}s"
  fi
  printf '  waiting for %s %s ...\n' "$core_package" "$version" >&2
  sleep "$poll_interval"
done
printf '  index has %s %s\n' "$core_package" "$version" >&2

printf '\n[4/4] Publish %s\n' "$cli_package" >&2
cargo publish -p "$cli_package"

printf '\nPublished %s %s, then %s %s.\n' \
  "$core_package" "$version" "$cli_package" "$version" >&2
