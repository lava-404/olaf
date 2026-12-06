# Performance

Only numbers actually measured are listed. Method and machine are stated; nothing else is claimed.

## Measured (Linux sandbox: 1 vCPU, 4 GB RAM; `cargo run -p olaf-db --example bench_start`)
| Metric | Result |
|---|---|
| PostgreSQL cold start (initdb + start + create DB, binaries already downloaded) | 5.6 s |
| PostgreSQL warm start (existing data dir) | 144 ms |
| Migrations | 178 ms |
| Idle PostgreSQL RSS (sum of all its processes; over-counts shared memory) | ~86 MiB |
| Database size after migrations | 8.3 MB |
| Backup of the empty schema | 67 ms, 32 KiB |
| Static UI bundle (`app/out`) | ~1.2 MB |
| Automation cancel (kill Node + Chromium group) | ~128 ms (3 runs) |
| Engine e2e suite wall time (6 tests incl. two real browser submissions) | ~27 s |

## NOT measured (requires a Mac and the packaged app)
Idle and active RAM of the full app, CPU during discovery, startup time to a usable window, installer size, and CPU/RAM/tokens-per-second of any real model. The tiny test model (0.5 MB) says nothing about these. Measure with Activity Monitor, `/usr/bin/time -l`, and the in-app Diagnostics line (Settings → Your data) after downloading a model; please record results here.

## Design choices that bound resource use
No background polling (scheduler only wakes every 60 s and does nothing unless an interval is configured); model loaded lazily and unloaded on idle; browser started per task; paginated queries (≤200 rows); connection pool ≤5; discovery limited to 3 concurrent boards with per-host spacing; per-run cap on AI-prepared jobs.
