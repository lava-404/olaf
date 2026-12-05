//! Application-managed PostgreSQL: download-on-first-run binaries, private data dir,
//! loopback-only listener, random password held in the SecretStore, backup/restore,
//! health checks and crash recovery.

use jobpilot_core::secrets::SecretStore;
use jobpilot_core::{Error, Result};
use postgresql_embedded::{PostgreSQL, Settings, VersionReq};
use sqlx::postgres::{PgConnectOptions, PgPool, PgPoolOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;
use tracing::{info, warn};

/// Pinned PostgreSQL major version. Changing it triggers the dump/restore upgrade path.
pub const PG_MAJOR: u32 = 16;
pub const DB_NAME: &str = "jobpilot";
const SECRET_KEY: &str = "postgres.password";

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub root: PathBuf,
    /// Share one PostgreSQL binary install across several data roots (used by tests).
    pub install_override: Option<PathBuf>,
}

impl AppPaths {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), install_override: None }
    }
    pub fn pg_install(&self) -> PathBuf { self.install_override.clone().unwrap_or_else(|| self.root.join("postgres").join("install")) }
    pub fn pg_data(&self) -> PathBuf { self.root.join("postgres").join("data") }
    pub fn pg_password_file(&self) -> PathBuf { self.root.join("postgres").join(".pgpass-init") }
    pub fn backups(&self) -> PathBuf { self.root.join("backups") }
    pub fn documents(&self) -> PathBuf { self.root.join("documents") }
    pub fn models(&self) -> PathBuf { self.root.join("models") }
    pub fn logs(&self) -> PathBuf { self.root.join("logs") }
}

fn db_err(e: impl std::fmt::Display) -> Error { Error::Database(e.to_string()) }

/// Handle to the running managed server plus a small connection pool.
pub struct ManagedPostgres {
    paths: AppPaths,
    secrets: Arc<dyn SecretStore>,
    pg: Mutex<PostgreSQL>,
    port: u16,
    password: String,
    pool: tokio::sync::RwLock<PgPool>,
}

fn random_password() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

fn free_port() -> Result<u16> {
    let l = std::net::TcpListener::bind("127.0.0.1:0")?;
    Ok(l.local_addr()?.port())
}

