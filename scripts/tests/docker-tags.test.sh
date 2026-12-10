#!/usr/bin/env bash
# Tests for scripts/docker-tags.sh.
#
#   bash scripts/tests/docker-tags.test.sh
#
# Prints one line per case and exits non-zero if any case fails. No network,
# no docker: only the tag computation is exercised.
set -euo pipefail

script_dir=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
tags="$script_dir/../docker-tags.sh"
image="ghcr.io/example/orion"

failures=0

fail() {
  printf 'FAIL %s\n' "$*" >&2
  failures=$((failures + 1))
}

pass() {
  printf 'ok %s\n' "$*"
}

# expect_output <case> <expected stdout> <tag> <prerelease>
expect_output() {
  local name="$1"
  local want="$2"
  local tag="$3"
  local prerelease="$4"
  local got
  if ! got="$("$tags" "$image" "$tag" "$prerelease" 2>/dev/null)"; then
    fail "$name: exited non-zero"
    return
  fi
  if [[ "$got" != "$want" ]]; then
    fail "$name: expected [$want], got [$got]"
    return
  fi
  pass "$name"
}

# expect_rejected <case> <tag> <prerelease>
expect_rejected() {
  local name="$1"
  local tag="$2"
  local prerelease="$3"
  local status=0
  local stdout
  local stderr_file
  stderr_file="$(mktemp)"
  stdout="$("$tags" "$image" "$tag" "$prerelease" 2>"$stderr_file")" || status=$?
  if [[ "$status" -ne 2 ]]; then
    rm -f "$stderr_file"
    fail "$name: expected exit 2, got $status"
    return
  fi
  if [[ -n "$stdout" ]]; then
    rm -f "$stderr_file"
    fail "$name: expected no stdout, got [$stdout]"
    return
  fi
  if [[ ! -s "$stderr_file" ]]; then
    rm -f "$stderr_file"
    fail "$name: expected a message on stderr"
    return
  fi
  rm -f "$stderr_file"
  pass "$name"
}

# (a) A release candidate publishes only its own version.
expect_output "rc only" \
  "$image:0.1.0-rc.1" \
  v0.1.0-rc.1 true

# (b) A final release publishes its version and moves the channel tag.
expect_output "final version and channel" \
  "$image:0.1.0
$image:latest" \
  v0.1.0 false

# (c) A final version number still gets no channel tag when the release is a
# prerelease, so a re-published final tag cannot be demoted or promoted by
# accident.
expect_output "final version marked prerelease" \
  "$image:0.1.0" \
  v0.1.0 true

# (d) Anything that is not vX.Y.Z or vX.Y.Z-suffix is rejected.
expect_rejected "malformed tag without v" 0.1.0 false
expect_rejected "malformed tag short" v0.1 false
expect_rejected "malformed tag empty suffix" v0.1.0- false
expect_rejected "malformed tag with build metadata" v0.1.0+build.5 false

if [[ "$failures" -ne 0 ]]; then
  printf '%d case(s) failed\n' "$failures" >&2
  exit 1
fi
printf 'all cases passed\n'
