//! The command surface the UI can call. Every command validates its inputs; external actions are only
//! reachable through `approve_and_execute` (which requires an approved approval).
use crate::{Boot, Startup};
use olaf_ai::dna::WritingProfile;
use olaf_ai::email::EmailKind;
use olaf_core::job::AtsKind;
use olaf_core::prefs::{AppSettings, SearchPrefs};
use olaf_core::profile::Profile;
use olaf_core::resume::TailoredResume;
use olaf_core::status::{ApplicationStatus, ApprovalStatus};
use olaf_db::repo;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

type B<'a> = State<'a, Arc<Boot>>;
type R<T> = Result<T, String>;
fn s<E: ToString>(e: E) -> String { e.to_string() }
fn uid(x: &str) -> R<Uuid> { Uuid::parse_str(x).map_err(|_| "invalid id".to_string()) }

#[tauri::command] pub fn startup_status(b: B<'_>) -> Startup { b.status.lock().unwrap().clone() }

#[tauri::command]
pub async fn dashboard(b: B<'_>) -> R<Value> {
    let st = b.get().await?; let pool = &st.engine.pool;
    let prefs = st.engine.search_prefs().await.map_err(s)?;
    Ok(json!({
        "stats": repo::stats(pool, prefs.shortlist_threshold).await.map_err(s)?,
        "run_state": st.engine.run_state(),
        "tasks": repo::recent_tasks(pool, 5).await.map_err(s)?,
        "unread": repo::unread_notification_count(pool).await.map_err(s)?,
        "models_installed": olaf_ai::models::list_installed(st.runtime.dir()).map_err(s)?.iter().filter(|m| m.valid_gguf).count(),
        "model_loaded": st.runtime.loaded(),
        "last_summary": repo::get_setting::<Value>(pool, "last_run_summary").await.map_err(s)?,
        "has_profile": st.engine.profile().await.map_err(s)?.is_some(),
    }))
}

// ---- jobs & search
#[tauri::command]
pub async fn list_jobs(b: B<'_>, query: Value) -> R<Value> {
    let st = b.get().await?;
    let q: repo::JobQuery = serde_json::from_value(query).map_err(s)?;
    let (rows, total) = repo::query_jobs(&st.engine.pool, &q).await.map_err(s)?;
    Ok(json!({"rows": rows, "total": total}))
}
#[tauri::command] pub async fn shortlist_job(b: B<'_>, job_id: String) -> R<repo::ApplicationRow> { b.get().await?.engine.track_job(uid(&job_id)?, ApplicationStatus::Shortlisted).await.map_err(s) }
#[tauri::command] pub async fn start_job_search(b: B<'_>) -> R<String> { Ok(b.get().await?.engine.start_job_search().await.map_err(s)?.to_string()) }
#[tauri::command] pub async fn pause_search(b: B<'_>) -> R<()> { b.get().await?.engine.pause(); Ok(()) }
#[tauri::command] pub async fn resume_search(b: B<'_>) -> R<()> { b.get().await?.engine.resume(); Ok(()) }
#[tauri::command] pub async fn cancel_search(b: B<'_>) -> R<()> { b.get().await?.engine.cancel(); Ok(()) }

// ---- companies
#[tauri::command] pub async fn list_companies(b: B<'_>) -> R<Vec<repo::CompanyRow>> { repo::list_companies(&b.get().await?.engine.pool, false).await.map_err(s) }
#[tauri::command] pub async fn add_company(b: B<'_>, name: String, ats: String, token: String) -> R<repo::CompanyRow> { let k = AtsKind::parse(&ats).ok_or("unknown job board type")?; b.get().await?.engine.add_company(&name, k, token.trim()).await.map_err(s) }
#[tauri::command] pub async fn add_company_url(b: B<'_>, name: Option<String>, url: String) -> R<repo::CompanyRow> { b.get().await?.engine.add_company_from_url(name.as_deref().filter(|n| !n.trim().is_empty()), url.trim()).await.map_err(s) }
#[tauri::command] pub async fn set_company_enabled(b: B<'_>, id: String, enabled: bool) -> R<()> { repo::set_company_enabled(&b.get().await?.engine.pool, uid(&id)?, enabled).await.map_err(s) }
#[tauri::command] pub async fn delete_company(b: B<'_>, id: String) -> R<()> { repo::delete_company(&b.get().await?.engine.pool, uid(&id)?).await.map_err(s) }

