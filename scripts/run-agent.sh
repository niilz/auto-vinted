#!/usr/bin/env bash
set -euo pipefail

# Launch the durable pi-durable Vinted agent (`vinted-agent`).
# Example: ./scripts/run-agent.sh --photo tmp/hose.jpg --photo tmp/etikett.jpg --price 25

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ENTRY="$REPO_ROOT/vinted-agent/dist/cli.js"

if [[ ! -f "$ENTRY" ]]; then
  echo "vinted-agent ist noch nicht gebaut – starte zuerst ./scripts/setup.sh" >&2
  exit 1
fi

exec node "$ENTRY" "$@"
