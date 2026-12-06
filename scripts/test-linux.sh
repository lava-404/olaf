#!/usr/bin/env bash
# Runs the Linux-capable test suites. PostgreSQL refuses to run as root, so DB/engine tests run as an unprivileged user.
#   Needs: Rust, Node 20+, a built sidecar (cd sidecar && npm ci), and a test Chromium:  export OLAF_TEST_CHROMIUM=$(node sidecar/tools/get-test-chromium.mjs)
#   Optional: python3 scripts/make_tiny_gguf.py /tmp/models/tiny-random.gguf  (for the real llama.cpp tests in crates/ai)
set -euo pipefail
cd "$(dirname "$0")/.."
export OLAF_TEST_CHROMIUM="${OLAF_TEST_CHROMIUM:-$(node sidecar/tools/get-test-chromium.mjs)}"
export OLAF_TEST_PG_CACHE="${OLAF_TEST_PG_CACHE:-/tmp/olaf-pg-cache}"
mkdir -p "$OLAF_TEST_PG_CACHE"
echo "== unit & fixture tests (core, ranking, discovery, docs, mail, platform, ai)";
cargo test -p olaf-ranking -p olaf-discovery -p olaf-docs -p olaf-mail -p olaf-platform -p olaf-ai
echo "== real-Chromium automation tests"; cargo test -p olaf-automation -- --test-threads=1
echo "== real-PostgreSQL tests (db, engine)"
if [ "$(id -u)" = "0" ]; then
  id olaf-test >/dev/null 2>&1 || useradd -m olaf-test; chown -R olaf-test "$OLAF_TEST_PG_CACHE"; chmod -R a+rX "$(pwd)" /tmp 2>/dev/null || true
  for t in olaf-db:db_integration olaf-engine:e2e; do
    BIN=$(cargo test -p "${t%%:*}" --test "${t##*:}" --no-run --message-format=json 2>/dev/null | python3 -c "import sys,json; [print(m['executable']) for m in map(json.loads, sys.stdin) if m.get('executable') and m.get('target',{}).get('name')=='${t##*:}']" | tail -1)
    cp "$BIN" /tmp/olaf-test-bin && chmod 755 /tmp/olaf-test-bin
    su olaf-test -c "OLAF_TEST_CHROMIUM=$OLAF_TEST_CHROMIUM OLAF_TEST_PG_CACHE=$OLAF_TEST_PG_CACHE /tmp/olaf-test-bin --test-threads=1"
  done
else
  cargo test -p olaf-db -p olaf-engine -- --test-threads=1
fi
echo "== frontend"; ( cd app && pnpm install --frozen-lockfile >/dev/null && pnpm typecheck && pnpm build >/dev/null && echo "typecheck + static export OK" )
echo "ALL LINUX SUITES PASSED. Live ATS tests (need internet):  cargo test -p olaf-discovery --test live -- --ignored"
