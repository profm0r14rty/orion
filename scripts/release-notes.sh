#!/usr/bin/env bash
# Print the release notes for one version from docs/CHANGELOG.md.
#
#   scripts/release-notes.sh <version>
#
# Reads docs/CHANGELOG.md, which follows the Keep a Changelog layout, and
# prints the body of the section whose heading is `## <version>` or
# `## [<version>]`, optionally followed by a date, up to the next level-2
# heading. Leading and trailing blank lines inside the body are dropped.
#
# The word `unreleased` selects the Unreleased section and is matched
# case-insensitively, so it works with `## [Unreleased]` as well. A version
# that is not present is an error. Unknown arguments and a missing changelog
# are reported on stderr.
#
# Only the release notes go to stdout, so the output can be piped straight
# into a release body.
#
# Exit codes: 0 success, 2 usage error or version not found, 3 the changelog
# cannot be read, 4 awk failed.
set -euo pipefail

usage() {
  printf 'usage: %s <version>\n' "${0##*/}"
}

die() {
  local status="$1"
  shift
  printf 'release-notes: error: %s\n' "$*" >&2
  exit "$status"
}

if (($# != 1)); then
  usage >&2
  exit 2
fi

version="$1"
if [[ -z "$version" ]]; then
  die 2 "empty version; pass a version or 'unreleased'"
fi

script_dir=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
repo_root=$(CDPATH='' cd -- "$script_dir/.." && pwd -P)
changelog="$repo_root/docs/CHANGELOG.md"

if [[ ! -f "$changelog" ]]; then
  die 3 "changelog not found at $changelog"
fi
if [[ ! -r "$changelog" ]]; then
  die 3 "changelog is not readable at $changelog"
fi

# awk walks the file once. Heading titles are compared literally, so dots in a
# version are never treated as regular-expression wildcards. The body is
# buffered so a missing version writes nothing to stdout, and blank lines at
# both ends are trimmed.
notes=$(
  RELEASE_NOTES_VERSION="$version" awk '
    function trim_blanks(    i, last) {
      last = body_count
      while (last > 0 && body[last] ~ /^[[:space:]]*$/) {
        last--
      }
      for (i = 1; i <= last; i++) {
        print body[i]
      }
    }

    function heading_title(line,    rest, stop) {
      rest = line
      sub(/^##[[:space:]]+/, "", rest)
      sub(/[[:space:]]+$/, "", rest)
      if (rest ~ /^\[/) {
        stop = index(rest, "]")
        if (stop <= 1) {
          return ""
        }
        return substr(rest, 2, stop - 2)
      }
      stop = match(rest, /[[:space:]]/)
      if (stop > 0) {
        return substr(rest, 1, stop - 1)
      }
      return rest
    }

    BEGIN {
      want = ENVIRON["RELEASE_NOTES_VERSION"]
      want_lower = tolower(want)
      found = 0
      in_section = 0
      body_count = 0
    }

    /^##[[:space:]]/ {
      if (in_section) {
        in_section = 0
        trim_blanks()
        exit 0
      }
      title = heading_title($0)
      if (title == want || (want_lower == "unreleased" && tolower(title) == "unreleased")) {
        found = 1
        in_section = 1
      }
      next
    }

    {
      if (in_section) {
        if (body_count == 0 && $0 ~ /^[[:space:]]*$/) {
          next
        }
        body[++body_count] = $0
      }
    }

    END {
      if (in_section) {
        in_section = 0
        trim_blanks()
      }
      if (!found) {
        exit 1
      }
    }
  ' "$changelog"
) || {
  status=$?
  if [[ "$status" -eq 1 ]]; then
    die 2 "version '$version' not found in ${changelog#"$repo_root"/}"
  fi
  die 4 "awk failed while reading ${changelog#"$repo_root"/} (exit $status)"
}

if [[ -n "$notes" ]]; then
  printf '%s\n' "$notes"
fi
