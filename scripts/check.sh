#!/usr/bin/env bash
set -euo pipefail

# Shared by CI and local development. No Vinted account, photos or API keys needed.
cd "$(dirname "${BASH_SOURCE[0]}")/.."
mkdir -p tmp
export TMPDIR="$PWD/tmp"
shellcheck scripts/*.sh
(
  cd vinted-draft
  cargo fmt --check
  cargo clippy --locked --all-targets -- -D warnings
  # The userscript integration test launches this binary on a random loopback port.
  cargo build --locked
  cargo test --locked
)
npm --prefix vinted-agent run format:check
npm --prefix vinted-agent test
node --test vinted-bridge/*.test.js
