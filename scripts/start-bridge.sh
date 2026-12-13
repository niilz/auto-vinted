#!/usr/bin/env bash
set -euo pipefail

# Start the local Firefox DOM bridge for any garment (no static --plan needed).
# Override bind address via BRIDGE_ADDR (default: [::]:4720 for devcontainer port-forwarding).

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="$REPO_ROOT/vinted-draft/target/debug/vinted-draft"
ADDR="${BRIDGE_ADDR:-[::]:4720}"
OUT_DIR="$REPO_ROOT/tmp/vinted-dom"

if [[ ! -x "$BIN" ]]; then
  echo "vinted-draft binary fehlt – starte zuerst ./scripts/setup.sh" >&2
  exit 1
fi

mkdir -p "$OUT_DIR"
exec "$BIN" bridge --addr "$ADDR" --out-dir "$OUT_DIR" "$@"
