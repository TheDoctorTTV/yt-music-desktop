#!/usr/bin/env bash
# Build entry point. Everything is built against the system this runs on
# (your host, a distrobox, or any container you set up yourself).
set -euo pipefail
project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
usage() {
  printf '%s\n' \
    'Usage: ./build.sh [arch|appimage|all]' \
    '  arch      Build the native Arch package (needs makepkg).' \
    '  appimage  Build an AppImage against this system.' \
    '  all       Build both.' \
    'With no argument: arch on Arch-based systems, appimage everywhere else.'
}
if (( $# > 1 )); then
  usage >&2
  exit 2
fi
default=appimage
command -v makepkg >/dev/null 2>&1 && default=arch
case "${1:-$default}" in
  arch) exec "$project_root/scripts/build_arch.sh" ;;
  appimage) exec "$project_root/scripts/build_linux.sh" ;;
  all)
    "$project_root/scripts/build_arch.sh"
    "$project_root/scripts/build_linux.sh"
    ;;
  -h|--help) usage ;;
  *) usage >&2; exit 2 ;;
esac
