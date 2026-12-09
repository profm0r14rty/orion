#!/bin/bash
# Opt-in developer setup: install git hooks that check, or publish, the commit
# graph. Nothing is installed unless this script is run.
#
#   scripts/install-hooks.sh               install the pre-push check and the
#                                          pre-commit config guard
#   scripts/install-hooks.sh --autopublish install those hooks and a post-commit
#                                          hook that runs scripts/publish.sh
#   scripts/install-hooks.sh --remove      remove the hooks this script installed
#
# The pre-push hook runs `cargo xtask commit-graph --check`. It fails only when
# the committed graph is inconsistent (it does not reproduce from the public
# history, or a card disagrees with the document) and merely warns when the
# graph is simply behind HEAD. It never fetches: a checkout that lacks the
# public as-of commit reproduces from the local bare cache, and when neither has
# it the history checks are skipped with a printed reason.
#
# The pre-commit hook runs only when the staged paths include
# docs/readme-config.toml or docs/media/commit-graph.json. It then runs
# `cargo xtask commit-graph --check-config` against the working tree and fails
# when the card was generated from a different configuration, so a stale card
# cannot be committed on its own. It reads no git history, never touches the
# network, and skips with a note when cargo is missing.
#
# The post-commit hook runs scripts/publish.sh after every commit. That is a
# real side effect, not a preview: each publish with new work adds one small
# graph-refresh commit to the public history. It is off by default because most
# work is better published in batches. Its failure cannot undo the commit; it
# writes a warning and a log instead.
#
# None of these hooks amends, rewrites or creates commits on its own, and the
# pre-push hook never pushes anything.
set -euo pipefail

usage() {
  sed -n '2,32p' "$0" | sed 's/^# \{0,1\}//'
}

mode="check"
case "${1:-}" in
  "")
    mode="check"
    ;;
  --autopublish)
    mode="autopublish"
    ;;
  --remove)
    mode="remove"
    ;;
  --help | -h)
    usage
    exit 0
    ;;
  *)
    echo "error: unknown argument: $1" >&2
    echo "usage: $0 [--autopublish | --remove | --help]" >&2
    exit 2
    ;;
esac

cd "$(git rev-parse --show-toplevel)"

hooks_dir="$(git rev-parse --git-path hooks)"
mkdir -p "$hooks_dir"
pre_push="$hooks_dir/pre-push"
pre_commit="$hooks_dir/pre-commit"
post_commit="$hooks_dir/post-commit"
marker="# Installed by scripts/install-hooks.sh."

remove_if_ours() {
  local path="$1"
  if [ ! -e "$path" ]; then
    echo "  absent: $path"
    return
  fi
  if grep -qF "$marker" "$path"; then
    rm -f "$path"
    echo "  removed: $path"
  else
    echo "  left untouched (not installed by this script): $path"
  fi
}

if [ "$mode" = "remove" ]; then
  echo "Removing the hooks installed by this script:"
  remove_if_ours "$pre_push"
  remove_if_ours "$pre_commit"
  remove_if_ours "$post_commit"
  echo ""
  echo "Done. Commit-graph hooks are no longer installed."
  exit 0
fi

cat >"$pre_push" <<'HOOK'
#!/bin/bash
# Installed by scripts/install-hooks.sh.
#
# Warns when the committed commit-graph artifacts are behind HEAD and fails only
# when they are inconsistent. Never rewrites history and never blocks a push for
# staleness.
set -uo pipefail

if ! command -v cargo >/dev/null 2>&1; then
  echo "pre-push: cargo not found on PATH; skipping the commit-graph check" >&2
  exit 0
fi

if cargo xtask commit-graph --check; then
  exit 0
else
  status=$?
fi

echo "pre-push: the commit-graph check failed (exit $status)." >&2
echo "pre-push: this is a consistency failure, not mere staleness." >&2
echo "pre-push: fix it with scripts/graph-sync.sh, then push again." >&2
echo "pre-push: override with 'git push --no-verify' if you are sure." >&2
exit "$status"
HOOK
chmod +x "$pre_push"
echo "Installed the pre-push consistency check at:"
echo "  $pre_push"

