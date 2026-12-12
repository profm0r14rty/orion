#!/usr/bin/env bash
# Tests for scripts/release-notes.sh.
#
#   bash scripts/tests/release-notes.test.sh
#
# Builds a throwaway repository with a small Keep a Changelog file and runs a
# copy of the script there, so the real docs/CHANGELOG.md is never touched.
# No network access.
set -euo pipefail

script_dir=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
release_notes="$script_dir/../release-notes.sh"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT

failures=0

fail() {
  printf 'FAIL %s\n' "$*" >&2
  failures=$((failures + 1))
}

pass() {
  printf 'ok %s\n' "$*"
}

mkdir -p "$work/scripts" "$work/docs"
cp "$release_notes" "$work/scripts/release-notes.sh"
chmod +x "$work/scripts/release-notes.sh"

cat >"$work/docs/CHANGELOG.md" <<'EOF'
# Changelog

All notable changes to this fixture are recorded here.

## [Unreleased]

### Added

- unreleased marker line.

## [0.1.0] - 2026-01-15

### Added

- 0.1.0 marker line.

### Fixed

- 0.1.0 second marker line.

## 0.0.9 - 2025-12-01

### Fixed

- 0.0.9 marker line.
EOF

# expect_stdout <case> <expected> <version>
expect_stdout() {
  local name="$1"
  local want="$2"
  local version="$3"
  local got
  local status=0
  got=$("$work/scripts/release-notes.sh" "$version" 2>"$work/stderr") || status=$?
  if [[ "$status" -ne 0 ]]; then
    fail "$name: expected exit 0, got $status"
    return
  fi
  if [[ "$got" != "$want" ]]; then
    fail "$name: expected [$want], got [$got]"
    return
  fi
  pass "$name"
}

# --- a bracketed, dated section prints only its own body ---------------------

expected_010='### Added

- 0.1.0 marker line.

### Fixed

- 0.1.0 second marker line.'
expect_stdout "0.1.0 prints its own body only" "$expected_010" "0.1.0"

# --- an unbracketed, dated heading is accepted too ---------------------------

expected_009='### Fixed

- 0.0.9 marker line.'
expect_stdout "0.0.9 leaves off the heading date" "$expected_009" "0.0.9"

# --- unreleased is selected by the lowercase word ----------------------------

expected_unreleased='### Added

- unreleased marker line.'
expect_stdout "unreleased prints the Unreleased body" "$expected_unreleased" "unreleased"

# --- a missing version is an error with nothing on stdout --------------------

status=0
stdout=$("$work/scripts/release-notes.sh" 9.9.9 2>"$work/stderr") || status=$?
if [[ "$status" -eq 2 ]]; then
  pass "missing version: exit 2"
else
  fail "missing version: expected exit 2, got $status"
fi
if [[ -z "$stdout" ]]; then
  pass "missing version: no stdout"
else
  fail "missing version: expected no stdout, got [$stdout]"
fi
if [[ -s "$work/stderr" ]]; then
  pass "missing version: message on stderr"
else
  fail "missing version: expected a message on stderr"
fi

# --- no argument is a usage error, not a fallback to Unreleased --------------

status=0
stdout=$("$work/scripts/release-notes.sh" 2>"$work/stderr") || status=$?
if [[ "$status" -eq 2 ]]; then
  pass "no argument: exit 2"
else
  fail "no argument: expected exit 2, got $status"
fi
if [[ -z "$stdout" ]]; then
  pass "no argument: no stdout"
else
  fail "no argument: expected no stdout, got [$stdout]"
fi

if [[ "$failures" -ne 0 ]]; then
  printf '%d case(s) failed\n' "$failures" >&2
  exit 1
fi
printf 'all cases passed\n'
