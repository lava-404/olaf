# Known limitations and what still needs a Mac / credentials

## Not verified (could not be tested where this was built)
* **Live ATS APIs** (Greenhouse/Lever/Ashby/SmartRecruiters): parsing is based on documented schemas and tested only on hand-authored fixtures. Run `scripts/record-fixtures.sh` and `cargo test -p olaf-discovery --test live -- --ignored`; the curated list may contain dead boards (`scripts/verify-curated.sh`).
* **macOS**: Keychain store, native notifications (clicking one focuses the app; routing to the right screen is best-effort on focus), Metal inference, Tauri window, DMG, signing/notarization, bundled Node, first-run PostgreSQL download under Gatekeeper.
* **Real language models**: quality of tailoring/emails, speed, memory, and the model catalog URLs/sizes.
* **Gmail live**: OAuth against Google, and Google's verification process.
* **Managed Chromium download** (`playwright-core install chromium`) and use of installed Chrome/Edge on macOS (the code paths are covered with a local Chromium only).

## Not implemented
* Automated PostgreSQL major-version upgrade (detected and refused).
* Reply tracking for follow-ups (follow-ups are time-based: 7 days after applying).
* Writing DNA import from Gmail (paste/upload only).
* Salary preference is stored but not used for ranking; SmartRecruiters detail fetch is capped at 400 postings per board per run.
* The `share_profile_data` approval kind exists but no workflow uses it.
* LinkedIn/Indeed and other sources without a public API; multi-step/login-gated ATS flows (Workday etc.) are reported as unsupported.

## Behavioural notes
* The resume parser is heuristic; always review the imported profile. Scanned (image-only) PDFs are not supported (no OCR).
* PDF export uses built-in Latin-1 fonts; other scripts are replaced with `?`. DOCX export handles Unicode.
* The SSRF guard does not resolve DNS names (see SECURITY).
* If the submit confirmation page is not recognized, the application is *not* marked applied; you are asked to verify and can mark it yourself.
* Local models can still produce weak prose; grounding guarantees facts, not style.
