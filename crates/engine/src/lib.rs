//! olaf orchestration engine: wires discovery, ranking, local AI, documents, Gmail and browser automation
//! into workflows. Every external action (submitting a form, sending an email) goes through the approval
//! tables and `approvals::execute`; there is no other path to them.

mod approvals;
mod studio;
mod workflow;

pub use approvals::{PrepareReport, SubmitPreview};
pub use studio::ExportFormat;
pub use workflow::RunSummary;

use olaf_ai::backend::InferenceBackend;
use olaf_automation::{BrowserChoice, FormSession, Sidecar, SidecarConfig};
use olaf_core::prefs::{AppSettings, SearchPrefs};
use olaf_core::profile::Profile;
use olaf_core::secrets::SecretStore;
use olaf_core::{Error, Result};
use olaf_db::{repo, AppPaths, PgPool};
use olaf_discovery::{Endpoints, HttpClient};
use olaf_mail::{GmailClient, OAuthClient, OAuthConfig};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{broadcast, watch, Mutex};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub paths: AppPaths,
    pub sidecar: SidecarConfig,
    pub oauth: Option<OAuthConfig>,
    pub gmail_base: Option<String>,
    pub endpoints: Endpoints,
    /// Fixed browser (tests / explicit user choice). When None the user's browser preference decides.
    pub browser: Option<BrowserChoice>,
    pub headless: bool,
}

/// UI/native-notification event. `native` is true when the user has notifications enabled.
#[derive(Debug, Clone, Serialize)]
pub struct Event { pub kind: String, pub title: String, pub body: String, pub route: String, pub native: bool }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState { Idle, Running, Paused, Cancelled }

pub(crate) struct RunControl { pub tx: watch::Sender<RunState> }

impl RunControl {
    /// Called between units of work: blocks while paused, errors when cancelled.
    pub(crate) async fn checkpoint(&self) -> Result<()> {
        let mut rx = self.tx.subscribe();
        loop {
            let s = *rx.borrow_and_update();
            match s {
                RunState::Cancelled => return Err(Error::Cancelled),
                RunState::Paused => { if rx.changed().await.is_err() { return Err(Error::Cancelled); } }
                _ => return Ok(()),
            }
        }
    }
}

pub struct Engine {
    pub pool: PgPool,
    pub(crate) cfg: EngineConfig,
    pub(crate) http: HttpClient,
    pub(crate) backend: Arc<dyn InferenceBackend>,
    pub(crate) sidecar: Arc<Sidecar>,
    pub(crate) gmail: Option<GmailClient>,
    pub(crate) events: broadcast::Sender<Event>,
    pub(crate) run: RunControl,
    pub(crate) sessions: Mutex<HashMap<Uuid, FormSession>>,
    pub(crate) run_lock: Mutex<()>,
}

