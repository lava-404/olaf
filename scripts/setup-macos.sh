#!/usr/bin/env bash
# One-time developer setup for macOS (Apple Silicon). Needs: Xcode Command Line Tools (not full Xcode) and Homebrew.
set -euo pipefail
xcode-select -p >/dev/null 2>&1 || { echo "Install the Command Line Tools first:  xcode-select --install"; exit 1; }
command -v brew >/dev/null || { echo "Install Homebrew first: https://brew.sh"; exit 1; }
brew install cmake node@22 pnpm || true                  # cmake builds the bundled llama.cpp
command -v rustup >/dev/null || { curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y; source "$HOME/.cargo/env"; }
rustup target add aarch64-apple-darwin
( cd "$(dirname "$0")/../sidecar" && npm ci --no-audit --no-fund )
( cd "$(dirname "$0")/../app" && pnpm install --frozen-lockfile )
( cd "$(dirname "$0")/.." && pnpm install --frozen-lockfile && ./scripts/fetch-node.sh )
echo "Setup complete. Next: pnpm dev   (development)   or   pnpm build:app   (release .app + .dmg)"
