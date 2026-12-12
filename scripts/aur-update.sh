#!/bin/bash
# Refresh both AUR PKGBUILDs from one published GitHub release.
#
#   scripts/aur-update.sh <version>    e.g. scripts/aur-update.sh 0.2.0
#
# The repository name and the package name differ, so every file is addressed
# explicitly:
#   * orion-scan-bin: the x86_64 and aarch64 musl release tarballs
#   * orion-scan:     the tagged source archive
#
# Each file is downloaded, proven to be a readable archive, and hashed. The
# real sha256sums and the new pkgver are written into both PKGBUILDs, then
# .SRCINFO is regenerated with makepkg in each directory. A failed download
# stops the run before a checksum is written.
set -euo pipefail

die() {
  printf 'aur-update: %s\n' "$*" >&2
  exit 1
}

usage() {
  sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'
}

if [ "$#" -ne 1 ]; then
  usage >&2
  exit 2
fi

version=${1#v}
case $version in
  [0-9]*.[0-9]*.[0-9]*) ;;
  *)
    printf 'aur-update: invalid version: %s (expected a release like 0.2.0)\n' "$1" >&2
    exit 2
    ;;
esac
case $version in
  *[!0-9A-Za-z._]*) die "version contains characters not allowed in pkgver: $version" ;;
esac

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
aur_dir="$repo_root/packaging/aur"
bin_dir="$aur_dir/orion-scan-bin"
src_dir="$aur_dir/orion-scan"
repo="profm0r14rty/orion"
release="https://github.com/$repo/releases/download/v$version"

for dir in "$bin_dir" "$src_dir"; do
  [ -f "$dir/PKGBUILD" ] || die "missing $dir/PKGBUILD"
done
command -v curl >/dev/null 2>&1 || die "curl is required"
command -v makepkg >/dev/null 2>&1 || die "makepkg is required"
command -v bsdtar >/dev/null 2>&1 || die "bsdtar is required"

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT

fetch() {
  local url=$1 out=$2
  printf 'downloading %s\n' "$url" >&2
  curl --fail --location --silent --show-error \
    --proto '=https' --retry 3 --connect-timeout 30 \
    --output "$out" "$url" ||
    die "download failed: $url"
  [ -s "$out" ] || die "download is empty: $url"
  bsdtar -tf "$out" >/dev/null 2>&1 || die "download is not an archive: $url"
}

fetch "$release/orion-scan-x86_64-unknown-linux-musl.tar.xz" "$work/x86_64.tar.xz"
fetch "$release/orion-scan-aarch64-unknown-linux-musl.tar.xz" "$work/aarch64.tar.xz"
fetch "https://github.com/$repo/archive/refs/tags/v$version.tar.gz" "$work/source.tar.gz"

sum() {
  sha256sum -- "$1" | cut -d' ' -f1
}

sum_x86=$(sum "$work/x86_64.tar.xz")
sum_arm=$(sum "$work/aarch64.tar.xz")
sum_src=$(sum "$work/source.tar.gz")

write_field() {
  local file=$1 field=$2 value=$3
  grep -q "^$field=" "$file" || die "$file has no $field= line"
  sed -i -E "s|^$field=.*|$field=$value|" "$file"
}

bin_pkgbuild="$bin_dir/PKGBUILD"
src_pkgbuild="$src_dir/PKGBUILD"

write_field "$bin_pkgbuild" pkgver "$version"
write_field "$bin_pkgbuild" sha256sums_x86_64 "('$sum_x86')"
write_field "$bin_pkgbuild" sha256sums_aarch64 "('$sum_arm')"

write_field "$src_pkgbuild" pkgver "$version"
write_field "$src_pkgbuild" sha256sums "('$sum_src')"

grep -qxF "sha256sums_x86_64=('$sum_x86')" "$bin_pkgbuild" ||
  die "failed to write x86_64 checksum into $bin_pkgbuild"
grep -qxF "sha256sums_aarch64=('$sum_arm')" "$bin_pkgbuild" ||
  die "failed to write aarch64 checksum into $bin_pkgbuild"
grep -qxF "sha256sums=('$sum_src')" "$src_pkgbuild" ||
  die "failed to write source checksum into $src_pkgbuild"

regenerate_srcinfo() {
  local dir=$1
  if ! (cd "$dir" && makepkg --printsrcinfo >.SRCINFO.tmp); then
    rm -f "$dir/.SRCINFO.tmp"
    die "makepkg --printsrcinfo failed in $dir"
  fi
  mv "$dir/.SRCINFO.tmp" "$dir/.SRCINFO"
}

regenerate_srcinfo "$bin_dir"
regenerate_srcinfo "$src_dir"

printf 'pkgver=%s\n' "$version"
printf 'orion-scan-bin x86_64  %s\n' "$sum_x86"
printf 'orion-scan-bin aarch64 %s\n' "$sum_arm"
printf 'orion-scan source      %s\n' "$sum_src"
printf 'wrote %s\n' "$bin_dir/.SRCINFO"
printf 'wrote %s\n' "$src_dir/.SRCINFO"
