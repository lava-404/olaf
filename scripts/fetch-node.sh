#!/usr/bin/env bash
# Downloads the pinned Node.js runtime that olaf bundles for browser automation (Playwright sidecar),
# verifies its SHA-256 against nodejs.org's signed-release checksum list, and places it where Tauri expects it.
set -euo pipefail
NODE_VERSION="${NODE_VERSION:-22.12.0}"
cd "$(dirname "$0")/.."
case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) PLAT=darwin-arm64; TRIPLE=aarch64-apple-darwin ;;
  Darwin-x86_64) PLAT=darwin-x64; TRIPLE=x86_64-apple-darwin ;;
  Linux-x86_64) PLAT=linux-x64; TRIPLE=x86_64-unknown-linux-gnu ;;
  *) echo "unsupported platform"; exit 1 ;;
esac
FILE="node-v${NODE_VERSION}-${PLAT}.tar.gz"; BASE="https://nodejs.org/dist/v${NODE_VERSION}"
TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
curl -fsSL "$BASE/$FILE" -o "$TMP/$FILE"; curl -fsSL "$BASE/SHASUMS256.txt" -o "$TMP/SHASUMS256.txt"
( cd "$TMP" && grep " $FILE\$" SHASUMS256.txt | shasum -a 256 -c - )
tar -xzf "$TMP/$FILE" -C "$TMP"
mkdir -p src-tauri/binaries
cp "$TMP/node-v${NODE_VERSION}-${PLAT}/bin/node" "src-tauri/binaries/node-${TRIPLE}"
chmod +x "src-tauri/binaries/node-${TRIPLE}"
echo "Installed src-tauri/binaries/node-${TRIPLE} (Node ${NODE_VERSION})"