// ---- preferences & settings
#[tauri::command] pub async fn get_prefs(b: B<'_>) -> R<SearchPrefs> { b.get().await?.engine.search_prefs().await.map_err(s) }
#[tauri::command] pub async fn set_prefs(b: B<'_>, prefs: SearchPrefs) -> R<()> { b.get().await?.engine.set_search_prefs(&prefs).await.map_err(s) }
#[tauri::command] pub async fn get_settings(b: B<'_>) -> R<AppSettings> { b.get().await?.engine.app_settings().await.map_err(s) }
#[tauri::command] pub async fn set_settings(b: B<'_>, settings: AppSettings) -> R<()> { b.get().await?.engine.set_app_settings(&settings).await.map_err(s) }

// ---- profile & resumes
#[tauri::command] pub async fn get_profile(b: B<'_>) -> R<Option<Profile>> { b.get().await?.engine.profile().await.map_err(s) }
#[tauri::command] pub async fn save_profile(b: B<'_>, profile: Profile) -> R<i32> { b.get().await?.engine.save_profile(&profile).await.map_err(s) }
#[tauri::command]
pub async fn import_resume(b: B<'_>, path: String, replace: bool) -> R<Value> {
    let st = b.get().await?;
    let bytes = std::fs::read(&path).map_err(|e| format!("could not read the file: {e}"))?;
    let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "resume".into());
    let (profile, report, doc) = st.engine.import_resume(&name, &bytes, replace).await.map_err(s)?;
    let saved = st.engine.profile().await.map_err(s)?.unwrap_or(profile);
    Ok(json!({"profile": saved, "warnings": report.warnings, "document": doc}))
}
#[tauri::command] pub async fn tailor_job(b: B<'_>, job_id: String) -> R<repo::ResumeVersionRow> { b.get().await?.engine.tailor_for_job(uid(&job_id)?).await.map_err(s) }
#[tauri::command] pub async fn list_resume_versions(b: B<'_>, job_id: String) -> R<Vec<repo::ResumeVersionRow>> { repo::list_resume_versions(&b.get().await?.engine.pool, uid(&job_id)?).await.map_err(s) }
#[tauri::command] pub async fn compare_resume(b: B<'_>, version_id: String) -> R<Vec<olaf_docs::DiffLine>> { b.get().await?.engine.compare_with_original(uid(&version_id)?).await.map_err(s) }
#[tauri::command] pub async fn save_edited_resume(b: B<'_>, version_id: String, resume: TailoredResume) -> R<repo::ResumeVersionRow> { b.get().await?.engine.save_edited_resume(uid(&version_id)?, &resume).await.map_err(s) }
#[tauri::command]
pub async fn export_resume(b: B<'_>, version_id: String, format: String, path: String) -> R<()> {
    let f = match format.as_str() { "pdf" => olaf_engine::ExportFormat::Pdf, "docx" => olaf_engine::ExportFormat::Docx, "text" => olaf_engine::ExportFormat::Text, _ => return Err("unknown format".into()) };
    let bytes = b.get().await?.engine.export_resume(uid(&version_id)?, f).await.map_err(s)?;
    std::fs::write(path, bytes).map_err(s)
}

// ---- applications
#[tauri::command]
pub async fn list_applications(b: B<'_>, query: Value) -> R<Value> {
    let q: repo::ApplicationQuery = serde_json::from_value(query).map_err(s)?;
    let (rows, total) = repo::list_applications(&b.get().await?.engine.pool, &q).await.map_err(s)?;
    Ok(json!({"rows": rows, "total": total}))
}
#[tauri::command] pub async fn set_application_status(b: B<'_>, id: String, status: String) -> R<repo::ApplicationRow> { let st = ApplicationStatus::parse(&status).ok_or("unknown status")?; b.get().await?.engine.set_status(uid(&id)?, st).await.map_err(s) }
#[tauri::command] pub async fn mark_applied_myself(b: B<'_>, id: String) -> R<repo::ApplicationRow> { b.get().await?.engine.mark_applied_myself(uid(&id)?).await.map_err(s) }
#[tauri::command] pub async fn set_application_notes(b: B<'_>, id: String, notes: String) -> R<repo::ApplicationRow> { repo::set_application_fields(&b.get().await?.engine.pool, uid(&id)?, Some(&notes), None, None, None, None).await.map_err(s) }
#[tauri::command]
pub async fn prepare_application(b: B<'_>, id: String, answers: HashMap<String, String>) -> R<Value> {
    let r = b.get().await?.engine.prepare_application(uid(&id)?, &answers).await.map_err(s)?;
    Ok(json!({"outcome": r.outcome, "detail": r.detail, "approval": r.approval}))
}

