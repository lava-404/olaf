//! Measures the managed-PostgreSQL lifecycle on THIS machine (honest numbers for docs/PERFORMANCE.md).
//! Run as a non-root user:  cargo run -p olaf-db --example bench_start --release
use olaf_core::secrets::MemorySecretStore;
use olaf_db::{migrate, AppPaths, ManagedPostgres};
use std::sync::Arc;
use std::time::Instant;

fn rss_of_postgres_kib() -> u64 {
    let out = std::process::Command::new("sh").args(["-c", "ps -eo rss,comm | awk '$2 ~ /postgres/ {s+=$1} END {print s+0}'"]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().parse().unwrap_or(0)
}

#[tokio::main]
async fn main() {
    let root = std::env::temp_dir().join(format!("olaf-bench-{}", std::process::id()));
    let mut paths = AppPaths::new(&root);
    paths.install_override = Some(std::env::var("OLAF_TEST_PG_CACHE").unwrap_or_else(|_| "/tmp/olaf-pg-cache".into()).into());
    let secrets = Arc::new(MemorySecretStore::default());
    let t = Instant::now();
    let pg = ManagedPostgres::start(paths.clone(), secrets.clone()).await.unwrap();
    println!("cold start (initdb + start + create db, binaries cached): {:?}", t.elapsed());
    let t = Instant::now(); migrate(&pg.pool().await).await.unwrap(); println!("migrations: {:?}", t.elapsed());
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    println!("idle PostgreSQL RSS (all processes, summed; includes shared memory counted per process): {} MiB", rss_of_postgres_kib() / 1024);
    pg.stop().await.unwrap(); drop(pg);
    let t = Instant::now();
    let pg = ManagedPostgres::start(paths.clone(), secrets).await.unwrap();
    println!("warm start (existing data dir): {:?}", t.elapsed());
    let t = Instant::now(); let d = pg.backup(1).await.unwrap(); println!("backup of empty schema: {:?} ({} KiB)", t.elapsed(), std::fs::metadata(d).unwrap().len() / 1024);
    let sz: i64 = olaf_db::repo::database_size(&pg.pool().await).await.unwrap(); println!("database size after migrations: {} KiB", sz / 1024);
    pg.stop().await.unwrap();
    let _ = std::fs::remove_dir_all(root);
}
