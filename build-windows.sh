#!/usr/bin/env bash
# Cross-build the Windows app from Linux  ->  dist/YouTube-Music-Desktop-<version>.exe
# A single portable exe: no installer. It uses the WebView2 runtime that ships
# with Windows 10/11.
# Missing tools? Run ./install-deps.sh windows
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"
source ./build-common.sh

TARGET=x86_64-pc-windows-msvc

say "Building YouTube Music Desktop $VERSION for Windows…"
# cargo-xwin downloads the MSVC CRT + Windows SDK headers on first use (license accepted here).
export XWIN_ACCEPT_LICENSE=1
(cd src-tauri && cargo tauri build --runner cargo-xwin --target "$TARGET" --no-bundle)

mkdir -p dist
out="dist/YouTube-Music-Desktop-${VERSION}.exe"
cp -f "src-tauri/target/$TARGET/release/youtube-music-desktop.exe" "$out"
say "Done: $out"
