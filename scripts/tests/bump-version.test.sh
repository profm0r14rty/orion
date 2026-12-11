#!/usr/bin/env bash
# Tests for scripts/bump-version.sh.
#
#   bash scripts/tests/bump-version.test.sh
#
# Builds minimal fake workspaces in a temporary directory and runs a copy of
# the script there. The fake workspace has no dependencies, so the cargo check
# the script runs resolves only the three members and never touches the
# network.
set -euo pipefail

script_dir=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
bump="$script_dir/../bump-version.sh"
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

make_workspace() {
  local dir="$1"
  mkdir -p "$dir/scripts" "$dir/crates/a/src" "$dir/crates/b/src" \
    "$dir/xtask/src" "$dir/packaging/pypi"
  cp "$bump" "$dir/scripts/bump-version.sh"
  chmod +x "$dir/scripts/bump-version.sh"

  cat >"$dir/Cargo.toml" <<'EOF'
[workspace]
members = ["crates/a", "crates/b", "xtask"]
resolver = "2"

[workspace.package]
version = "1.2.3"
edition = "2021"
EOF

  cat >"$dir/crates/a/Cargo.toml" <<'EOF'
[package]
name = "a"
version.workspace = true
edition.workspace = true
EOF

  cat >"$dir/crates/b/Cargo.toml" <<'EOF'
[package]
name = "b"
version.workspace = true
edition.workspace = true

[dependencies]
a = { version = "=1.2.3", path = "../a" }
EOF

  cat >"$dir/xtask/Cargo.toml" <<'EOF'
[package]
name = "xtask"
version.workspace = true
edition.workspace = true

[dependencies]
a = { version = "1.2.3", path = "../crates/a" }
b = { version = "1.2.3", path = "../crates/b" }
EOF

  cat >"$dir/packaging/pypi/pyproject.toml" <<'EOF'
[project]
name = "fake"
version = "1.2.3"
EOF

  : >"$dir/crates/a/src/lib.rs"
  : >"$dir/crates/b/src/lib.rs"
  printf 'fn main() {}\n' >"$dir/xtask/src/main.rs"
}

snapshot() {
  local dir="$1"
  (cd "$dir" && find . -type f -print0 | sort -z | xargs -0 sha256sum)
}

expect_contains() {
  local name="$1"
  local file="$2"
  local text="$3"
  if grep -qF -- "$text" "$file"; then
    pass "$name"
  else
    fail "$name: $file does not contain [$text]"
  fi
}

expect_not_contains() {
  local name="$1"
  local file="$2"
  local text="$3"
  if grep -qF -- "$text" "$file"; then
    fail "$name: $file still contains [$text]"
  else
    pass "$name"
  fi
}

expect_output_contains() {
  local name="$1"
  local output="$2"
  local text="$3"
  if [[ "$output" == *"$text"* ]]; then
    pass "$name"
  else
    fail "$name: output does not contain [$text]"
  fi
}

# --- --dry-run: lists the changes and leaves every byte alone -----------------

dry_dir="$work/dry"
make_workspace "$dry_dir"
dry_before=$(snapshot "$dry_dir")
dry_status=0
dry_output=$(cd "$dry_dir" && ./scripts/bump-version.sh 1.4.0-rc.1 --dry-run 2>"$work/dry.err") ||
  dry_status=$?
if [[ "$dry_status" -eq 0 ]]; then
  pass "dry run: exit 0"
else
  fail "dry run: expected exit 0, got $dry_status"
fi
dry_after=$(snapshot "$dry_dir")
if [[ "$dry_before" == "$dry_after" ]]; then
  pass "dry run: no file changed"
else
  fail "dry run: at least one file changed"
fi
expect_output_contains "dry run: lists the exact pin" "$dry_output" "crates/b/Cargo.toml:"
expect_output_contains "dry run: lists an xtask pin" "$dry_output" "xtask/Cargo.toml:"
expect_output_contains "dry run: shows the new version" "$dry_output" "1.4.0-rc.1"
if [[ -n "$(find "$dry_dir" -name Cargo.lock -print -quit)" ]]; then
  fail "dry run: wrote Cargo.lock"
else
  pass "dry run: did not write Cargo.lock"
fi

# --- a real bump: every pin and the pypi mirror move --------------------------

bump_dir="$work/bump"
make_workspace "$bump_dir"
bump_status=0
(cd "$bump_dir" && ./scripts/bump-version.sh 1.4.0-rc.1 >"$work/bump.out" 2>"$work/bump.err") ||
  bump_status=$?
