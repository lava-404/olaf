# Building on macOS (Apple Silicon)

Prerequisites: Xcode **Command Line Tools** (`xcode-select --install`; full Xcode not needed), Homebrew. `./scripts/setup-macos.sh` installs cmake, Node 22, pnpm, Rust (+ `aarch64-apple-darwin`), JS dependencies and the pinned Node runtime that is bundled for browser automation (`scripts/fetch-node.sh` verifies its SHA-256).

```bash
pnpm dev            # tauri dev --features metal (UI hot reload; first Rust build compiles llama.cpp, ~10+ min)
pnpm build:app      # release build: target/release/bundle/macos/olaf.app and bundle/dmg/*.dmg
pnpm build:app:lite # no llama.cpp (fast build; AI features fall back to model-free paths)
```
Gmail: export `OLAF_GOOGLE_CLIENT_ID` / `OLAF_GOOGLE_CLIENT_SECRET` before building (see GMAIL.md).

## Signing and notarization
Needs a paid Apple Developer account (not needed for local development; an unsigned local build runs after right-click → Open). With the secrets below, `.github/workflows/release.yml` signs and notarizes via Tauri's built-in support: `APPLE_CERTIFICATE` (base64 .p12), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_APP_SPECIFIC_PASSWORD`, `APPLE_TEAM_ID`. Locally: export the same variables and run `pnpm build:app`. Entitlements are in `src-tauri/entitlements.plist`.
The downloaded PostgreSQL binaries are not part of the app bundle (so they are not covered by its notarization); if Gatekeeper blocks them, see LIMITATIONS.

## Distribution
Tag `vX.Y.Z` → the release workflow uploads a draft GitHub Release with the DMG.

## Linux development/testing
`./scripts/test-linux.sh` (see TESTING.md). The desktop app itself targets macOS only.
