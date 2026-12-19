#!/usr/bin/env bash
set -euo pipefail

# Start the local Firefox DOM bridge for any garment (no static --plan needed).
# Docker must publish only on host loopback: 127.0.0.1:4720:4720.

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="$REPO_ROOT/vinted-draft/target/debug/vinted-draft"
OUT_DIR="$REPO_ROOT/tmp/vinted-dom"

if [[ ! -x "$BIN" ]]; then
  echo "vinted-draft binary fehlt – starte zuerst ./scripts/setup.sh" >&2
  exit 1
fi

mkdir -p "$OUT_DIR"
# Load the same project-local .env as the agent, regardless of the caller's cwd.
cd "$REPO_ROOT/vinted-draft"
# Let Rust select the listener unless the caller overrides it.
if [[ -n "${BRIDGE_ADDR:-}" ]]; then
  set -- --addr "$BRIDGE_ADDR" "$@"
fi
exec "$BIN" bridge --out-dir "$OUT_DIR" "$@"