cat >"$pre_commit" <<'HOOK'
#!/bin/bash
# Installed by scripts/install-hooks.sh.
#
# Guards a commit that stages the commit-graph configuration or document. It
# fails when the card was generated from a different configuration, so a stale
# card cannot be committed on its own. It reads the working tree only and never
# touches the network.
set -uo pipefail

repo_root="$(git rev-parse --show-toplevel)" || exit 0
cd "$repo_root" || exit 0

staged="$(git diff --cached --name-only)" || exit 0
if ! printf '%s\n' "$staged" | grep -qxF -e docs/readme-config.toml -e docs/media/commit-graph.json; then
  exit 0
fi

if ! command -v cargo >/dev/null 2>&1; then
  echo "pre-commit: cargo not found on PATH; skipping the commit-graph config check" >&2
  exit 0
fi

if cargo xtask commit-graph --check-config; then
  exit 0
fi

echo "pre-commit: the staged commit-graph configuration or card is stale." >&2
echo "pre-commit: fix it with scripts/graph-sync.sh, then commit again." >&2
echo "pre-commit: or run: cargo xtask commit-graph --auto --source local" >&2
echo "pre-commit: then: git add docs/readme-config.toml" >&2
echo "pre-commit: and commit the staged files." >&2
echo "pre-commit: override with 'git commit --no-verify' if you are sure." >&2
exit 1
HOOK
chmod +x "$pre_commit"
echo "Installed the pre-commit config guard at:"
echo "  $pre_commit"

if [ "$mode" = "autopublish" ]; then
  cat >"$post_commit" <<'HOOK'
#!/bin/bash
# Installed by scripts/install-hooks.sh.
#
# Publishes after every commit. A guard stops the refresh commit created by
# scripts/publish.sh from starting another publish. A failure cannot undo the
# commit, so it prints a warning and appends the full output to a log.
set -uo pipefail

repo_root="$(git rev-parse --show-toplevel)" || exit 0

if [ "${ORION_AUTOPUBLISH_RUNNING:-}" = "$repo_root" ]; then
  exit 0
fi

cd "$repo_root" || exit 0
mkdir -p target

log_file="target/autopublish.log"
{
  printf '\n== %s post-commit autopublish (%s)\n' \
    "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$(git rev-parse --short HEAD)"
} >>"$log_file"

scripts/publish.sh >>"$log_file" 2>&1
status=$?
if [ "$status" -ne 0 ]; then
  echo "post-commit: autopublish failed (exit $status); the commit exists." >&2
  echo "post-commit: full output is in $log_file" >&2
  echo "post-commit: publish later with scripts/publish.sh" >&2
  echo "post-commit: remove this hook with scripts/install-hooks.sh --remove" >&2
fi
exit 0
HOOK
  chmod +x "$post_commit"
  echo "Installed the post-commit autopublish hook at:"
  echo "  $post_commit"
fi

echo ""
echo "The pre-push hook, on every push:"
echo "  1. runs: cargo xtask commit-graph --check"
echo "  2. reproduces the card from this checkout or the public-history cache"
echo "  3. warns (does not fail) when the committed graph is behind HEAD"
echo "  4. fails only when the committed graph is inconsistent"
echo ""
echo "The pre-commit hook, on a commit that stages docs/readme-config.toml or"
echo "docs/media/commit-graph.json:"
echo "  1. runs: cargo xtask commit-graph --check-config"
echo "  2. reads the working tree and the configuration; no git history, no network"
echo "  3. fails when the staged card was generated from a different configuration"
echo "  4. skips with a note when cargo is missing"
echo ""
if [ "$mode" = "autopublish" ]; then
  echo "The post-commit hook, on every commit:"
  echo "  1. runs: scripts/publish.sh"
  echo "  2. pushes, refreshes the card and checks the result"
  echo "  3. adds one graph-refresh commit whenever there is new work"
  echo "  4. warns in the terminal and logs to target/autopublish.log on failure"
  echo ""
  echo "Autopublish publishes after every single commit. That is slower and"
  echo "noisier than publishing in batches; if you usually push several commits"
  echo "at once, keep this hook off and run scripts/publish.sh yourself."
  echo ""
fi
echo "It never fetches in the pre-push hook and never fails offline: a missing"
echo "as-of commit skips the history checks with a printed reason."
echo "Remove these hooks with: $0 --remove"
