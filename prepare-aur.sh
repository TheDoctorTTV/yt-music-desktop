#!/usr/bin/env bash
# Prepare release-source AUR metadata after the matching GitHub tag is public.
#   -> dist/aur/PKGBUILD and dist/aur/.SRCINFO
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"
source ./build-common.sh

[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+ ]] || fail "Cannot read the version from src-tauri/Cargo.toml."
command -v makepkg >/dev/null || fail "makepkg not found: run this on Arch."
pkgver=${VERSION//-/_}
output=dist/aur
mkdir -p "$output"
archive="$output/yt-music-desktop-$VERSION.tar.gz"
say "Fetching published source tag v$VERSION…"
if ! curl --fail --location --retry 2 \
  "https://github.com/TheDoctorTTV/yt-music-desktop/archive/refs/tags/v$VERSION.tar.gz" -o "$archive.tmp"; then
  rm -f "$archive.tmp"
  fail "Push the release commit and tag v$VERSION to GitHub first. No AUR metadata was generated."
fi
mv "$archive.tmp" "$archive"
checksum=$(sha256sum "$archive" | cut -d' ' -f1)
sed -e "s/@PKGVER@/$pkgver/g" -e "s/@TAG@/$VERSION/g" -e "s/@SHA256@/$checksum/g" \
  packaging/aur/PKGBUILD.in > "$output/PKGBUILD"
(cd "$output" && makepkg --printsrcinfo > .SRCINFO)
say "Prepared $output/PKGBUILD and $output/.SRCINFO"
say "Only submit PKGBUILD and .SRCINFO to AUR; not the archive or built packages."