fn tuned_config() -> HashMap<String, String> {
    // Small-footprint settings for a single-user desktop workload.
    [
        ("listen_addresses", "127.0.0.1"),
        ("shared_buffers", "32MB"),
        ("work_mem", "4MB"),
        ("maintenance_work_mem", "32MB"),
        ("effective_cache_size", "128MB"),
        ("max_connections", "20"),
        ("max_wal_size", "256MB"),
        ("min_wal_size", "32MB"),
        ("autovacuum_max_workers", "2"),
        ("max_worker_processes", "4"),
        ("max_parallel_workers", "2"),
        ("max_parallel_workers_per_gather", "0"),
        ("log_min_messages", "warning"),
        ("password_encryption", "scram-sha-256"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

impl ManagedPostgres {
    /// Install (first run only, downloads binaries), start, create DB, connect.
    pub async fn start(paths: AppPaths, secrets: Arc<dyn SecretStore>) -> Result<Self> {
        std::fs::create_dir_all(paths.pg_data().parent().unwrap())?;
        check_data_dir_version(&paths.pg_data())?;

        let password = match secrets.get(SECRET_KEY)? {
            Some(p) => p,
            None => {
                if paths.pg_data().join("PG_VERSION").exists() {
                    return Err(Error::Database(
                        "database exists but its password is missing from the secret store; restore from backup or reset data".into(),
                    ));
                }
                let p = random_password();
                secrets.set(SECRET_KEY, &p)?;
                p
            }
        };

        let pg = Self::launch(&paths, &password, free_port()?).await?;
        let port = pg.settings().port;
        let pool = connect_pool(port, &password, DB_NAME).await?;
        Ok(Self { paths, secrets, pg: Mutex::new(pg), port, password, pool: tokio::sync::RwLock::new(pool) })
    }

    async fn launch(paths: &AppPaths, password: &str, port: u16) -> Result<PostgreSQL> {
        let mut s = Settings::new();
        s.version = VersionReq::parse(&format!("={PG_MAJOR}")).map_err(db_err)?;
        s.installation_dir = paths.pg_install();
        s.data_dir = paths.pg_data();
        s.password_file = paths.pg_password_file();
        s.host = "127.0.0.1".into();
        s.port = port;
        s.username = "postgres".into();
        s.password = password.to_string();
        s.temporary = false;
        s.timeout = Some(Duration::from_secs(120));
        s.configuration = tuned_config();

        let mut pg = PostgreSQL::new(s);
        pg.setup().await.map_err(|e| Error::Database(format!("postgres setup failed: {e}")))?;
        pg.start().await.map_err(|e| Error::Database(format!("postgres start failed: {e}")))?;
        // initdb leaves the password file behind; it is only needed during setup.
        let _ = std::fs::remove_file(paths.pg_password_file());
        if !pg.database_exists(DB_NAME).await.map_err(db_err)? {
            pg.create_database(DB_NAME).await.map_err(db_err)?;
            info!("created database {DB_NAME}");
        }
        Ok(pg)
    }

    pub async fn pool(&self) -> PgPool {
        self.pool.read().await.clone()
    }

    pub fn port(&self) -> u16 { self.port }

    /// Cheap liveness probe.
    pub async fn is_healthy(&self) -> bool {
        let pool = self.pool().await;
        sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(&pool).await.is_ok()
    }

    /// If the server died (crash, OOM, killed), restart it on the same data dir (WAL recovery
    /// runs automatically) and rebuild the pool. Returns true if a restart was needed.
    pub async fn ensure_running(&self) -> Result<bool> {
        if self.is_healthy().await {
            return Ok(false);
        }
        warn!("database unhealthy; attempting restart with crash recovery");
        let mut pg = self.pg.lock().await;
        let _ = pg.stop().await; // may fail if already dead
        // Remove a stale postmaster.pid only if no live process owns it.
        let pid_file = self.paths.pg_data().join("postmaster.pid");
        if pid_file.exists() {
            if let Some(pid) = std::fs::read_to_string(&pid_file).ok().and_then(|s| s.lines().next().and_then(|l| l.trim().parse::<i32>().ok())) {
                if !process_alive(pid) {
                    let _ = std::fs::remove_file(&pid_file);
                }
            }
        }
        let new_pg = Self::launch(&self.paths, &self.password, self.port).await?;
        // postgresql_embedded's Drop runs `pg_ctl stop` on the shared data dir. The old handle refers to
        // the dead server, so dropping it would stop the one we just started: forget it instead.
        let old = std::mem::replace(&mut *pg, new_pg);
        std::mem::forget(old);
        let pool = connect_pool(self.port, &self.password, DB_NAME).await?;
        *self.pool.write().await = pool;
        Ok(true)
    }

    pub async fn stop(&self) -> Result<()> {
        self.pool.read().await.close().await;
        let pg = self.pg.lock().await;
        pg.stop().await.map_err(db_err)
    }

    fn bin(&self, name: &str) -> PathBuf {
        let mut p = self.paths.pg_install();
        // installation_dir/<version>/bin — find the installed version dir.
        if let Ok(rd) = std::fs::read_dir(&p) {
            for e in rd.flatten() {
                let b = e.path().join("bin").join(name);
                if b.exists() { return b; }
            }
        }
        p.push("bin");
        p.join(name)
    }

    /// Custom-format dump to `backups/jobpilot-<timestamp>.dump`. Keeps newest `keep` files.
    pub async fn backup(&self, keep: usize) -> Result<PathBuf> {
        std::fs::create_dir_all(self.paths.backups())?;
        let file = self.paths.backups().join(format!("jobpilot-{}.dump", chrono::Utc::now().format("%Y%m%dT%H%M%SZ")));
        let out = tokio::process::Command::new(self.bin("pg_dump"))
            .args(["-Fc", "-h", "127.0.0.1", "-p", &self.port.to_string(), "-U", "postgres", "-d", DB_NAME, "-f"])
            .arg(&file)
            .env("PGPASSWORD", &self.password)
            .output()
            .await?;
        if !out.status.success() {
            let _ = std::fs::remove_file(&file);
            return Err(Error::Database(format!("pg_dump failed: {}", String::from_utf8_lossy(&out.stderr).trim())));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
        }
        self.prune_backups(keep)?;
        Ok(file)
    }

    fn prune_backups(&self, keep: usize) -> Result<()> {
        let mut files = self.list_backups()?;
        files.sort();
        while files.len() > keep {
            let f = files.remove(0);
            let _ = std::fs::remove_file(f);
        }
        Ok(())
    }

    pub fn list_backups(&self) -> Result<Vec<PathBuf>> {
        let mut v = vec![];
        if let Ok(rd) = std::fs::read_dir(self.paths.backups()) {
            for e in rd.flatten() {
                if e.path().extension().and_then(|x| x.to_str()) == Some("dump") {
                    v.push(e.path());
                }
            }
        }
        v.sort();
        Ok(v)
    }

    /// Replace current contents with a backup (drops and recreates all objects).
    pub async fn restore(&self, dump: &Path) -> Result<()> {
        if !dump.exists() {
            return Err(Error::NotFound(format!("backup {}", dump.display())));
        }
        self.pool.read().await.close().await;
        let out = tokio::process::Command::new(self.bin("pg_restore"))
            .args(["--clean", "--if-exists", "--no-owner", "-h", "127.0.0.1", "-p", &self.port.to_string(), "-U", "postgres", "-d", DB_NAME])
            .arg(dump)
            .env("PGPASSWORD", &self.password)
            .output()
            .await?;
        let pool = connect_pool(self.port, &self.password, DB_NAME).await?;
        *self.pool.write().await = pool;
        if !out.status.success() {
            return Err(Error::Database(format!("pg_restore failed: {}", String::from_utf8_lossy(&out.stderr).trim())));
        }
        Ok(())
    }

    pub fn secrets(&self) -> &Arc<dyn SecretStore> { &self.secrets }
    pub fn paths(&self) -> &AppPaths { &self.paths }
}

async fn connect_pool(port: u16, password: &str, db: &str) -> Result<PgPool> {
    let opts = PgConnectOptions::new()
        .host("127.0.0.1")
        .port(port)
        .username("postgres")
        .password(password)
        .database(db)
        .application_name("jobpilot");
    // Retry briefly: the server may still be finishing startup.
    let mut last = None;
    for _ in 0..12 {
        match PgPoolOptions::new()
            .max_connections(5)
            .min_connections(0)
            .idle_timeout(Duration::from_secs(60))
            .acquire_timeout(Duration::from_secs(5))
            .connect_with(opts.clone())
            .await
        {
            Ok(p) => return Ok(p),
            Err(e) => {
                last = Some(e);
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
    }
    Err(db_err(last.unwrap()))
}

#[cfg(unix)]
fn process_alive(pid: i32) -> bool {
    std::process::Command::new("kill").args(["-0", &pid.to_string()]).status().map(|s| s.success()).unwrap_or(false)
}
#[cfg(not(unix))]
fn process_alive(_pid: i32) -> bool { false }

/// Refuse to start against a data dir written by a different major version; the caller must
/// run the explicit dump/restore upgrade (see `upgrade` in docs/DATABASE.md).
pub fn check_data_dir_version(data_dir: &Path) -> Result<()> {
    let f = data_dir.join("PG_VERSION");
    if let Ok(s) = std::fs::read_to_string(f) {
        let major: u32 = s.trim().split('.').next().and_then(|m| m.parse().ok()).unwrap_or(0);
        if major != PG_MAJOR {
            return Err(Error::Database(format!(
                "data directory is PostgreSQL {major} but this build expects {PG_MAJOR}; run the major-version upgrade"
            )));
        }
    }
    Ok(())
}
