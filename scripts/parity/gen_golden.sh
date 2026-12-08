#!/usr/bin/env bash
# Generate normalized parity oracles from the legacy Python ECDAT scanner.
#
# For every fixture under tests/fixtures this runs the legacy scanner with
# --format json and pipes the payload through normalize.py.  demo_repo also
# gets a normalized CycloneDX CBOM.  Output is deterministic: running the
# script twice leaves tests/golden unchanged.
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
REPO_ROOT="$(cd -- "$SCRIPT_DIR/../.." && pwd -P)"
cd "$REPO_ROOT"

PYTHON="${ORION_LEGACY_PYTHON:-test_virt_env/bin/python}"
if ! command -v "$PYTHON" >/dev/null 2>&1 && [[ ! -x "$PYTHON" ]]; then
    echo "error: legacy Python not found: $PYTHON" >&2
    echo "hint: set ORION_LEGACY_PYTHON to the interpreter with ecdat installed" >&2
    exit 1
fi

FIXTURE_DIR="tests/fixtures"
GOLDEN_DIR="tests/golden"
NORMALIZE="$SCRIPT_DIR/normalize.py"

mkdir -p "$GOLDEN_DIR"

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

# Run the legacy scanner.  Only the payload goes to stdout; the scanner writes
# progress and warnings to stderr, which we leave on the terminal.
scan() {
    local fixture="$1"
    local format="$2"
    local destination="$3"
    PYTHONPATH=legacy "$PYTHON" -m ecdat scan "$fixture" --format "$format" \
        >"$destination"
}

# Print finding count and risk-level breakdown for a normalized findings file.
report() {
    local label="$1"
    local findings="$2"
    local count
    count="$(jq 'length' "$findings")"
    printf '%s: %s findings\n' "$label" "$count"
    jq -r --argjson order '["critical","high","medium","low","quantum-safe"]' '
        ([.[].risk_level]
            | group_by(.)
            | map({key: .[0], value: length})
            | from_entries) as $counts
        | $order[]
        | "  \(.): \($counts[.] // 0)"
    ' "$findings"
}

for fixture in "$FIXTURE_DIR"/*/; do
    fixture="${fixture%/}"
    name="$(basename "$fixture")"
    raw="$TMP_DIR/$name.json"
    normalized="$TMP_DIR/$name.findings.json"

    scan "$fixture" json "$raw"
    "$PYTHON" "$NORMALIZE" --fixture-root "$fixture" "$raw" >"$normalized"
    mv "$normalized" "$GOLDEN_DIR/$name.findings.json"

    report "$name" "$GOLDEN_DIR/$name.findings.json"
done

# CycloneDX oracle for the primary fixture.
CBOM_FIXTURE="$FIXTURE_DIR/demo_repo"
if [[ -d "$CBOM_FIXTURE" ]]; then
    scan "$CBOM_FIXTURE" cbom "$TMP_DIR/demo_repo.cbom.json"
    "$PYTHON" "$NORMALIZE" --format cbom --fixture-root "$CBOM_FIXTURE" \
        "$TMP_DIR/demo_repo.cbom.json" >"$TMP_DIR/demo_repo.legacy-cbom.json"
    mv "$TMP_DIR/demo_repo.legacy-cbom.json" \
        "$GOLDEN_DIR/demo_repo.legacy-cbom.json"
    printf 'demo_repo: %s CBOM components\n' \
        "$(jq '.components | length' "$GOLDEN_DIR/demo_repo.legacy-cbom.json")"
fi
