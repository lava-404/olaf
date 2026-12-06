//! olaf desktop shell: boots the local stack (managed PostgreSQL -> migrations -> engine), exposes the
//! command surface to the UI, forwards engine events to native notifications, and shuts everything down cleanly.

mod commands;
mod runtime;

use olaf_ai::backend::InferenceBackend;
use olaf_automation::SidecarConfig;
use olaf_core::secrets::SecretStore;
use olaf_db::{migrate, repo, AppPaths, ManagedPostgres};
use olaf_engine::{Engine, EngineConfig};
use runtime::ModelRuntime;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::OnceCell;

pub struct AppState {
    pub engine: Arc<Engine>,
    pub pg: Arc<ManagedPostgres>,
    pub paths: AppPaths,
    pub runtime: Arc<ModelRuntime>,
    pub dl_cancel: Arc<AtomicBool>,
    pub node_path: PathBuf,
    pub sidecar_dir: PathBuf,
}

#[derive(Default, Clone, Serialize)]
pub struct Startup { pub ready: bool, pub message: String, pub error: Option<String> }

/// Managed by Tauri from the start so commands can wait for the (possibly slow, first-run) boot.
pub struct Boot { pub state: OnceCell<Arc<AppState>>, pub status: Mutex<Startup> }

impl Boot {
    pub async fn get(&self) -> Result<Arc<AppState>, String> {
        for _ in 0..1800 {
            if let Some(s) = self.state.get() { return Ok(s.clone()); }
            if let Some(e) = self.status.lock().unwrap().error.clone() { return Err(format!("olaf could not start: {e}")); }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        Err("olaf is still starting".into())
    }
    fn say(&self, m: &str) { let mut s = self.status.lock().unwrap(); s.message = m.into(); }
}

fn resolve_node(app: &AppHandle) -> PathBuf {
    // Bundled Node sidecar sits next to the app executable; in development fall back to PATH.
    if let Ok(exe) = std::env::current_exe() { if let Some(dir) = exe.parent() { let p = dir.join("node"); if p.is_file() { return p; } } }
    let _ = app; PathBuf::from("node")
}

fn resolve_sidecar_dir(app: &AppHandle) -> PathBuf {
    if let Ok(res) = app.path().resource_dir() { let d = res.join("sidecar"); if d.join("olaf-sidecar.mjs").is_file() { return d; } }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../sidecar") // development checkout
}

async fn boot(app: AppHandle, b: Arc<Boot>) -> Result<(), String> {
    let e = |x: olaf_core::Error| x.to_string();
    let root = app.path().app_data_dir().map_err(|x| x.to_string())?;
    std::fs::create_dir_all(&root).map_err(|x| x.to_string())?;
    let paths = AppPaths::new(&root);
    let secrets: Arc<dyn SecretStore> = olaf_platform::default_secret_store(&root.join("secrets.json"));

    b.say(if paths.pg_data().join("PG_VERSION").exists() { "Starting local database…" } else { "First run: preparing the local database (downloads PostgreSQL once, about 30 MB)…" });
    let pg = Arc::new(ManagedPostgres::start(paths.clone(), secrets.clone()).await.map_err(e)?);
    b.say("Applying database migrations…");
    migrate(&pg.pool().await).await.map_err(e)?;
    let pool = pg.pool().await;
    repo::fail_orphan_tasks(&pool).await.map_err(e)?;
    // Daily safety backup (keeps the newest 5).
    let last_backup = pg.list_backups().ok().and_then(|v| v.last().cloned()).and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok());
    if last_backup.map(|t| t.elapsed().map(|d| d.as_secs() > 86_400).unwrap_or(true)).unwrap_or(true) { if let Err(err) = pg.backup(5).await { tracing::warn!("backup skipped: {err}"); } }

