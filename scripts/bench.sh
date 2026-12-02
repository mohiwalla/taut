#!/usr/bin/env bash
set -euo pipefail

echo "=== Taut v0 Performance Benchmark Harness ==="
echo "Targets: < 200 MB idle RAM | < 100 ms channel switch | < 50 ms local FTS5 search"
echo ""

echo "[1/2] Running taut-core SQLite + FTS5 benchmark test (10,000 messages)..."
cargo test -p taut-core --release bench_fts5_search_and_channel_switch -- --nocapture

echo ""
echo "[2/2] Checking @taut/desktop frontend bundle size..."
pnpm --filter @taut/desktop build
if [ -d "apps/desktop/dist/assets" ]; then
  du -sh apps/desktop/dist/assets/*
fi
