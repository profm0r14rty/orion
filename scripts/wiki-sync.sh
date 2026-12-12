#!/bin/bash
# Publish target/wiki to the GitHub wiki in one command.
#
#   scripts/wiki-sync.sh                 check, generate, sync and push
#   scripts/wiki-sync.sh --dry-run       print every step and run nothing
#   scripts/wiki-sync.sh [CLONE_DIR]     use another wiki checkout
#
# The steps are, in order:
#   1. cargo xtask gen-wiki --check validates every wiki source page
#   2. cargo xtask gen-wiki expands the pages into target/wiki
#   3. clone the wiki when CLONE_DIR (default target/wiki-repo) is missing,
#      otherwise update it with git pull --ff-only
#   4. copy every generated .md page and delete .md pages no longer generated
#   5. commit "Sync wiki from <short sha> on <branch>" when the pages changed,
#      then push to the wiki's default branch without forcing
#
# Relative paths are from the repository root. The dry run changes nothing,
# including no network access. The wiki is never force-pushed.
set -euo pipefail

usage() {
  sed -n '2,18p' "$0" | sed 's/^# \{0,1\}//'
}

wiki_url="https://github.com/profm0r14rty/orion.wiki.git"
dry_run=0
clone_arg=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --dry-run)
      dry_run=1
      ;;
    --help | -h)
      usage
      exit 0
      ;;
    --*)
      echo "error: unknown argument: $1" >&2
      echo "usage: $0 [--dry-run] [CLONE_DIR]" >&2
      exit 2
      ;;
    *)
      if [ -n "$clone_arg" ]; then
        echo "error: too many arguments" >&2
        echo "usage: $0 [--dry-run] [CLONE_DIR]" >&2
        exit 2
      fi
      clone_arg="$1"
      ;;
  esac
  shift
done

script_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(realpath -m -- "$script_dir/..")
wiki_source_dir=$(realpath -m -- "$repo_root/target/wiki")
if [ -n "$clone_arg" ]; then
  case "$clone_arg" in
    /*)
      clone_dir="$clone_arg"
      ;;
    *)
      clone_dir="$repo_root/$clone_arg"
      ;;
  esac
else
  clone_dir="$repo_root/target/wiki-repo"
fi
clone_dir=$(realpath -m -- "$clone_dir")

if [ "$clone_dir" = "$repo_root" ] || [ "$clone_dir" = "$wiki_source_dir" ]; then
  printf 'error: CLONE_DIR must not be the repository root or %s\n' "$wiki_source_dir" >&2
  exit 2
fi
case "$repo_root/" in
  "$clone_dir"/*)
    printf 'error: CLONE_DIR must not contain the source repository: %s\n' "$clone_dir" >&2
    exit 2
    ;;
esac

cd "$repo_root"

step() {
  printf '\n[%s]\n' "$*"
}

print_command() {
  printf '+'
  printf ' %q' "$@"
  printf '\n'
}

run() {
  print_command "$@"
  if [ "$dry_run" -eq 1 ]; then
    return 0
  fi
  "$@"
}

short_sha=$(git -C "$repo_root" rev-parse --short HEAD)
source_branch=$(git -C "$repo_root" symbolic-ref --quiet --short HEAD || printf 'HEAD')
commit_message="Sync wiki from $short_sha on $source_branch"

mode=""
if [ "$dry_run" -eq 1 ]; then
  mode=" (dry run)"
fi
printf 'wiki-sync%s: repository %s\n' "$mode" "$repo_root"
printf 'wiki checkout: %s\n' "$clone_dir"

step "1/5 Check the wiki sources"
run cargo xtask gen-wiki --check

step "2/5 Generate the wiki pages"
run cargo xtask gen-wiki

step "3/5 Clone or update the wiki checkout"
if [ "$dry_run" -eq 1 ]; then
  printf '  clone when %s is missing, otherwise update it:\n' "$clone_dir"
  print_command git clone "$wiki_url" "$clone_dir"
  print_command git -C "$clone_dir" pull --ff-only
elif [ -d "$clone_dir/.git" ]; then
  print_command git -C "$clone_dir" pull --ff-only
  git -C "$clone_dir" pull --ff-only
elif [ -e "$clone_dir" ]; then
  printf 'error: %s exists but is not a git clone\n' "$clone_dir" >&2
  exit 2
else
  print_command git clone "$wiki_url" "$clone_dir"
  git clone "$wiki_url" "$clone_dir"
fi

step "4/5 Copy generated pages"
if [ "$dry_run" -eq 1 ]; then
  printf '  copy every %s/*.md into %s\n' "$wiki_source_dir" "$clone_dir"
  printf '  delete .md pages in %s that are no longer generated\n' "$clone_dir"
else
  if [ ! -d "$wiki_source_dir" ]; then
    printf 'error: the generator did not create %s\n' "$wiki_source_dir" >&2
    exit 3
  fi
  shopt -s nullglob
  generated_pages=("$wiki_source_dir"/*.md)
  if [ "${#generated_pages[@]}" -eq 0 ]; then
    printf 'error: %s contains no .md pages; refusing to empty the wiki\n' "$wiki_source_dir" >&2
    exit 3
  fi
  for page in "${generated_pages[@]}"; do
    cp -- "$page" "$clone_dir/${page##*/}"
  done
  existing_pages=("$clone_dir"/*.md)
  removed=0
  for page in "${existing_pages[@]}"; do
    name=${page##*/}
    if [ ! -f "$wiki_source_dir/$name" ]; then
      rm -- "$page"
      removed=$((removed + 1))
    fi
  done
  shopt -u nullglob
  printf '  copied %s page(s); removed %s stale page(s)\n' \
    "${#generated_pages[@]}" "$removed"
fi

step "5/5 Commit and push"
if [ "$dry_run" -eq 1 ]; then
  print_command git -C "$clone_dir" add -A -- '*.md'
  printf '  commit only when the staged .md files changed:\n'
  print_command git -C "$clone_dir" commit -m "$commit_message" -- '*.md'
  printf '  read the default branch, then push without force:\n'
  print_command git -C "$clone_dir" ls-remote --symref origin HEAD
  print_command git -C "$clone_dir" push origin 'HEAD:refs/heads/<default branch>'
  printf '\nDry run complete; nothing was changed.\n'
  exit 0
fi

git -C "$clone_dir" add -A -- '*.md'
if git -C "$clone_dir" diff --cached --quiet -- '*.md'; then
  printf '  no page changes; nothing to commit\n'
else
  print_command git -C "$clone_dir" commit -m "$commit_message" -- '*.md'
  git -C "$clone_dir" commit -m "$commit_message" -- '*.md'
fi

default_branch=$(git -C "$clone_dir" ls-remote --symref origin HEAD | awk '
  $1 == "ref:" && $2 ~ /^refs\/heads\// { sub("^refs/heads/", "", $2); print $2; exit }
')
if [ -z "$default_branch" ]; then
  printf 'error: cannot read the wiki default branch from origin HEAD\n' >&2
  exit 3
fi

print_command git -C "$clone_dir" push origin "HEAD:refs/heads/$default_branch"
git -C "$clone_dir" push origin "HEAD:refs/heads/$default_branch"
printf '\nWiki synced to origin/%s.\n' "$default_branch"
