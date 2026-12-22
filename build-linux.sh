#!/usr/bin/env bash
# Build the Linux AppImage  ->  dist/YouTube-Music-Desktop-<version>-x86_64.AppImage
# ./build-linux.sh --debug    ->  ...-<version>-debug-x86_64.AppImage (Debug page)
#
# Builds wherever it's run: on the host, or inside a distrobox/container if
# you enter one first. The AppImage bundles that machine's WebKitGTK and
# GStreamer, and only runs on distros at least as new as it (glibc).
# Missing tools? Run ./install-deps.sh
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"
source ./build-common.sh
parse_debug_flag "${1:-}"

if ! pkg-config --exists webkit2gtk-4.1 2>/dev/null || ! cargo tauri --version >/dev/null 2>&1; then
  fail "Build dependencies missing. Run ./install-deps.sh first."
fi
# linuxdeploy's GStreamer plugin (bundleMediaFramework) stops without it.
command -v patchelf >/dev/null || fail "patchelf is missing (it bundles GStreamer). Run ./install-deps.sh first."

say "Building YouTube Music Desktop $VERSION$DEBUG_SUFFIX for Linux (AppImage)…"
# linuxdeploy ships an old 'strip' that chokes on binaries from current toolchains.
export NO_STRIP=true
# Lets linuxdeploy run without FUSE.
export APPIMAGE_EXTRACT_AND_RUN=1

# linuxdeploy skips libgpg-error, so bundle this machine's copy to match the
# bundled libgcrypt (see Docs.md). Its path differs per distro.
gpg_err=""
for f in /usr/lib/x86_64-linux-gnu/libgpg-error.so.0 /usr/lib64/libgpg-error.so.0 \
         /usr/lib/libgpg-error.so.0 /lib/x86_64-linux-gnu/libgpg-error.so.0; do
  [[ -e "$f" ]] && { gpg_err="$f"; break; }
done
[[ -n "$gpg_err" ]] || fail "libgpg-error.so.0 not found"
appimage_cfg='{"bundle":{"linux":{"appimage":{"files":{"/usr/lib/libgpg-error.so.0":"'"$gpg_err"'"}}}}}'

# In CI (GitHub sets CI=true), show linuxdeploy's own output: without it a
# failed bundle only says "failed to run linuxdeploy".
verbose=()
[[ -n "${CI:-}" ]] && verbose=(--verbose)

(cd src-tauri && cargo tauri build --bundles appimage --config "$appimage_cfg" "${verbose[@]}" "${DEBUG_ARGS[@]}")

mkdir -p dist
src=$(ls -t src-tauri/target/release/bundle/appimage/*.AppImage | head -1)
out="dist/YouTube-Music-Desktop-${VERSION}${DEBUG_SUFFIX}-x86_64.AppImage"
cp -f "$src" "$out"
chmod +x "$out"
glibc=$(ldd --version 2>/dev/null | head -1 | grep -oE '[0-9]+\.[0-9]+$' || true)
say "Done: $out"
[[ -z "$glibc" ]] || say "Runs on distros with glibc $glibc or newer."
