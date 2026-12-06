#!/usr/bin/env bash
# Records REAL responses from the public ATS APIs into crates/discovery/fixtures/recorded/ (needs internet).
# Use these to replace/compare the hand-authored fixtures and to confirm connectors still match vendor schemas.
set -euo pipefail
OUT="$(dirname "$0")/../crates/discovery/fixtures/recorded"; mkdir -p "$OUT"
get() { curl -fsSL --max-time 30 -A "olaf-fixture-recorder" "$2" -o "$OUT/$1.json" && echo "recorded $1 ($(wc -c <"$OUT/$1.json") bytes)" || echo "FAILED  $1 ($2)"; }
get greenhouse-stripe  "https://boards-api.greenhouse.io/v1/boards/stripe/jobs?content=true"
get lever-spotify      "https://api.lever.co/v0/postings/spotify?mode=json&limit=20"
get ashby-ramp         "https://api.ashbyhq.com/posting-api/job-board/ramp?includeCompensation=true"
get smartrecruiters    "https://api.smartrecruiters.com/v1/companies/SmartRecruiters/postings?limit=20"
echo "Now run:  cargo test -p olaf-discovery --test live -- --ignored --nocapture"
