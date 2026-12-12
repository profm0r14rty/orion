#!/usr/bin/env bash
# Record every README terminal GIF and dashboard screenshot from the freshly
# built release binary, then verify the documentation.
set -euo pipefail

usage() {
  cat <<'EOF'
usage: bash scripts/record-media.sh [--only tour|tui|screens]

  tour     record docs/media/orion-tour.gif
  tui      record docs/media/orion-tui.gif
  screens  record docs/media/orion-dashboard-{dark,light}.png
EOF
}

only=""
while (($# > 0)); do
  case "$1" in
    --only)
      if (($# < 2)); then
        printf 'error: --only needs tour, tui or screens\n' >&2
        usage >&2
        exit 2
      fi
      only=$2
      shift 2
      ;;
    --only=*)
      only=${1#*=}
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      printf 'error: unknown argument: %s\n' "$1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

case "$only" in
  ""|tour|tui|screens) ;;
  *)
    printf 'error: --only must be tour, tui or screens, not %s\n' "$only" >&2
    usage >&2
    exit 2
    ;;
esac

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$root"

missing=0
require() {
  local program=$1
  local hint=$2
  if ! command -v "$program" >/dev/null 2>&1; then
    printf 'missing %s: %s\n' "$program" "$hint" >&2
    missing=1
  fi
}

require vhs "cargo install vhs (or pacman -S vhs / brew install vhs)"
require ttyd "pacman -S ttyd (or apt install ttyd / brew install ttyd)"
require ffmpeg "pacman -S ffmpeg (or apt install ffmpeg / brew install ffmpeg)"
require cargo "install Rust from https://rustup.rs"

if ((missing)); then
  exit 1
fi

printf 'building target/release/orion\n'
cargo build --release -p orion-scan

printf 'checking target/release/orion\n'
target/release/orion --version

selected=()
outputs=()
if [[ -z $only || $only == tour ]]; then
  selected+=(docs/media/tour.tape)
  outputs+=(docs/media/orion-tour.gif)
fi
if [[ -z $only || $only == tui ]]; then
  selected+=(docs/media/tui.tape)
  outputs+=(docs/media/orion-tui.gif)
fi
if [[ -z $only || $only == screens ]]; then
  selected+=(docs/media/screens.tape)
  outputs+=(docs/media/orion-dashboard-dark.png)
  outputs+=(docs/media/orion-dashboard-light.png)
fi

for tape in "${selected[@]}"; do
  printf 'recording %s\n' "$tape"
  vhs "$tape"
done

# The screenshots tape needs a GIF output, but that recording is not shipped.
rm -f docs/media/_screens.gif

if command -v gifsicle >/dev/null 2>&1; then
  for output in "${outputs[@]}"; do
    if [[ $output == *.gif && -f $output ]]; then
      printf 'optimising %s\n' "$output"
      gifsicle -O3 --lossy=80 --batch "$output"
    fi
  done
else
  printf 'gifsicle not found; skipping GIF optimisation (install gifsicle)\n'
fi

printf '\nrecorded files:\n'
for output in "${outputs[@]}"; do
  if [[ -f $output ]]; then
    printf '  %-42s %s bytes\n' "$output" "$(wc -c < "$output")"
  else
    printf '  %-42s missing\n' "$output"
  fi
done

printf '\nchecking documentation\n'
cargo xtask docs-check
