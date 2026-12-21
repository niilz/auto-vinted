#!/usr/bin/env bash
set -euo pipefail

# Single-command launcher for AUTO-VINTED // STUDIO + supervised Rust bridge
# sharing port 4720 (compatible with single-port devcontainer setups like aidev.fish).

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RUST_BIN="$REPO_ROOT/vinted-draft/target/debug/vinted-draft"
ENTRY="$REPO_ROOT/vinted-agent/dist/ui-server.js"
TSC_BIN="$REPO_ROOT/vinted-agent/node_modules/.bin/tsc"

if [[ ! -x "$RUST_BIN" || ! -x "$TSC_BIN" ]]; then
  echo "Baue fehlende Abhängigkeiten über ./scripts/setup.sh …" >&2
  "$REPO_ROOT/scripts/setup.sh"
elif [[ ! -f "$ENTRY" ]] || [[ -n "$(find "$REPO_ROOT/vinted-agent/src" -maxdepth 1 -name '*.ts' -newer "$ENTRY" -print -quit)" ]]; then
  (
    cd "$REPO_ROOT/vinted-agent"
    ./node_modules/.bin/tsc
  )
fi

exec node "$ENTRY" "$@"