// ---- writing DNA
#[tauri::command] pub async fn list_samples(b: B<'_>) -> R<Vec<repo::WritingSampleRow>> { repo::list_writing_samples(&b.get().await?.engine.pool).await.map_err(s) }
#[tauri::command] pub async fn add_sample(b: B<'_>, label: String, content: String) -> R<repo::WritingSampleRow> { b.get().await?.engine.add_writing_sample("pasted", Some(&label).filter(|l| !l.is_empty()).map(String::as_str), &content).await.map_err(s) }
#[tauri::command]
pub async fn add_sample_file(b: B<'_>, path: String) -> R<repo::WritingSampleRow> {
    let bytes = std::fs::read(&path).map_err(s)?;
    let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    b.get().await?.engine.add_writing_sample_file(&name, &bytes).await.map_err(s)
}
#[tauri::command] pub async fn delete_sample(b: B<'_>, id: String) -> R<()> { repo::delete_writing_sample(&b.get().await?.engine.pool, uid(&id)?).await.map_err(s) }
#[tauri::command] pub async fn analyze_writing(b: B<'_>) -> R<WritingProfile> { b.get().await?.engine.analyze_writing().await.map_err(s) }
#[tauri::command] pub async fn get_writing_profile(b: B<'_>) -> R<Option<WritingProfile>> { b.get().await?.engine.writing_profile().await.map_err(s) }
#[tauri::command] pub async fn save_writing_profile(b: B<'_>, profile: WritingProfile) -> R<()> { b.get().await?.engine.save_writing_profile(&profile).await.map_err(s) }
#[tauri::command] pub async fn delete_writing_dna(b: B<'_>) -> R<()> { b.get().await?.engine.delete_writing_dna().await.map_err(s) }

// ---- email
#[tauri::command] pub async fn list_emails(b: B<'_>) -> R<Vec<repo::EmailRow>> { repo::list_emails(&b.get().await?.engine.pool, None, 200).await.map_err(s) }
#[tauri::command]
pub async fn generate_email(b: B<'_>, job_id: String, kind: String, recipient_name: Option<String>, recipient_email: Option<String>, attach: Option<String>) -> R<repo::EmailRow> {
    let k = match kind.as_str() { "cold_email" => EmailKind::ColdEmail, "recruiter_outreach" => EmailKind::RecruiterOutreach, "application_email" => EmailKind::ApplicationEmail, "follow_up" => EmailKind::FollowUp, _ => return Err("unknown email type".into()) };
    let attach = attach.as_deref().map(uid).transpose()?;
    b.get().await?.engine.generate_email(uid(&job_id)?, k, recipient_name.as_deref().filter(|x| !x.is_empty()), recipient_email.as_deref().filter(|x| !x.is_empty()), attach).await.map_err(s)
}
#[tauri::command] pub async fn update_email(b: B<'_>, id: String, to: Option<String>, subject: String, body: String) -> R<repo::EmailRow> { b.get().await?.engine.update_email_draft(uid(&id)?, to.as_deref(), &subject, &body).await.map_err(s) }
#[tauri::command] pub async fn request_email_approval(b: B<'_>, id: String) -> R<repo::ApprovalRow> { b.get().await?.engine.request_email_approval(uid(&id)?).await.map_err(s) }
#[tauri::command] pub async fn follow_ups_due(b: B<'_>) -> R<Vec<repo::ApplicationRow>> { b.get().await?.engine.follow_ups_due().await.map_err(s) }
#[tauri::command] pub async fn prepare_follow_up(b: B<'_>, app_id: String, to: Option<String>) -> R<repo::EmailRow> { b.get().await?.engine.prepare_follow_up(uid(&app_id)?, to.as_deref().filter(|x| !x.is_empty())).await.map_err(s) }

