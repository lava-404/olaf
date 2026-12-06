# Architecture

```
Next.js static UI ──invoke──▶ Tauri shell (src-tauri) ──▶ olaf-engine ─┬─ olaf-discovery  (ATS connectors, detection)
   (app/, no server)           boot, commands, notifications            ├─ olaf-ranking    (explainable scoring)
                                                                         ├─ olaf-ai         (llama.cpp, grounding, email, DNA)
                                                                         ├─ olaf-docs       (PDF/DOCX in/out, parser, diff)
                                                                         ├─ olaf-mail       (Gmail OAuth + API)
                                                                         ├─ olaf-automation (Node/Playwright sidecar)
                                                                         ├─ olaf-db         (managed PostgreSQL, migrations, repos)
                                                                         └─ olaf-platform / olaf-core
```
* **Static export**: `next build` emits plain files (`output: "export"`); Tauri serves them. No Node server at runtime.
* **Commands only**: the UI can reach Rust only via the commands in `src-tauri/src/commands.rs`; capabilities allow IPC, file dialogs, notifications and opening the Google sign-in URL. No filesystem/shell permission is exposed to the UI. CSP forbids remote scripts, styles, fonts and connections.
* **Boot** (`src-tauri/src/lib.rs`): app data dir → secret store (Keychain) → managed PostgreSQL → migrations → orphan-task cleanup → daily backup → engine → scheduler. Commands wait for boot; the UI shows a splash with progress.
* **Workflow** (`engine/workflow.rs`): fetch boards (3 at a time) → upsert/dedupe → rank → shortlist → prepare resumes+drafts for the top N (default 5). Pause/resume/cancel act at checkpoints. It never submits or sends.
* **Approval gate** (`engine/approvals.rs`, `db/repo.rs`): `approvals` rows move `pending → approved → executed|failed`, each transition atomic in SQL. `execute()` refuses anything not `approved`. `applications.status='applied'` requires an executed submit approval (checked in SQL), and a partial unique index blocks two submitted applications with the same company/title/location key.
* **Untrusted content**: job text is length-limited, fenced as data in prompts, scanned for injection phrases (reported, never obeyed), the model has no tools, and its output is schema- and grounding-validated before use.
* **Lifecycles**: PostgreSQL started at boot and stopped on exit; model loaded on first AI task, unloaded after idle; Node/Chromium started per form task and killed (process group) on cancel/finish.

Technology decisions and the conflicts they resolved are in the project history; notable ones: Playwright has no Rust binding so it runs as a Node sidecar (bundled Node, checksum-verified fetch); llama.cpp is linked via `llama-cpp-2` (cmake build) with Metal on macOS; PostgreSQL binaries are downloaded on first run because bundling them would complicate notarization.
