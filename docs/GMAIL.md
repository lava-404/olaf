# Gmail integration and release requirements

Implementation (`crates/mail`): OAuth 2.0 authorization-code flow with PKCE (S256), random `state`, loopback redirect on `127.0.0.1:<random>`; refresh tokens kept in the OS secret store; automatic refresh and one retry on 401; `invalid_grant` clears tokens and asks to reconnect; Disconnect revokes at Google and deletes local tokens. MIME is built with header-injection checks, RFC 2047 subjects and base64 bodies/attachments.

Scopes: default `openid email https://www.googleapis.com/auth/gmail.send`. Reading replies would need `gmail.metadata` (`Scopes::with_reply_tracking`), which I understand to be a **restricted** scope; **no UI/workflow uses it**.

## Shared OAuth client (your decision) — what remains before public release
1. Create a Google Cloud project, configure the OAuth consent screen (external), create a **Desktop app** client.
2. Build with `OLAF_GOOGLE_CLIENT_ID` (and `OLAF_GOOGLE_CLIENT_SECRET`, not confidential for desktop clients) set; without them the Connect button is disabled.
3. In *Testing* mode Google limits the app to listed test users and expires refresh tokens after 7 days. For general use, submit for **OAuth verification**: homepage, privacy policy (docs/PRIVACY.md is a starting point), scope justification, demo video.
4. As far as I know `gmail.send` is a *sensitive* (not restricted) scope, so no third-party security assessment — **verify against Google's current scope table**; restricted scopes (anything that reads mail) require an annual assessment.
5. Until verified, users see an "unverified app" warning. This integration must not be described as production-ready before approval.

## Testing status
All Gmail tests use a local mock of Google's endpoints (token endpoint, send API). **No live Gmail test has been run.** Manual live test: set the two env vars, `pnpm dev`, Email & Outreach → Connect Gmail with a test account, send yourself a draft through Approvals.
