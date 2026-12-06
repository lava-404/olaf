# olaf

A local-first, open-source desktop agent (macOS, Apple Silicon) that handles the repetitive parts of job hunting:
it discovers roles on public company job boards, ranks them against your profile with an explainable score,
tailors your resume and drafts outreach emails with a **local** language model, prepares application forms in a
browser, and **waits for your approval before anything leaves your machine**.

Tauri 2 · Rust/Tokio · Next.js (static export) · app-managed PostgreSQL 16 · bundled llama.cpp · Playwright sidecar · Gmail API.
No Electron, no cloud AI, no telemetry.

## What it does
| Area | Behaviour |
|---|---|
| Discovery | Greenhouse, Lever, Ashby and SmartRecruiters public APIs. Curated seed list + your own boards + career-page URL detection. Dedup across boards; publication date and discovery date kept separate and never invented. LinkedIn/Indeed are **not** supported (no public APIs; scraping is out of scope). |
| Ranking | Six explainable components (skills 35, title 25, experience 15, location 10, employment 5, recency 10) with per-component evidence. |
| Resume | Import PDF/DOCX/text → heuristic structure → you review and edit the canonical profile. Tailoring may only select, order and lightly rephrase your own bullets; every rewrite is checked against your profile (numbers, technologies, names, URLs). Original preserved; version history; diff; PDF/DOCX export. |
| Writing DNA (optional) | Deterministic style analysis of your own samples (no model). Drives greeting, sign-off and the style brief for emails. Inspect, edit, regenerate, delete. |
| Email | Gmail OAuth (PKCE, narrow `gmail.send` scope). Drafts → approval inbox → send. |
| Applications | Browser automation fills only verified profile data, never guesses eligibility/demographic answers, never touches CAPTCHAs, uploads the tailored resume, then stops for your approval. |
| Safety | Every external action goes through the approvals table; the database itself refuses `applied` without an executed approval and refuses duplicate submissions. |

## Quick start (macOS, Apple Silicon)
```bash
xcode-select --install                 # Command Line Tools (full Xcode is NOT required)
git clone <this repo> olaf && cd olaf
./scripts/setup-macos.sh               # brew: cmake, node, pnpm; rustup; installs JS deps; fetches pinned Node
pnpm dev                               # development build with hot-reloading UI
pnpm build:app                         # release .app + .dmg under target/release/bundle/
```
Details: [docs/BUILD.md](docs/BUILD.md). First launch downloads PostgreSQL once (~30 MB, from GitHub releases of
`theseus-rs/postgresql-binaries`). Local AI models are downloaded **only** when you press Download in Settings.

## Documentation
[ARCHITECTURE](docs/ARCHITECTURE.md) · [DATABASE](docs/DATABASE.md) · [AI](docs/AI.md) · [GMAIL](docs/GMAIL.md) ·
[PRIVACY](docs/PRIVACY.md) · [SECURITY](docs/SECURITY.md) · [TESTING](docs/TESTING.md) · [PERFORMANCE](docs/PERFORMANCE.md) ·
[BUILD](docs/BUILD.md) · [LIMITATIONS](docs/LIMITATIONS.md)

## Honest status
The code builds and its Linux-testable parts are tested against real PostgreSQL, real llama.cpp and real Chromium
(see TESTING). **Nothing has been run on a Mac**, the live ATS APIs and Gmail were not reachable from the build
environment, and no real instruct model was run. Read [LIMITATIONS](docs/LIMITATIONS.md) before relying on it.

![overview](docs/screenshots/overview.png)
