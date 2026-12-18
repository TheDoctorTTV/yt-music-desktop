#!/usr/bin/env bash
# Development run: builds only what changed, then starts a debug build (the
# Debug page and full logging, Cargo feature debug-page). The log also goes
# to /tmp/ytmd-local.log.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")/src-tauri"

log_file="${YTMD_LOG_FILE:-/tmp/ytmd-local.log}"
printf 'Starting local debug build. Live log: %s\n' "$log_file"
cargo run --features debug-page -- "$@" 2>&1 | tee "$log_file"
