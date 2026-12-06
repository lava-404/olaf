# Security notes

* **Approval gate** enforced in SQL + engine; see ARCHITECTURE. Tested: unapproved submit/send impossible, approvals decide once and execute once, no manual route to `applied` except "I applied myself" (which is not an automated action).
* **Prompt injection**: job descriptions are data. Fenced, length-limited, delimiter-spoof stripped, injection phrases flagged; the model has no tools; outputs are validated; only Rust code can enqueue an action. Tested with a compromised-model output trying to leak an email address.
* **Automation**: honeypot/off-screen fields skipped, no CAPTCHA/login handling (hands control to you), non-http(s) URLs refused, submit requires a single-use token minted only from an approved approval, cancel kills the whole process group. Dialogs are dismissed; downloads and service workers are disabled in the automation context.
* **SSRF guard** on user-supplied career URLs rejects non-http(s), localhost/`.local`/`.internal` and private/loopback/link-local IP literals. *Hostnames that resolve to private addresses are not checked* (limitation).
* **Input validation**: board tokens restricted to `[A-Za-z0-9._-]`; model filenames validated; email headers reject CR/LF; recipient addresses validated; all SQL uses bind parameters (tested with an injection string).
* **Tauri**: minimal capabilities, strict CSP, no remote content, no shell/fs plugin exposed to the UI. Hardened runtime with the minimum entitlements needed for the PostgreSQL/Node child processes.
* **Secrets in git**: none. `.gitignore` excludes `.env*`, keys, models, dumps, secret stores. The shared Google client id/secret are injected at build time.
* Report vulnerabilities privately to the maintainer; do not file public issues for them.
