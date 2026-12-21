#!/usr/bin/env bash
set -euo pipefail

# Shared by CI and local development. No Vinted account, photos or API keys needed.
cd "$(dirname "${BASH_SOURCE[0]}")/.."
mkdir -p tmp
export TMPDIR="$PWD/tmp"
# Fail fast if photos, transcripts, tokens, or .env files are ever tracked in git.
if tracked="$(git ls-files -- \
  ':(icase)*.jpg' ':(icase)*.jpeg' ':(icase)*.png' ':(icase)*.webp' ':(icase)*.heic' \
  ':(icase)*.sqlite' ':(icase)*.sqlite-wal' ':(icase)*.sqlite-shm' ':(icase)*.token' \
  ':(icase).env' ':(icase).env.*' ':(icase)*/.env' ':(icase)*/.env.*' \
  ':(icase,exclude).env.example' ':(icase,exclude)*/.env.example')" && [ -n "$tracked" ]; then
  echo "ERROR: sensitive or binary artifact tracked in git:" >&2
  echo "$tracked" >&2
  exit 1
fi

if command -v shellcheck >/dev/null 2>&1; then
  shellcheck scripts/*.sh
elif [ "${CI:-}" = "true" ]; then
  echo "ERROR: shellcheck is required in CI" >&2
  exit 1
else
  echo "WARN: shellcheck not installed; skipping shell script lint" >&2
fi
node --test scripts/*.test.mjs
node scripts/check-markdown-links.mjs
(
  cd vinted-draft
  cargo fmt --check
  cargo clippy --locked --all-targets -- -D warnings
  # The userscript integration test launches this binary on a random loopback port.
  cargo build --locked
  cargo test --locked -j 1
  cargo test --locked -j 1 --example listing_benchmark
  cargo test --locked -j 1 --example form_recorder
)
npm --prefix vinted-agent run format:check
npm --prefix vinted-agent test
./vinted-agent/node_modules/.bin/tsc -p vinted-bridge/tsconfig.json
node --test vinted-bridge/*.test.js
