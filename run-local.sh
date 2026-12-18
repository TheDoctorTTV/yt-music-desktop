#!/usr/bin/env bash
# Development run: builds only what changed, then starts the app with --debug.
# The log also goes to /tmp/ytmd-local.log. Other arguments (like --menubar)
# are passed to the app.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")/src-tauri"

log_file="${YTMD_LOG_FILE:-/tmp/ytmd-local.log}"
printf 'Starting local app. Live log: %s\n' "$log_file"
cargo run -- --debug "$@" 2>&1 | tee "$log_file"
