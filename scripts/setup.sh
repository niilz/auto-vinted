#!/usr/bin/env bash
set -euo pipefail

# Deterministic setup after a fresh clone or devcontainer rebuild:
# builds the Rust core (`vinted-draft`) and installs/compiles `vinted-agent`
# (`@earendil-works/pi-durable`) from its locked `package-lock.json`.

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

echo "==> 1/2 Building Rust core (vinted-draft)..."
(
  cd "$REPO_ROOT/vinted-draft"
  if cargo build --offline --locked 2>/dev/null; then
    echo "    Built offline from Cargo cache."
  else
    cargo build --locked
  fi
)

echo "==> 2/2 Installing & building vinted-agent (pi-durable)..."
(
  cd "$REPO_ROOT/vinted-agent"
  npm ci --no-audit --no-fund
  npm run build
)

echo "==> Checking local credentials..."
if [[ ! -f "$REPO_ROOT/vinted-draft/.env" ]]; then
  echo "  ! Hinweis: vinted-draft/.env fehlt (kopiere .env.example und trage TYPESAFE_API_KEY ein)."
fi
if [[ ! -f "$HOME/.pi/agent/auth.json" ]]; then
  echo "  ! Hinweis: ~/.pi/agent/auth.json fehlt (einmalig 'pi' starten und per OAuth einloggen)."
fi

echo "==> Setup complete. Start with:"
echo "    ./scripts/start-bridge.sh"
echo "    ./scripts/run-agent.sh --photo tmp/<foto.jpg> --price 18"
