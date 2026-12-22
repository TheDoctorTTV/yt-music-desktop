#!/usr/bin/env bash
# Check for, and install, everything the build-*.sh scripts need, with
# pacman, dnf or apt. Run it wherever you build: your host, a distrobox, or
# your own container. Safe to re-run: anything already present is skipped.
#
# Usage:  ./install-deps.sh [linux] [windows]    (no arguments = linux)
#   linux    WebKitGTK, GStreamer and the Tauri CLI: for ./build-linux.sh,
#            ./build-arch.sh and development builds.
#   windows  clang/lld/llvm, the Windows Rust target and cargo-xwin: for
#            ./build-windows.sh.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"
source ./build-common.sh

platforms=("$@")
((${#platforms[@]})) || platforms=(linux)

(( EUID != 0 )) || fail "Run this as your normal user; it asks for sudo when it installs packages."

# Package names for one "need" on one distro family.
# Needs not listed here (clang, lld, llvm) have the same name everywhere.
pkgs_for() {
  case "$1:$2" in
    arch:linux-libs)   echo "base-devel curl wget file patchelf openssl webkit2gtk-4.1 librsvg xdotool gst-plugins-base gst-plugins-good gst-plugins-bad gst-libav" ;;
    debian:linux-libs) echo "build-essential pkg-config curl wget file patchelf libssl-dev libwebkit2gtk-4.1-dev librsvg2-dev libxdo-dev gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-libav" ;;
    fedora:linux-libs) echo "gcc gcc-c++ make pkgconf-pkg-config curl wget file patchelf openssl-devel webkit2gtk4.1-devel librsvg2-devel libxdo-devel gstreamer1-plugins-base gstreamer1-plugins-good gstreamer1-plugins-bad-free gstreamer1-plugin-libav" ;;
    *)                 echo "$2" ;;
  esac
}

# pkg_install <need>...  ->  installs those needs with this distro's package manager.
pkg_install() {
  local fam pkgs=() n
  fam=$(distro_family)
  for n in "$@"; do
    # shellcheck disable=SC2207  # package lists are plain space-separated words
    pkgs+=($(pkgs_for "${fam/unknown/arch}" "$n"))
  done
  say "Installing: ${pkgs[*]}"
  case "$fam" in
    arch)   sudo pacman -S --needed "${pkgs[@]}" ;;
    debian) sudo apt-get update && sudo apt-get install "${pkgs[@]}" ;;
    fedora) sudo dnf install "${pkgs[@]}" ;;
    *)      fail "Unknown distro. Install these with your package manager (Arch names; see https://v2.tauri.app/start/prerequisites/): ${pkgs[*]}" ;;
  esac
}

# ================================================================ every platform
command -v cargo >/dev/null || fail "Rust is not installed. Get it from https://rustup.rs, then re-run."

setup_linux() {
  say "Checking Linux build dependencies…"
  # GStreamer's plugins play the audio and video inside WebKitGTK; patchelf
  # is what linuxdeploy's GStreamer plugin uses to bundle them in the AppImage.
  if ! pkg-config --exists webkit2gtk-4.1 2>/dev/null || ! command -v gst-inspect-1.0 >/dev/null \
     || ! gst-inspect-1.0 matroskademux >/dev/null 2>&1 || ! command -v patchelf >/dev/null; then
    pkg_install linux-libs
  fi
  if ! cargo tauri --version >/dev/null 2>&1; then
    say "Installing the Tauri CLI…"
    cargo install tauri-cli --version "^2" --locked
  fi
}

setup_windows() {
  say "Checking Windows build dependencies…"
  local missing=()
  command -v clang    >/dev/null || missing+=(clang)
  command -v lld-link >/dev/null || missing+=(lld)
  command -v llvm-rc  >/dev/null || missing+=(llvm)
  ((${#missing[@]} == 0)) || pkg_install "${missing[@]}"

  if command -v rustup >/dev/null; then
    rustup target list --installed | grep -qx x86_64-pc-windows-msvc \
      || { say "Adding Rust target x86_64-pc-windows-msvc…"; rustup target add x86_64-pc-windows-msvc; }
  else
    fail "The Windows build needs rustup (https://rustup.rs) to add the x86_64-pc-windows-msvc target."
  fi
  if ! cargo xwin --version >/dev/null 2>&1; then
    say "Installing cargo-xwin…"
    cargo install --locked cargo-xwin
  fi
  if ! cargo tauri --version >/dev/null 2>&1; then
    say "Installing the Tauri CLI…"
    cargo install tauri-cli --version "^2" --locked
  fi
}

for p in "${platforms[@]}"; do
  case "$p" in
    linux|windows) "setup_$p" ;;
    *) fail "Unknown platform '$p'. Use: linux, windows" ;;
  esac
done
say "All set. Build with ./build-linux.sh, ./build-arch.sh, ./build-windows.sh or ./build-all.sh"
