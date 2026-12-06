#!/usr/bin/env bash
# Checks every board in the curated list against its live endpoint and prints the ones that fail (needs internet).
set -euo pipefail
python3 - <<'PY'
import json, subprocess, pathlib
root = pathlib.Path(__file__ if "__file__" in globals() else ".").resolve()
data = json.loads(pathlib.Path("crates/discovery/data/curated_companies.json").read_text())
url = {"greenhouse": "https://boards-api.greenhouse.io/v1/boards/{t}/jobs", "lever": "https://api.lever.co/v0/postings/{t}?mode=json&limit=1",
       "ashby": "https://api.ashbyhq.com/posting-api/job-board/{t}", "smartrecruiters": "https://api.smartrecruiters.com/v1/companies/{t}/postings?limit=1"}
bad = 0
for c in data:
    code = subprocess.run(["curl", "-s", "-o", "/dev/null", "-m", "20", "-w", "%{http_code}", url[c["ats"]].format(t=c["token"])], capture_output=True, text=True).stdout
    ok = code == "200"; bad += (not ok)
    print(("ok   " if ok else "FAIL ") + f'{c["name"]:<18} {c["ats"]:<16} {c["token"]:<20} HTTP {code}')
print(f"{bad} failing board(s). Remove them from crates/discovery/data/curated_companies.json."); raise SystemExit(1 if bad else 0)
PY