    b.say("Starting olaf…");
    let runtime = Arc::new(ModelRuntime::new(paths.models()));
    let node_path = resolve_node(&app);
    let sidecar_dir = resolve_sidecar_dir(&app);
    let backend: Arc<dyn InferenceBackend> = runtime.backend();
    let cfg = EngineConfig {
        paths: paths.clone(),
        sidecar: SidecarConfig::new(node_path.clone(), sidecar_dir.join("olaf-sidecar.mjs")),
        oauth: option_env!("OLAF_GOOGLE_CLIENT_ID").filter(|s| !s.is_empty()).map(|id| olaf_mail::OAuthConfig::google(id, option_env!("OLAF_GOOGLE_CLIENT_SECRET").filter(|s| !s.is_empty()).map(String::from), olaf_mail::Scopes::send_only())),
        gmail_base: None, endpoints: Default::default(), browser: None, headless: false,
    };
    // `headless: false`: the user can watch the form being filled; CAPTCHAs/logins are theirs to handle.
    let engine = Engine::new(pool.clone(), cfg, backend, secrets.clone()).map_err(e)?;
    if repo::get_setting::<bool>(&pool, "curated_seeded").await.map_err(e)?.is_none() { engine.seed_curated().await.map_err(e)?; }
    if let Ok(s) = engine.app_settings().await { if let Some(m) = s.preferred_model { let _ = runtime.select(&m); } }

    let state = Arc::new(AppState { engine: engine.clone(), pg: pg.clone(), paths, runtime: runtime.clone(), dl_cancel: Arc::new(AtomicBool::new(false)), node_path, sidecar_dir });
    let _ = b.state.set(state.clone());
    { let mut s = b.status.lock().unwrap(); s.ready = true; s.message = "ready".into(); }

    // Background services.
    engine.spawn_scheduler();
    let (app2, mut rx) = (app.clone(), engine.subscribe());
    tauri::async_runtime::spawn(async move {
        while let Ok(ev) = rx.recv().await {
            let _ = app2.emit("olaf-event", &ev);
            if ev.native { use tauri_plugin_notification::NotificationExt; let _ = app2.notification().builder().title(&ev.title).body(&ev.body).show(); }
        }
    });
    let st = state.clone();
    tauri::async_runtime::spawn(async move { // database health + idle model unload
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            if let Err(err) = st.pg.ensure_running().await { tracing::error!("database recovery failed: {err}"); }
            let mins = st.engine.app_settings().await.map(|s| s.model_idle_unload_minutes).unwrap_or(5).max(1) as u64;
            st.runtime.unload_if_idle(std::time::Duration::from_secs(mins * 60));
        }
    });
    if engine.app_settings().await.map(|s| s.auto_start_discovery).unwrap_or(false) { let _ = engine.start_job_search().await; }
    Ok(())
}

pub fn run() {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "olaf=info,warn".into())).init();
    let bootstate = Arc::new(Boot { state: OnceCell::new(), status: Mutex::new(Startup { message: "Starting…".into(), ..Default::default() }) });
    let b2 = bootstate.clone();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .manage(bootstate)
        .setup(move |app| {
            let (handle, b) = (app.handle().clone(), b2.clone());
            tauri::async_runtime::spawn(async move {
                if let Err(err) = boot(handle, b.clone()).await { tracing::error!("startup failed: {err}"); b.status.lock().unwrap().error = Some(err); }
            });
            Ok(())
        })
        .invoke_handler(commands::handler())
        .build(tauri::generate_context!())
        .expect("error while building olaf");
    app.run(|handle, event| {
        if let tauri::RunEvent::ExitRequested { .. } = event {
            // Clean shutdown: stop browser host, release the model, stop PostgreSQL (so no orphan processes remain).
            if let Some(boot) = handle.try_state::<Arc<Boot>>() {
                if let Some(st) = boot.state.get().cloned() {
                    tauri::async_runtime::block_on(async move { st.engine.cancel(); st.engine.sidecar().shutdown().await; st.runtime.unload(); let _ = st.pg.stop().await; });
                }
            }
        }
    });
}
