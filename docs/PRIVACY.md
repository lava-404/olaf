# Privacy model

olaf is local-first: your profile, resumes, writing samples, drafts, applications and the database live on your Mac. No telemetry, no analytics, no crash reporting, no automatic uploads. The UI makes no network requests of its own (verified: 0 external requests across all screens).

## Exactly what leaves the machine
| When | To | What |
|---|---|---|
| First launch only | GitHub releases (`theseus-rs/postgresql-binaries`) | An HTTPS download of PostgreSQL binaries. No personal data. |
| Job search (manual or on your schedule) | Greenhouse / Lever / Ashby / SmartRecruiters public APIs, and a careers URL you paste | The board token in the URL path; the HTTP User-Agent `olaf/<version>`. No profile data. |
| You press Download (model) | The model host (Hugging Face URLs in the catalog) | A GET for the file. No personal data. |
| You press Download Chromium | Playwright's CDN | A GET for the browser. No personal data. |
| You connect Gmail | Google | The sign-in flow in your browser. olaf never sees your password. |
| You approve an email | Gmail API | That message, its recipient and the resume PDF you approved. |
| You prepare/approve an application | The application site you chose, in a browser | The form fields shown in the approval and the resume PDF. |

Resumes, writing samples, prompts and model output are processed on-device by llama.cpp and are never sent to any AI provider.

## Controls
Export all data (JSON) · delete personal data (rows **and** stored files) · delete everything · delete uploaded documents · delete writing samples + profile · disconnect Gmail (revokes at Google, deletes tokens) · back up / restore the database.
Secrets: PostgreSQL password and Gmail tokens are in the macOS Keychain. Logs never contain resume text, email bodies or tokens (audit records hold ids and event names only).
Stored files (uploads, exports, backups) are created `0600`. The database is not encrypted at rest beyond macOS FileVault; enable FileVault for disk-level protection.
