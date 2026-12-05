use crate::{Engine, RunState};
use chrono::Utc;
use futures_util::StreamExt;
use olaf_core::job::AtsKind;
use olaf_core::status::ApplicationStatus;
use olaf_core::{Error, Result};
use olaf_db::repo;
use olaf_discovery::{fetch_board, BoardRef};
use olaf_ranking::{score, JobView};
use serde::Serialize;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, Clone, Default, Serialize)]
pub struct RunSummary {
    pub boards_ok: usize,
    pub boards_failed: usize,
    pub jobs_seen: usize,
    pub new_jobs: usize,
    pub scored: usize,
    pub shortlisted: usize,
    pub prepared: usize,
    pub high_relevance: usize,
    pub errors: Vec<String>,
}

impl Engine {
    /// Start the discovery -> rank -> shortlist -> prepare workflow in the background.
    /// It NEVER submits applications or sends email; it only creates drafts and queues approvals.
    pub async fn start_job_search(self: &Arc<Self>) -> Result<Uuid> {
        // Atomic Idle -> Running transition: two quick starts can never both pass.
        if !self.run.tx.send_if_modified(|s| if *s == RunState::Idle { *s = RunState::Running; true } else { false }) {
            return Err(Error::Conflict("a job search is already running".into()));
        }
        let task = match repo::create_task(&self.pool, "job_search").await { Ok(t) => t, Err(e) => { self.run.tx.send_replace(RunState::Idle); return Err(e); } };
        let me = self.clone();
        let tid = task.id;
        tokio::spawn(async move {
            let _lock = me.run_lock.lock().await;
            let res = me.run_job_search(tid).await;
            let (status, msg) = match &res {
                Ok(s) => ("completed", format!("{} new jobs, {} shortlisted, {} prepared", s.new_jobs, s.shortlisted, s.prepared)),
                Err(Error::Cancelled) => ("cancelled", "stopped by user".to_string()),
                Err(e) => ("failed", e.to_string()),
            };
            let _ = repo::update_task(&me.pool, tid, status, 1.0, Some(&msg)).await;
            me.run.tx.send_replace(RunState::Idle);
            if status == "failed" { me.notify("error", "Job search failed", &msg, "/").await; }
            if let Ok(s) = res { let _ = repo::set_setting(&me.pool, "last_discovery_at", &Utc::now()).await; let _ = repo::set_setting(&me.pool, "last_run_summary", &s).await; }
        });
        Ok(tid)
    }

    pub fn pause(&self) { if self.run_state() == RunState::Running { self.run.tx.send_replace(RunState::Paused); } }
    pub fn resume(&self) { if self.run_state() == RunState::Paused { self.run.tx.send_replace(RunState::Running); } }
    /// Cancel/stop: the run ends at the next checkpoint (between boards and jobs).
    pub fn cancel(&self) { if matches!(self.run_state(), RunState::Running | RunState::Paused) { self.run.tx.send_replace(RunState::Cancelled); } }

    async fn progress(&self, task: Uuid, p: f32, msg: &str) { let _ = repo::update_task(&self.pool, task, "running", p, Some(msg)).await; }

