#!/usr/bin/env bash
set -euo pipefail

# Separate from offline tests: these checks need fresh registry and advisory data.
cd "$(dirname "${BASH_SOURCE[0]}")/.."
npm --prefix vinted-agent audit
(
  cd vinted-draft
  cargo audit --deny warnings
  cargo deny check advisories bans licenses sources
)
