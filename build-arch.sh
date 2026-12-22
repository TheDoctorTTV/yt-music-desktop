#!/usr/bin/env bash
# Build the native Arch package  ->  dist/yt-music-desktop-<version>-1-x86_64.pkg.tar.zst
#
# Packages the current checkout, including uncommitted edits, with
# packaging/arch/PKGBUILD. It links against the system's WebKitGTK instead of
# bundling it. Needs makepkg (Arch or an Arch distrobox/container).
# Missing tools? Run ./install-deps.sh
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"
source ./build-common.sh
root=$PWD

command -v makepkg >/dev/null || fail "makepkg not found: run this on Arch, or in an Arch distrobox/container."
(( EUID != 0 )) || fail "makepkg refuses to run as root. Run this as a normal user."

# pacman versions can't contain '-': 2.0.0-beta1 becomes 2.0.0beta1. Not
# 2.0.0_beta1: pacman sorts that after 2.0.0, so betas would never update to it.
pkgver=${VERSION//-/}
say "Building YouTube Music Desktop $VERSION for Arch (pkgver $pkgver)…"

work="$root/dist/arch-work"
rm -rf "$work"
mkdir -p "$work" "$root/dist"
archive="$work/yt-music-desktop-source.tar.gz"
# Explicit inputs keep build output, browser profiles and .git out.
files=(src-tauri/Cargo.toml src-tauri/build.rs src-tauri/tauri.conf.json src-tauri/src
       src-tauri/js src-tauri/ui src-tauri/capabilities src-tauri/icons icons
       packaging/net.thedoctorttv.ytmusicdesktop.desktop)
[[ -f src-tauri/Cargo.lock ]] && files+=(src-tauri/Cargo.lock)
tar -czf "$archive" --transform='s,^,yt-music-desktop/,' "${files[@]}"
checksum=$(sha256sum "$archive" | cut -d' ' -f1)
sed -e "s/^pkgver=.*/pkgver=$pkgver/" -e "s/^sha256sums=.*/sha256sums=('$checksum')/" \
  packaging/arch/PKGBUILD > "$work/PKGBUILD"

# Reuse the normal Rust build folder, so rebuilds (and CI caches) are fast.
export YTMD_CARGO_TARGET_DIR="$root/src-tauri/target"
(cd "$work" && PKGDEST="$root/dist" SRCDEST="$work" BUILDDIR="$work" \
  makepkg --force --cleanbuild --nocheck)
rm -rf "$work"

say "Done: $(ls -t dist/yt-music-desktop-*.pkg.tar.zst | head -1)"
say "Install with: sudo pacman -U $(ls -t dist/yt-music-desktop-*.pkg.tar.zst | head -1)"