if [[ "$bump_status" -eq 0 ]]; then
  pass "bump: exit 0"
else
  fail "bump: expected exit 0, got $bump_status"
  printf '%s\n' '--- stderr ---' >&2
  cat "$work/bump.err" >&2
fi
expect_contains "bump: root version" "$bump_dir/Cargo.toml" 'version = "1.4.0-rc.1"'
expect_not_contains "bump: old root version gone" "$bump_dir/Cargo.toml" '1.2.3'
expect_contains "bump: exact pin" "$bump_dir/crates/b/Cargo.toml" \
  'a = { version = "=1.4.0-rc.1", path = "../a" }'
expect_contains "bump: first xtask pin" "$bump_dir/xtask/Cargo.toml" \
  'a = { version = "1.4.0-rc.1", path = "../crates/a" }'
expect_contains "bump: second xtask pin" "$bump_dir/xtask/Cargo.toml" \
  'b = { version = "1.4.0-rc.1", path = "../crates/b" }'
expect_contains "bump: pypi mirror" "$bump_dir/packaging/pypi/pyproject.toml" \
  'version = "1.4.0-rc.1"'
expect_contains "bump: Cargo.lock updated" "$bump_dir/Cargo.lock" \
  'version = "1.4.0-rc.1"'

if grep -rF --include=Cargo.toml -e '1.2.3' "$bump_dir" >/dev/null; then
  fail "bump: the old version remains in a Cargo.toml"
  grep -rnF --include=Cargo.toml -e '1.2.3' "$bump_dir" >&2 || true
else
  pass "bump: old version gone from every Cargo.toml"
fi

# --- a pin left stale by an earlier bump is repaired --------------------------

stale_dir="$work/stale"
make_workspace "$stale_dir"
sed -i 's|a = { version = "1.2.3", path = "../crates/a" }|a = { version = "0.9.0", path = "../crates/a" }|' \
  "$stale_dir/xtask/Cargo.toml"
stale_status=0
(cd "$stale_dir" && ./scripts/bump-version.sh 1.4.0-rc.1 >/dev/null 2>"$work/stale.err") ||
  stale_status=$?
if [[ "$stale_status" -eq 0 ]]; then
  pass "stale pin: exit 0"
else
  fail "stale pin: expected exit 0, got $stale_status"
  cat "$work/stale.err" >&2
fi
expect_contains "stale pin: repaired to the new version" "$stale_dir/xtask/Cargo.toml" \
  'a = { version = "1.4.0-rc.1", path = "../crates/a" }'
expect_not_contains "stale pin: old value gone" "$stale_dir/xtask/Cargo.toml" '0.9.0'

# --- malformed versions are rejected with exit 2 and change nothing -----------

invalid_dir="$work/invalid"
make_workspace "$invalid_dir"
invalid_before=$(snapshot "$invalid_dir")

expect_exit_2() {
  local name="$1"
  shift
  local status=0
  (cd "$invalid_dir" && ./scripts/bump-version.sh "$@" >/dev/null 2>&1) || status=$?
  if [[ "$status" -eq 2 ]]; then
    pass "$name: exit 2"
  else
    fail "$name: expected exit 2, got $status"
  fi
}

expect_exit_2 "no arguments"
expect_exit_2 "empty version" ""
expect_exit_2 "short version" "1.2"
expect_exit_2 "v prefix" "v1.2.3"
expect_exit_2 "empty prerelease" "1.2.3-"
expect_exit_2 "build metadata" "1.2.3+build.5"
expect_exit_2 "leading zero" "01.2.3"
expect_exit_2 "four components" "1.2.3.4"

invalid_after=$(snapshot "$invalid_dir")
if [[ "$invalid_before" == "$invalid_after" ]]; then
  pass "invalid versions: no file changed"
else
  fail "invalid versions: at least one file changed"
fi

# --- the current version is a no-op -----------------------------------------

noop_dir="$work/noop"
make_workspace "$noop_dir"
noop_status=0
noop_output=$(cd "$noop_dir" && ./scripts/bump-version.sh 1.2.3 --dry-run 2>/dev/null) ||
  noop_status=$?
if [[ "$noop_status" -eq 0 ]]; then
  pass "no-op: exit 0"
else
  fail "no-op: expected exit 0, got $noop_status"
fi
if [[ -z "$noop_output" ]]; then
  pass "no-op: prints no changes"
else
  fail "no-op: expected no stdout, got [$noop_output]"
fi

if [[ "$failures" -ne 0 ]]; then
  printf '%d case(s) failed\n' "$failures" >&2
  exit 1
fi
printf 'all cases passed\n'
