# Testing

Results below are from the final run of this commit on the Linux build sandbox (1 vCPU, 4 GB RAM, no access to ATS/Google/Hugging Face/Playwright CDN hosts). `./scripts/test-linux.sh` reproduces everything except the macOS and live rows.

| Suite | Kind | Result | What it exercises |
|---|---|---|---|
| `olaf-db` (2) | **Integration, real PostgreSQL 16** (app-managed, downloaded) | pass | first-run init, migrations (idempotent), loopback+SCRAM, restart persistence, `pg_dump`/restore, `kill -9` crash recovery, wrong-password refusal, wrong-major refusal, concurrency; repos: upsert, published-vs-discovered dates, cross-source dedup, close-missing, pagination, SQL-injection-safe search, approval state machine, "applied needs executed approval", duplicate-submission index, export/delete |
| `olaf-engine` (6) | **End-to-end**: real PostgreSQL + real Chromium; ATS and Gmail **mocked** | pass | full workflow (3 boards incl. one failing, dedup, ranking, shortlist, tailoring fallback, drafts, notifications, idempotent re-run), pause/resume/cancel, application flow (user answers → review → approve → exactly one real form POST with uploaded PDF → applied → duplicate blocked → reject releases browser), restart-resilient submit, email flow (recipient/approval/Gmail-not-connected failure/send once with attachment/disconnect), Writing DNA effect, export + delete |
| `olaf-automation` (7) | **Integration, real Chromium** via Playwright on local test pages | pass | on-demand start, detection (labels, required, options), honeypot/hidden skipped, autofill from profile, hidden file-input upload, eligibility/EEO/free-text left unanswered, HTML5 validation respected, approval gating (and sidecar-side refusal), single submit, CAPTCHA/login/unsupported handled, non-http URLs refused, cancel ≈128 ms with no orphan processes, Chromium download requires consent |
| `olaf-ai` (15) | **Real llama.cpp** on a tiny random-weight GGUF + scripted-backend unit tests + local-HTTP download tests | pass | lazy load/unload, grammar-constrained JSON, determinism, corrupt/truncated/missing model, over-long prompt, timeout, garbage model output cannot leak ungrounded content; grounding (numbers, tech, names, URLs, IDs), retries and fallbacks, injection fencing, Writing DNA changes prompt/greeting/sign-off, resumable verified downloads |
| `olaf-discovery` (11 + 4 ignored) | **Fixture** (hand-authored) over real local HTTP; SSRF/URL unit tests | pass | parsing, normalization, Lever pagination, SmartRecruiters list+detail, 429/5xx retry, typed errors, schema drift reported, token validation, ATS detection |
| `olaf-discovery --test live` (4) | **Live** public APIs | **not run** (hosts unreachable from sandbox) | structural invariants per vendor — run on a networked machine |
| `olaf-docs` (6) | Real file round-trips | pass | heuristic parse, DOCX/PDF export then re-extract, pagination, bad inputs, diff |
| `olaf-mail` (7) | **Mocked** Google endpoints, real OAuth/MIME code | pass | PKCE, forged `state` ignored, denial, timeout, refresh, revoke/clear, 401-retry, MIME/attachment/RFC 2047, header-injection rejection. **Not a live Gmail test.** |
| `olaf-ranking` (8) | Unit | pass | weights, evidence, hard filters, experience/years, recency, skill ambiguity |
| `olaf-platform` (3) | Unit (Linux fallback) | pass | secret-store round trip, 0600 file, RSS. **Keychain code compiles only on macOS** — CI runs it there |
| UI | Build + browser | pass | `tsc --noEmit`, `next build` static export, all 9 routes render in Chromium with 0 console errors and 0 external requests |
| Tauri shell | `cargo check` (with and without llama) | pass | type/borrow check only — **never linked or launched** |

## Not covered by any automated test
Live ATS and Gmail, macOS-specific code, real-model output quality, performance on a Mac, the Tauri window, DMG/notarization. Procedures: LIMITATIONS.md, GMAIL.md, BUILD.md.

## Notes on reliability of the tests themselves
* The PostgreSQL/engine tests must run as a non-root user (Postgres refuses root); `scripts/test-linux.sh` handles this.
* One automation test originally allowed only 10 s for Chromium's first cold launch and failed once under load; the wait is now 40 s (the cancel itself takes ~128 ms).
* `olaf-ai` real-model tests need `OLAF_TEST_GGUF` (default `/tmp/models/tiny-random.gguf`, created by `scripts/make_tiny_gguf.py`); set `OLAF_SKIP_LLAMA=1` to skip.