// ---- approvals (the only way external actions run)
#[tauri::command] pub async fn list_approvals(b: B<'_>, status: Option<String>) -> R<Vec<repo::ApprovalRow>> { let st = status.as_deref().map(|x| ApprovalStatus::parse(x).ok_or("unknown status")).transpose()?; b.get().await?.engine.approvals(st).await.map_err(s) }
#[tauri::command] pub async fn edit_email_approval(b: B<'_>, id: String, to: String, subject: String, body: String) -> R<repo::ApprovalRow> { b.get().await?.engine.edit_email_approval(uid(&id)?, &to, &subject, &body).await.map_err(s) }
#[tauri::command] pub async fn edit_answers(b: B<'_>, id: String, answers: HashMap<String, String>) -> R<repo::ApprovalRow> { b.get().await?.engine.edit_answers(uid(&id)?, &answers).await.map_err(s) }
#[tauri::command] pub async fn approve_and_execute(b: B<'_>, id: String) -> R<repo::ApprovalRow> { b.get().await?.engine.approve_and_execute(uid(&id)?).await.map_err(s) }
#[tauri::command] pub async fn reject_approval(b: B<'_>, id: String) -> R<repo::ApprovalRow> { b.get().await?.engine.reject(uid(&id)?).await.map_err(s) }

// ---- gmail
#[tauri::command]
pub async fn gmail_status(b: B<'_>) -> R<Value> {
    let st = b.get().await?;
    Ok(match st.engine.gmail() { Some(g) => json!({"configured": g.oauth().is_configured(), "connected": g.oauth().is_connected(), "email": g.oauth().connected_email()}), None => json!({"configured": false, "connected": false, "email": null}) })
}
#[tauri::command]
pub async fn gmail_connect(app: AppHandle, b: B<'_>) -> R<Option<String>> {
    use tauri_plugin_opener::OpenerExt;
    let st = b.get().await?;
    let o = st.engine.gmail().ok_or("Gmail is not configured in this build (see docs/GMAIL.md)")?.oauth().clone();
    let session = o.begin().await.map_err(s)?;
    app.opener().open_url(&session.auth_url, None::<&str>).map_err(s)?;
    Ok(o.complete(session, std::time::Duration::from_secs(300)).await.map_err(s)?.email)
}
#[tauri::command] pub async fn gmail_disconnect(b: B<'_>) -> R<()> { b.get().await?.engine.disconnect_gmail().await.map_err(s) }

// ---- local models
#[tauri::command]
pub async fn model_catalog(b: B<'_>) -> R<Vec<Value>> {
    let st = b.get().await?;
    let installed = olaf_ai::models::list_installed(st.runtime.dir()).map_err(s)?;
    Ok(olaf_ai::models::catalog().into_iter().map(|m| {
        let compat = olaf_ai::models::check_compatibility(&m, st.runtime.dir());
        json!({"id": m.id, "name": m.name, "description": m.description, "approx_size_bytes": m.approx_size_bytes, "approx_ram_bytes": m.approx_ram_bytes, "installed": installed.iter().any(|i| i.filename == m.filename && i.valid_gguf), "filename": m.filename, "compat": compat})
    }).collect())
}
#[tauri::command]
pub async fn download_model(app: AppHandle, b: B<'_>, id: String) -> R<String> {
    let st = b.get().await?;
    let m = olaf_ai::models::catalog().into_iter().find(|m| m.id == id).ok_or("unknown model")?;
    let compat = olaf_ai::models::check_compatibility(&m, st.runtime.dir());
    if !compat.ok { return Err(compat.warnings.join(" ")); }
    st.dl_cancel.store(false, std::sync::atomic::Ordering::Relaxed);
    let (app2, mid) = (app.clone(), m.id.clone());
    let p = olaf_ai::models::download(&m.url, st.runtime.dir(), &m.filename, m.sha256.as_deref(), &st.dl_cancel, move |pr| { let _ = app2.emit("model-progress", json!({"id": mid, "downloaded": pr.downloaded, "total": pr.total})); }).await.map_err(s)?;
    Ok(p.to_string_lossy().into())
}
#[tauri::command] pub async fn cancel_download(b: B<'_>) -> R<()> { b.get().await?.dl_cancel.store(true, std::sync::atomic::Ordering::Relaxed); Ok(()) }
#[tauri::command] pub async fn remove_model(b: B<'_>, filename: String) -> R<()> { let st = b.get().await?; st.runtime.unload(); olaf_ai::models::remove_model(st.runtime.dir(), &filename).map_err(s) }
#[tauri::command]
pub async fn select_model(b: B<'_>, filename: String) -> R<()> {
    let st = b.get().await?; st.runtime.select(&filename).map_err(s)?;
    let mut set = st.engine.app_settings().await.map_err(s)?; set.preferred_model = Some(filename);
    st.engine.set_app_settings(&set).await.map_err(s)
}
#[tauri::command] pub async fn import_model(b: B<'_>, path: String) -> R<()> { let st = b.get().await?; olaf_ai::models::import_local(st.runtime.dir(), std::path::Path::new(&path)).map(|_| ()).map_err(s) }
#[tauri::command] pub async fn unload_model(b: B<'_>) -> R<()> { b.get().await?.runtime.unload(); Ok(()) }