    pub(crate) async fn run_job_search(&self, task: Uuid) -> Result<RunSummary> {
        let mut sum = RunSummary::default();
        let started = Utc::now();
        let companies = repo::list_companies(&self.pool, true).await?;
        let total = companies.len().max(1) as f32;
        self.progress(task, 0.0, &format!("Fetching {} job boards", companies.len())).await;

        // 1. fetch + normalize + dedupe + persist, 3 boards at a time (polite, bounded)
        let mut stream = futures_util::stream::iter(companies.into_iter().map(|c| async move {
            let kind = AtsKind::parse(&c.ats);
            let r = match kind { Some(k) => fetch_board(&self.http, &self.cfg.endpoints, &BoardRef { kind: k, token: c.board_token.clone(), company_name: c.name.clone() }).await, None => Err(Error::Invalid("unknown ATS".into())) };
            (c, r)
        })).buffer_unordered(3);
        let mut done = 0f32;
        while let Some((c, res)) = stream.next().await {
            self.run.checkpoint().await?;
            done += 1.0;
            match res {
                Ok(fr) => {
                    sum.boards_ok += 1;
                    let mut seen_ids = vec![];
                    for j in &fr.jobs {
                        let o = repo::upsert_job(&self.pool, Some(c.id), j).await?;
                        sum.jobs_seen += 1; seen_ids.push(j.source_job_id.clone());
                        if o.is_new && o.duplicate_of.is_none() { sum.new_jobs += 1; }
                    }
                    if fr.complete { repo::close_missing_jobs(&self.pool, &c.ats, &c.board_token, &seen_ids).await?; }
                    repo::record_company_fetch(&self.pool, c.id, None).await?;
                }
                Err(e) => {
                    sum.boards_failed += 1;
                    let msg = e.to_string();
                    sum.errors.push(format!("{}: {}", c.name, msg));
                    repo::record_company_fetch(&self.pool, c.id, Some(&msg)).await?;
                }
            }
            self.progress(task, 0.5 * done / total, &format!("Fetched {}/{} boards", done as usize, total as usize)).await;
        }
        drop(stream);

        // 2. rank
        self.run.checkpoint().await?;
        sum.scored = self.rescore(false).await?;
        self.progress(task, 0.6, "Ranked new jobs").await;

        // 3. shortlist new high-relevance jobs
        let prefs = self.search_prefs().await?;
        let (fresh, _) = repo::query_jobs(&self.pool, &repo::JobQuery { discovered_since: Some(started - chrono::Duration::seconds(1)), min_score: Some(prefs.shortlist_threshold), order: Some("score".into()), limit: 200, ..Default::default() }).await?;
        let mut shortlisted_ids = vec![];
        for j in &fresh {
            if j.application_status.is_none() {
                let app = repo::ensure_application(&self.pool, j.id, ApplicationStatus::Shortlisted, j.score).await?;
                shortlisted_ids.push((app.id, j.id)); sum.shortlisted += 1;
            }
        }
        sum.high_relevance = fresh.len();
        if sum.high_relevance > 0 {
            self.notify("new_jobs", &format!("{} high-relevance job{} found", sum.high_relevance, if sum.high_relevance == 1 { "" } else { "s" }), &format!("{} new, {} shortlisted", sum.new_jobs, sum.shortlisted), "/shortlisted").await;
        }

        // 4. prepare tailored resumes + email drafts for the top few (bounded local-AI work)
        let settings = self.app_settings().await?;
        if self.profile().await?.is_some() {
            for (i, (app_id, job_id)) in shortlisted_ids.iter().take(settings.max_prepare_per_run as usize).enumerate() {
                self.run.checkpoint().await?;
                match self.prepare_materials(*app_id, *job_id).await {
                    Ok(()) => sum.prepared += 1,
                    Err(Error::Cancelled) => return Err(Error::Cancelled),
                    Err(e) => sum.errors.push(format!("prepare {job_id}: {e}")),
                }
                self.progress(task, 0.6 + 0.4 * (i + 1) as f32 / shortlisted_ids.len().min(settings.max_prepare_per_run as usize).max(1) as f32, "Preparing resumes and drafts").await;
            }
            if sum.prepared > 0 { self.notify("resume_ready", "Tailored resumes ready", &format!("{} application{} prepared with drafts", sum.prepared, if sum.prepared == 1 { "" } else { "s" }), "/applications").await; }
        }
        if let Some(e) = sum.errors.first() { if sum.boards_ok == 0 { return Err(Error::SourceUnavailable(format!("no job board could be fetched ({e})"))); } }
        Ok(sum)
    }

    /// Score jobs against current preferences and profile. `all=false` scores only unscored jobs.
    pub async fn rescore(&self, all: bool) -> Result<usize> {
        let prefs = self.search_prefs().await?;
        let profile = self.profile().await?;
        let mut n = 0;
        loop {
            let batch = repo::jobs_for_scoring(&self.pool, all, 300).await?;
            if batch.is_empty() { break; }
            let now = Utc::now();
            let mut progressed = 0;
            for j in &batch {
                let v = JobView { title: &j.title, company_name: &j.company_name, description_text: &j.description_text, location: j.location.as_deref(), remote_type: olaf_core::job::RemoteType::parse(&j.remote_type), employment_type: olaf_core::job::EmploymentType::parse(&j.employment_type), published_at: j.published_at, discovered_at: j.discovered_at };
                let s = score(&v, &prefs, profile.as_ref(), now);
                repo::upsert_score(&self.pool, j.id, s.total, &serde_json::to_value(&s)?).await?;
                n += 1; progressed += 1;
            }
            if all || progressed < 300 { break; } // `all` scores a single batch window per call to keep it bounded; callers loop via rescore_all
        }
        Ok(n)
    }

    /// Re-score every open job (after preferences/profile change), in bounded pages.
    pub async fn rescore_all(&self) -> Result<usize> {
        let prefs = self.search_prefs().await?;
        let profile = self.profile().await?;
        let (mut n, mut offset) = (0usize, 0i64);
        loop {
            let (page, _) = repo::query_jobs(&self.pool, &repo::JobQuery { limit: 200, offset, include_duplicates: false, ..Default::default() }).await?;
            if page.is_empty() { break; }
            let now = Utc::now();
            for j in &page {
                let v = JobView { title: &j.title, company_name: &j.company_name, description_text: &j.description_text, location: j.location.as_deref(), remote_type: olaf_core::job::RemoteType::parse(&j.remote_type), employment_type: olaf_core::job::EmploymentType::parse(&j.employment_type), published_at: j.published_at, discovered_at: j.discovered_at };
                let s = score(&v, &prefs, profile.as_ref(), now);
                repo::upsert_score(&self.pool, j.id, s.total, &serde_json::to_value(&s)?).await?;
                n += 1;
            }
            offset += page.len() as i64;
        }
        Ok(n)
    }

    /// Background scheduler: starts discovery on the configured interval. Never submits or sends anything.
    pub fn spawn_scheduler(self: &Arc<Self>) -> tokio::task::JoinHandle<()> {
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                let Ok(s) = me.app_settings().await else { continue };
                if s.discovery_interval_minutes == 0 || me.run_state() != RunState::Idle { continue; }
                let last: Option<chrono::DateTime<Utc>> = repo::get_setting(&me.pool, "last_discovery_at").await.ok().flatten();
                let due = last.map(|t| Utc::now() - t >= chrono::Duration::minutes(s.discovery_interval_minutes as i64)).unwrap_or(true);
                if due { let _ = me.start_job_search().await; }
            }
        })
    }
}
