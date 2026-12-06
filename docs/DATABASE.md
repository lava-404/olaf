# Database

PostgreSQL 16, **managed by the app** (`crates/db/src/managed.rs`): downloaded once into `~/Library/Application Support/dev.olaf.app/postgres/install`, data in `.../postgres/data`.

* Loopback only (`listen_addresses=127.0.0.1`), random free port per launch, SCRAM auth, random 256-bit password kept in the macOS Keychain (never on disk elsewhere). Tested: wrong password is rejected rather than silently re-initialised.
* Tuned small: `shared_buffers=32MB`, `max_connections=20`, pool of ≤5 connections with idle timeout, no parallel workers.
* **Migrations**: `crates/db/migrations/*.sql`, embedded and applied at boot (idempotent; tested).
* **Backups**: `pg_dump -Fc` to `.../backups` (daily at launch, keep 5, `0600`); restore with `pg_restore --clean`. Manual backup in Settings. Tested: backup, mutate, restore.
* **Recovery**: a 30 s health loop calls `ensure_running()`, which restarts on the same data dir (WAL crash recovery) and rebuilds the pool. Tested with `kill -9`.
* **Major-version upgrades are NOT automated.** A data dir from a different major version is refused with a clear error (tested). Upgrade path today: restore a dump into a fresh data dir.
* Delete: Settings → "Delete my data" removes personal tables and stored files; public job rows are kept unless you choose "Delete everything".
