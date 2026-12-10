#!/usr/bin/env bash
# Print the image references to publish for one release.
#
#   scripts/docker-tags.sh <image> <tag> <prerelease>
#
#   image       registry/repository, for example ghcr.io/owner/name
#   tag         git tag of the release, for example v0.1.0 or v0.1.0-rc.1
#   prerelease  "true" or "false", as GitHub reports the release
#
# One reference per line, the version always and the moving channel tag only
# for a final release. <prerelease> must be the word false for that: a release
# candidate publishes its own version and must not move what users get by
# default.
#
# Exit codes: 0 success, 2 usage error (bad arguments or a tag that is not
# vX.Y.Z or vX.Y.Z-suffix).
set -euo pipefail

die() {
  local status="$1"
  shift
  printf 'error: %s\n' "$*" >&2
  exit "$status"
}

if [[ $# -ne 3 ]]; then
  die 2 "usage: scripts/docker-tags.sh <image> <tag> <prerelease>"
fi

image="$1"
tag="$2"
prerelease="$3"

[[ -n "$image" ]] || die 2 "the image must not be empty"

if [[ ! "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]]; then
  die 2 "tag must look like v<major>.<minor>.<patch>[-<suffix>], got: $tag"
fi

case "$prerelease" in
  true | false) ;;
  *) die 2 "prerelease must be true or false, got: $prerelease" ;;
esac

printf '%s:%s\n' "$image" "${tag#v}"
if [[ "$prerelease" == false ]]; then
  printf '%s:latest\n' "$image"
fi
