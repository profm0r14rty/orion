#!/bin/bash
# Refresh the committed commit-graph artifacts from the PUBLIC history and
# stage only the generated files. This is the post-push refresh: it follows the
# public tip that the push just moved.
#
# To repair a stale card before pushing, use scripts/graph-sync.sh instead: it
# reads the local history, commits the refreshed card and never pushes.
#
# The generator fetches the public repository into a bare cache, reads the
# public branch, prints the public commit it stamped, writes the five media
# artifacts and updates the README permalinks. Because the card counts the
# refresh commit that will carry it, the staged count is one more than the
# commit count at the stamped as-of commit.
#
# Exit status 10 means "the artifacts were regenerated and staged": that is a
# success here, and the next step is to commit them. Any other non-zero status
# is a failure and stages nothing. Exit 0 means the card is already current.
#
# This script stages the files, prints the staged summary, and stops. It never
# commits and never pushes: the human reviews the staged change and writes the
# commit message. `scripts/publish.sh` does the whole cycle in one step and is
# the usual way to publish; this script is the manual fallback.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

xtask_cmd=(cargo xtask)
if [ -n "${ORION_XTASK:-}" ]; then
  # One executable path, never a command line: paths may contain spaces.
  xtask_cmd=("$ORION_XTASK")
fi

status=0
output="$("${xtask_cmd[@]}" commit-graph --auto --source public 2>&1)" || status=$?
printf '%s\n' "$output"

case "$status" in
  0)
    echo ""
    echo "The committed card already describes the public tip; nothing was staged."
    exit 0
    ;;
  10)
    echo ""
    echo "The refresh regenerated the artifacts and staged them (exit 10)."
    ;;
  *)
    echo "error: the generator failed (exit $status); nothing was staged." >&2
    echo "Fix the failure above, then run scripts/refresh-commit-graph.sh again." >&2
    exit "$status"
    ;;
esac

public_sha=$(sed -n 's/^  "as_of_sha": "\([0-9a-f]\{40\}\)",$/\1/p' docs/media/commit-graph.json)
if [ -z "$public_sha" ]; then
  echo "error: docs/media/commit-graph.json carries no as_of_sha" >&2
  exit 1
fi

cache="target/commit-graph-source.git"
as_of_count=$(git -C "$cache" rev-list --count "$public_sha")
card_count=$(sed -n 's/^[[:space:]]*"commits": \([0-9][0-9]*\),$/\1/p' docs/media/commit-graph.json | head -n 1)
public_ref=$(git -C "$cache" for-each-ref --format='%(refname:short)' --points-at "$public_sha" refs/heads | head -n 1)
echo ""
echo "Public history used:"
echo "  commit:  $public_sha"
echo "  commits: $as_of_count reachable from that commit"
echo "  ref:     ${public_ref:-<none; the commit is not the tip of a branch>}"
echo "  card:    $card_count commits, counting the refresh commit that will carry it"

# Stage exactly the generated artifacts and the README permalink it rewrites.
git add -- docs/media/commit-graph.json docs/media/commit-graph.svg docs/media/commit-graph-narrow.svg docs/media/commit-graph-compact.svg docs/media/commit-graph-compact-narrow.svg README.md

echo ""
echo "Staged commit-graph artifacts:"
git diff --stat --cached -- docs/media/commit-graph.json docs/media/commit-graph.svg docs/media/commit-graph-narrow.svg docs/media/commit-graph-compact.svg docs/media/commit-graph-compact-narrow.svg README.md

echo ""
echo "Review the staged change above, then commit it with:"
echo "  git commit -m 'docs: refresh commit graph'"
echo ""
echo "Then commit it and push, or run scripts/publish.sh to do the checks,"
echo "the push, the refresh and the convergence check in one command."
exit 10
