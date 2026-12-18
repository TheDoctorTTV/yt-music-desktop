#!/usr/bin/env bash
# Build everything this machine can: the AppImage, the Arch package (only
# where makepkg exists) and the Windows .exe -> dist/
# Stops at the first build that fails.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"

./build-linux.sh
if command -v makepkg >/dev/null; then
  ./build-arch.sh
else
  printf '\033[1;35m==>\033[0m Skipping the Arch package: makepkg not found.\n'
fi
./build-windows.sh

printf '\033[1;35m==>\033[0m All builds done. Output is in dist/\n'