// ---- browser
#[tauri::command]
pub async fn browser_status(b: B<'_>) -> R<Value> {
    let st = b.get().await?;
    Ok(json!({"installed": olaf_automation::find_installed_browser().map(|x| x.label), "managed": olaf_automation::browser::find_managed(&st.paths.root).map(|x| x.label)}))
}
#[tauri::command]
pub async fn install_chromium(b: B<'_>, consent: bool) -> R<()> {
    let st = b.get().await?;
    olaf_automation::install_managed_chromium(consent, &st.node_path, &st.sidecar_dir, &st.paths.root).await.map(|_| ()).map_err(s)
}

// ---- data & diagnostics
#[tauri::command] pub async fn export_data(b: B<'_>, path: String) -> R<()> { b.get().await?.engine.export_user_data(std::path::Path::new(&path)).await.map_err(s) }
#[tauri::command] pub async fn delete_all_data(b: B<'_>, include_jobs: bool) -> R<()> { b.get().await?.engine.delete_all_user_data(include_jobs).await.map_err(s) }
#[tauri::command] pub async fn db_backup(b: B<'_>) -> R<String> { Ok(b.get().await?.pg.backup(5).await.map_err(s)?.to_string_lossy().into()) }
#[tauri::command] pub async fn db_backups(b: B<'_>) -> R<Vec<String>> { Ok(b.get().await?.pg.list_backups().map_err(s)?.into_iter().map(|p| p.to_string_lossy().into()).collect()) }
#[tauri::command] pub async fn list_notifications(b: B<'_>) -> R<Vec<repo::NotificationRow>> { repo::list_notifications(&b.get().await?.engine.pool, 50).await.map_err(s) }
#[tauri::command] pub async fn mark_notifications_read(b: B<'_>) -> R<()> { repo::mark_notifications_read(&b.get().await?.engine.pool).await.map_err(s) }
#[tauri::command]
pub async fn diagnostics(b: B<'_>) -> R<Value> {
    let st = b.get().await?;
    Ok(json!({"rss_kib": olaf_platform::rss_kib(), "version": env!("CARGO_PKG_VERSION"), "os": std::env::consts::OS, "pg_port": st.pg.port()}))
}

pub fn handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        startup_status, dashboard, list_jobs, shortlist_job, start_job_search, pause_search, resume_search, cancel_search,
        list_companies, add_company, add_company_url, set_company_enabled, delete_company, get_prefs, set_prefs, get_settings, set_settings,
        get_profile, save_profile, import_resume, tailor_job, list_resume_versions, compare_resume, save_edited_resume, export_resume,
        list_applications, set_application_status, mark_applied_myself, set_application_notes, prepare_application,
        list_samples, add_sample, add_sample_file, delete_sample, analyze_writing, get_writing_profile, save_writing_profile, delete_writing_dna,
        list_emails, generate_email, update_email, request_email_approval, follow_ups_due, prepare_follow_up,
        list_approvals, edit_email_approval, edit_answers, approve_and_execute, reject_approval,
        gmail_status, gmail_connect, gmail_disconnect, model_catalog, download_model, cancel_download, remove_model, select_model, import_model, unload_model,
        browser_status, install_chromium, export_data, delete_all_data, db_backup, db_backups, list_notifications, mark_notifications_read, diagnostics
    ]
}