impl Engine {
    pub fn new(pool: PgPool, cfg: EngineConfig, backend: Arc<dyn InferenceBackend>, secrets: Arc<dyn SecretStore>) -> Result<Arc<Self>> {
        let gmail = cfg.oauth.clone().map(|c| {
            let o = OAuthClient::new(c, secrets);
            match &cfg.gmail_base { Some(b) => GmailClient::with_base(o, b), None => GmailClient::new(o) }
        });
        let (events, _) = broadcast::channel(256);
        let (tx, _) = watch::channel(RunState::Idle);
        Ok(Arc::new(Self {
            pool, http: HttpClient::new()?, backend, sidecar: Arc::new(Sidecar::new(cfg.sidecar.clone())), gmail, events, run: RunControl { tx }, sessions: Default::default(), run_lock: Default::default(), cfg,
        }))
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> { self.events.subscribe() }
    pub fn run_state(&self) -> RunState { *self.run.tx.borrow() }
    pub fn gmail(&self) -> Option<&GmailClient> { self.gmail.as_ref() }
    pub fn sidecar(&self) -> &Arc<Sidecar> { &self.sidecar }

    /// Persist a notification and publish it to the UI (and native notifications if enabled).
    pub async fn notify(&self, kind: &str, title: &str, body: &str, route: &str) {
        let native = self.app_settings().await.map(|s| s.notifications_enabled).unwrap_or(true);
        let _ = repo::add_notification(&self.pool, kind, title, body, route).await;
        let _ = self.events.send(Event { kind: kind.into(), title: title.into(), body: body.into(), route: route.into(), native });
    }

    // ------------------------------------------------------------ settings

    pub async fn search_prefs(&self) -> Result<SearchPrefs> { Ok(repo::get_setting(&self.pool, "search_prefs").await?.unwrap_or_default()) }
    pub async fn app_settings(&self) -> Result<AppSettings> { Ok(repo::get_setting(&self.pool, "app_settings").await?.unwrap_or_default()) }

    pub async fn set_search_prefs(&self, p: &SearchPrefs) -> Result<()> {
        repo::set_setting(&self.pool, "search_prefs", p).await?;
        self.rescore_all().await.map(|_| ())
    }
    pub async fn set_app_settings(&self, s: &AppSettings) -> Result<()> {
        if !matches!(s.communication_style.as_str(), "concise" | "warm" | "formal" | "direct") { return Err(Error::Invalid("unknown communication style".into())); }
        repo::set_setting(&self.pool, "app_settings", s).await
    }

    // ------------------------------------------------------------ companies

    /// Load the curated list (idempotent; user-added companies are never touched).
    pub async fn seed_curated(&self) -> Result<usize> {
        let mut n = 0;
        for (name, ats, token) in olaf_discovery::curated::curated_companies() {
            repo::upsert_company(&self.pool, &name, ats.as_str(), &token, None, true).await?; n += 1;
        }
        repo::set_setting(&self.pool, "curated_seeded", &true).await?;
        Ok(n)
    }

    pub async fn add_company(&self, name: &str, ats: olaf_core::job::AtsKind, token: &str) -> Result<repo::CompanyRow> {
        olaf_discovery::validate_token(token)?;
        if name.trim().is_empty() { return Err(Error::Invalid("company name is empty".into())); }
        repo::upsert_company(&self.pool, name.trim(), ats.as_str(), token, None, false).await
    }

    /// Add a company from a careers-page URL by detecting the underlying ATS (never scrapes the page for jobs).
    pub async fn add_company_from_url(&self, name: Option<&str>, url: &str) -> Result<repo::CompanyRow> {
        let d = olaf_discovery::detect::detect(&self.http, url).await?.ok_or_else(|| Error::Invalid("could not find a supported job board (Greenhouse, Lever, Ashby, SmartRecruiters) behind that URL".into()))?;
        let nm = name.map(String::from).unwrap_or_else(|| d.token.replace(['-', '_'], " "));
        repo::upsert_company(&self.pool, &nm, d.kind.as_str(), &d.token, Some(url), false).await
    }

    // ------------------------------------------------------------ profile & documents

    pub async fn profile(&self) -> Result<Option<Profile>> { Ok(repo::get_profile(&self.pool).await?.map(|p| p.0)) }

    /// Save a user-edited profile and refresh match scores.
    pub async fn save_profile(&self, p: &Profile) -> Result<i32> {
        let v = repo::save_profile(&self.pool, p).await?;
        self.rescore_all().await?;
        Ok(v)
    }

    /// Ingest a resume file: keep the ORIGINAL file untouched, extract text, parse into a draft profile.
    /// The draft is saved as the canonical profile only if none exists yet (`replace_existing` to override).
    pub async fn import_resume(&self, filename: &str, bytes: &[u8], replace_existing: bool) -> Result<(Profile, olaf_docs::ParseReport, repo::DocumentRow)> {
        let (kind, text) = olaf_docs::extract_text(bytes)?;
        let sha = olaf_docs::sha256_hex(bytes);
        let ext = match kind { olaf_docs::DocKind::Pdf => "pdf", olaf_docs::DocKind::Docx => "docx", olaf_docs::DocKind::Text => "txt" };
        std::fs::create_dir_all(self.cfg.paths.documents())?;
        let stored = self.cfg.paths.documents().join(format!("{sha}.{ext}"));
        write_private(&stored, bytes)?;
        let mime = match ext { "pdf" => "application/pdf", "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document", _ => "text/plain" };
        let safe_name: String = filename.chars().filter(|c| !c.is_control() && *c != '/' && *c != '\\').collect();
        let doc = repo::insert_document(&self.pool, "original_resume", &safe_name, mime, &sha, &stored.to_string_lossy(), Some(&text)).await?;
        let (profile, report) = olaf_docs::parse_resume_text(&text);
        if replace_existing || repo::get_profile(&self.pool).await?.is_none() { repo::save_profile(&self.pool, &profile).await?; self.rescore_all().await?; }
        Ok((profile, report, doc))
    }

    pub async fn delete_document(&self, id: Uuid) -> Result<()> {
        if let Some(path) = repo::delete_document(&self.pool, id).await? { let _ = std::fs::remove_file(path); }
        Ok(())
    }
}

#[cfg(unix)]
pub(crate) fn write_private(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write; use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    f.write_all(bytes)?; Ok(())
}
#[cfg(not(unix))]
pub(crate) fn write_private(path: &std::path::Path, bytes: &[u8]) -> Result<()> { std::fs::write(path, bytes).map_err(Into::into) }
