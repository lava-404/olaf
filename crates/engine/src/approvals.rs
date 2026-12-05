//! Applications, the approval inbox and the ONLY code that performs external actions.
use crate::Engine;
use chrono::{Duration, Utc};
use olaf_ai::email::EmailKind;
use olaf_automation::{browser, ApprovedSubmit, FormSession, PrepareOutcome};
use olaf_core::status::{ApplicationStatus, ApprovalKind, ApprovalStatus};
use olaf_core::{Error, Result};
use olaf_db::repo;
use olaf_mail::{Attachment, OutgoingMessage};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize)]
pub struct SubmitPreview { pub url: String, pub filled: Vec<Value>, pub screenshot: Option<String> }

#[derive(Debug, Clone, Serialize)]
pub struct PrepareReport {
    /// awaiting_approval | needs_answers | needs_human | unsupported
    pub outcome: String,
    pub detail: String,
    pub approval: Option<repo::ApprovalRow>,
}

impl Engine {
    // ------------------------------------------------------------ applications

    pub async fn track_job(&self, job_id: Uuid, status: ApplicationStatus) -> Result<repo::ApplicationRow> {
        let j = repo::get_job(&self.pool, job_id).await?;
        repo::ensure_application(&self.pool, job_id, status, j.score).await
    }

    pub async fn set_status(&self, app_id: Uuid, status: ApplicationStatus) -> Result<repo::ApplicationRow> {
        if status == ApplicationStatus::Applied { return Err(Error::ApprovalRequired("'applied' is set only by an executed approval, or by you via 'I applied myself'".into())); }
        repo::set_status_unchecked(&self.pool, app_id, status).await
    }

    pub async fn mark_applied_myself(&self, app_id: Uuid) -> Result<repo::ApplicationRow> { self.guard_not_duplicate(app_id).await?; repo::mark_applied_by_user(&self.pool, app_id).await }

    async fn guard_not_duplicate(&self, app_id: Uuid) -> Result<()> {
        let app = repo::get_application(&self.pool, app_id).await?;
        if repo::has_submitted_duplicate(&self.pool, &app.dedup_key, app_id).await? { return Err(Error::Conflict("you already applied to this role (possibly via another job board); duplicate applications are blocked".into())); }
        if app.status == "applied" { return Err(Error::Conflict("already applied".into())); }
        Ok(())
    }

    /// Tailored resume + cold-email draft for a shortlisted job (used by the workflow and the UI).
    pub(crate) async fn prepare_materials(&self, app_id: Uuid, job_id: Uuid) -> Result<()> {
        let v = self.tailor_for_job(job_id).await?;
        let e = self.generate_email(job_id, EmailKind::ColdEmail, None, None, Some(v.id)).await?;
        repo::set_application_fields(&self.pool, app_id, None, None, Some(v.id), Some(e.id), None).await?;
        if let Some(d) = repo::list_documents(&self.pool, Some("original_resume")).await?.first() { repo::set_original_resume(&self.pool, app_id, d.id).await?; }
        Ok(())
    }

    fn resume_file_name(name: Option<&str>) -> String {
        let n: String = name.unwrap_or("Resume").chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
        format!("{n}_Resume.pdf")
    }

    // ------------------------------------------------------------ form preparation

    /// Open the application page, detect and autofill the form, and queue what the user must review.
    /// Nothing is submitted here. `answers` are the user's own answers keyed by question label.
    pub async fn prepare_application(&self, app_id: Uuid, answers: &HashMap<String, String>) -> Result<PrepareReport> {
        self.guard_not_duplicate(app_id).await?;
        let app = repo::get_application(&self.pool, app_id).await?;
        let job = repo::get_job(&self.pool, app.job_id).await?;
        let profile = self.profile().await?.ok_or_else(|| Error::Invalid("import or enter your profile first".into()))?;
        let settings = self.app_settings().await?;
        let version = match app.tailored_resume_id { Some(v) => repo::get_resume_version(&self.pool, v).await?, None => self.tailor_for_job(job.id).await? };
        let pdf = olaf_docs::export_pdf(&Self::resume_from_version(&version)?)?;
        let dir = self.cfg.paths.documents().join("uploads").join(app_id.to_string());
        std::fs::create_dir_all(&dir)?;
        let pdf_path = dir.join(Self::resume_file_name(profile.contact.full_name.as_deref()));
        crate::write_private(&pdf_path, &pdf)?;
        let shot = dir.join("preview.png");
        let browser = match &self.cfg.browser { Some(b) => b.clone(), None => browser::choose(settings.browser_preference, &self.cfg.paths.root).ok_or_else(|| Error::Other("no browser available: install Chrome/Edge/Chromium, or download the app-managed Chromium in Settings".into()))? };

        repo::set_application_fields(&self.pool, app_id, None, None, None, None, Some("not_started")).await?;
        repo::set_status_unchecked(&self.pool, app_id, ApplicationStatus::Preparing).await?;
        let prep = FormSession::prepare(&self.sidecar, &browser, self.cfg.headless, &job.apply_url, &profile, Some(&pdf_path), answers, Some(&shot)).await;
        let (session, outcome) = match prep { Ok(x) => x, Err(e) => { repo::set_application_fields(&self.pool, app_id, None, None, None, None, Some("failed")).await?; self.sidecar.shutdown().await; return Err(e); } };
        match outcome {
            PrepareOutcome::NeedsHuman { reason, url } => {
                self.sidecar.shutdown().await;
                repo::set_application_fields(&self.pool, app_id, None, None, None, None, Some("unsupported")).await?;
                self.notify("action_needed", "Manual step needed", &format!("{} at {} requires you ({reason}). Open the page yourself to continue.", job.title, job.company_name), "/applications").await;
                Ok(PrepareReport { outcome: "needs_human".into(), detail: format!("{reason}: {url}"), approval: None })
            }
            PrepareOutcome::Unsupported { reason, .. } => {
                self.sidecar.shutdown().await;
                repo::set_application_fields(&self.pool, app_id, None, None, None, None, Some("unsupported")).await?;
                Ok(PrepareReport { outcome: "unsupported".into(), detail: reason, approval: None })
            }
            PrepareOutcome::Ready(p) => {
                if !p.unanswered_required.is_empty() {
                    // The user must answer these themselves; olaf never guesses.
                    self.sidecar.shutdown().await;
                    let qs: Vec<Value> = p.unanswered_required.iter().map(|u| json!({"label": u.label, "sensitive": u.sensitive, "kind": u.kind, "options": u.options.iter().map(|o| &o.label).collect::<Vec<_>>(), "reason": u.reason})).collect();
                    let payload = json!({"application_id": app_id, "questions": qs, "answers": answers});
                    let ap = match repo::find_open_approval(&self.pool, app_id, ApprovalKind::SensitiveAnswer).await? {
                        Some(a) => repo::update_approval_payload(&self.pool, a.id, &payload).await?,
                        None => repo::create_approval(&self.pool, ApprovalKind::SensitiveAnswer, Some(app_id), Some(job.id), &format!("Answer {} question(s) for {} at {}", qs.len(), job.title, job.company_name), &payload, &format!("answers:{}", Uuid::new_v4())).await?,
                    };
                    self.notify("approval_needed", "Your answers are needed", &format!("{} at {}", job.title, job.company_name), "/approvals").await;
                    return Ok(PrepareReport { outcome: "needs_answers".into(), detail: format!("{} required question(s) need your answer", qs.len()), approval: Some(ap) });
                }
                let hash = hex::encode(Sha256::digest(serde_json::to_vec(&json!({"f": p.fields.iter().map(|f| (&f.id, &f.label)).collect::<Vec<_>>(), "v": p.form_values}))?));
                let payload = json!({
                    "application_id": app_id, "url": p.url, "answers": answers, "fields_hash": hash,
                    "preview": SubmitPreview { url: p.url.clone(), filled: p.form_values.clone(), screenshot: p.screenshot.as_ref().map(|s| s.to_string_lossy().into()) },
                    "left_blank": p.mapping.unanswered.iter().map(|u| &u.label).collect::<Vec<_>>(),
                    "resume_file": pdf_path.file_name().map(|f| f.to_string_lossy().to_string()),
                });
                let ap = match repo::find_open_approval(&self.pool, app_id, ApprovalKind::SubmitApplication).await? {
                    Some(a) if a.status == "pending" => repo::update_approval_payload(&self.pool, a.id, &payload).await?,
                    _ => repo::create_approval(&self.pool, ApprovalKind::SubmitApplication, Some(app_id), Some(job.id), &format!("Submit application: {} at {}", job.title, job.company_name), &payload, &format!("submit:{app_id}:{}", Uuid::new_v4())).await?,
                };
                self.sessions.lock().await.insert(ap.id, session);
                repo::set_application_fields(&self.pool, app_id, None, None, None, None, Some("awaiting_approval")).await?;
                repo::set_status_unchecked(&self.pool, app_id, ApplicationStatus::AwaitingApproval).await?;
                self.notify("approval_needed", "Application ready for your approval", &format!("{} at {}", job.title, job.company_name), "/approvals").await;
                Ok(PrepareReport { outcome: "awaiting_approval".into(), detail: "form filled; review and approve to submit".into(), approval: Some(ap) })
            }
        }
    }

    // ------------------------------------------------------------ email approvals

    /// Put a draft into the approval inbox. Validates the recipient up front.
    pub async fn request_email_approval(&self, email_id: Uuid) -> Result<repo::ApprovalRow> {
        let e = repo::get_email(&self.pool, email_id).await?;
        if e.status != "draft" && e.status != "pending_approval" { return Err(Error::Conflict(format!("email is already {}", e.status))); }
        let to = e.to_addr.clone().filter(|t| !t.trim().is_empty()).ok_or_else(|| Error::Invalid("add a recipient address before requesting approval".into()))?;
        OutgoingMessage { to: to.clone(), subject: e.subject.clone(), body: e.body.clone(), ..Default::default() }.to_raw(None)?;
        if let Some(a) = repo::find_open_email_approval(&self.pool, email_id).await? { return Ok(a); }
        repo::set_email_status(&self.pool, email_id, "pending_approval", None, None, None).await?;
        let job = match e.job_id { Some(j) => Some(repo::get_job(&self.pool, j).await?), None => None };
        let title = format!("Send email to {to}{}", job.as_ref().map(|j| format!(" ({} at {})", j.title, j.company_name)).unwrap_or_default());
        let ap = repo::create_approval(&self.pool, ApprovalKind::SendEmail, None, e.job_id, &title, &json!({"email_id": email_id, "to": to, "subject": e.subject, "body": e.body, "attach_resume_id": e.attach_resume_id}), &format!("email:{email_id}:{}", Uuid::new_v4())).await?;
        self.notify("approval_needed", "Email ready for review", &title, "/approvals").await;
        Ok(ap)
    }

    /// Edit a pending email approval (recipient, subject, body). The email row and payload stay in sync.
    pub async fn edit_email_approval(&self, approval_id: Uuid, to: &str, subject: &str, body: &str) -> Result<repo::ApprovalRow> {
        let a = repo::get_approval(&self.pool, approval_id).await?;
        if a.kind != "send_email" { return Err(Error::Invalid("not an email approval".into())); }
        let email_id: Uuid = a.payload["email_id"].as_str().and_then(|s| s.parse().ok()).ok_or_else(|| Error::Invalid("approval has no email".into()))?;
        OutgoingMessage { to: to.into(), subject: subject.into(), body: body.into(), ..Default::default() }.to_raw(None)?;
        repo::update_email_draft(&self.pool, email_id, Some(to), subject, body).await?;
        let mut p = a.payload.clone(); p["to"] = json!(to); p["subject"] = json!(subject); p["body"] = json!(body);
        repo::update_approval_payload(&self.pool, approval_id, &p).await
    }

    /// Set the answers for a pending `sensitive_answer` approval.
    pub async fn edit_answers(&self, approval_id: Uuid, answers: &HashMap<String, String>) -> Result<repo::ApprovalRow> {
        let a = repo::get_approval(&self.pool, approval_id).await?;
        if a.kind != "sensitive_answer" { return Err(Error::Invalid("not an answers approval".into())); }
        let mut p = a.payload.clone(); p["answers"] = json!(answers);
        repo::update_approval_payload(&self.pool, approval_id, &p).await
    }

    // ------------------------------------------------------------ decisions & execution

    pub async fn approvals(&self, status: Option<ApprovalStatus>) -> Result<Vec<repo::ApprovalRow>> { repo::list_approvals(&self.pool, status, 200).await }

    pub async fn reject(&self, id: Uuid) -> Result<repo::ApprovalRow> {
        let a = repo::decide_approval(&self.pool, id, false).await?;
        self.release_session(id).await;
        if let (Some(app), "submit_application" | "sensitive_answer") = (a.application_id, a.kind.as_str()) { let _ = repo::set_status_unchecked(&self.pool, app, ApplicationStatus::Shortlisted).await; }
        if a.kind == "send_email" { if let Some(e) = a.payload["email_id"].as_str().and_then(|s| s.parse().ok()) { let _ = repo::set_email_status(&self.pool, e, "draft", None, None, None).await; } }
        let _ = repo::audit(&self.pool, "approval_rejected", &json!({"approval": id, "kind": a.kind})).await;
        Ok(a)
    }

    pub async fn cancel_approval(&self, id: Uuid) -> Result<()> { self.release_session(id).await; repo::cancel_approval(&self.pool, id).await }

    async fn release_session(&self, id: Uuid) {
        let mut s = self.sessions.lock().await;
        s.remove(&id);
        if s.is_empty() { drop(s); self.sidecar.shutdown().await; }
    }

    /// pending -> approved. Does not perform the action.
    pub async fn approve(&self, id: Uuid) -> Result<repo::ApprovalRow> {
        let a = repo::get_approval(&self.pool, id).await?;
        if a.kind == "send_email" && a.payload["to"].as_str().map(|t| t.trim().is_empty()).unwrap_or(true) { return Err(Error::Invalid("recipient is missing".into())); }
        if a.kind == "sensitive_answer" {
            let answers = a.payload["answers"].as_object().cloned().unwrap_or_default();
            let missing: Vec<&str> = a.payload["questions"].as_array().into_iter().flatten().filter_map(|q| q["label"].as_str()).filter(|l| answers.get(*l).and_then(|v| v.as_str()).map(|v| v.trim().is_empty()).unwrap_or(true)).collect();
            if !missing.is_empty() { return Err(Error::Invalid(format!("answer these first: {}", missing.join("; ")))); }
        }
        let a = repo::decide_approval(&self.pool, id, true).await?;
        let _ = repo::audit(&self.pool, "approval_approved", &json!({"approval": id, "kind": a.kind})).await;
        Ok(a)
    }

    pub async fn approve_and_execute(&self, id: Uuid) -> Result<repo::ApprovalRow> { self.approve(id).await?; self.execute(id).await }

    /// Perform the approved external action exactly once.
    pub async fn execute(&self, id: Uuid) -> Result<repo::ApprovalRow> {
        let a = repo::get_approval(&self.pool, id).await?;
        let status = ApprovalStatus::parse(&a.status).ok_or_else(|| Error::Invalid("bad status".into()))?;
        if status != ApprovalStatus::Approved { return Err(Error::ApprovalRequired(format!("approval is '{}'; only approved actions can run", a.status))); }
        let kind = ApprovalKind::parse(&a.kind).ok_or_else(|| Error::Invalid("bad kind".into()))?;
        let res = match kind {
            ApprovalKind::SendEmail => self.exec_send_email(&a).await,
            ApprovalKind::SubmitApplication => self.exec_submit(&a, status).await,
            ApprovalKind::SensitiveAnswer => self.exec_answers(&a).await,
            ApprovalKind::ShareProfileData => Err(Error::Invalid("no workflow uses this approval kind yet".into())),
        };
        match res {
            Ok(result) => {
                // Some actions must finalize the approval themselves (the DB gate for "applied" needs an executed approval first).
                let row = if result["already_finalized"] == json!(true) { repo::get_approval(&self.pool, id).await? } else { repo::finish_approval(&self.pool, id, true, &result).await? }; let _ = repo::audit(&self.pool, "approval_executed", &json!({"approval": id, "kind": a.kind})).await; Ok(row) }
            Err(e) => {
                let _ = repo::finish_approval(&self.pool, id, false, &json!({"error": e.to_string()})).await;
                let _ = repo::audit(&self.pool, "approval_failed", &json!({"approval": id, "kind": a.kind})).await;
                self.notify("error", "Action failed", &e.to_string(), "/approvals").await;
                Err(e)
            }
        }
    }

    async fn exec_send_email(&self, a: &repo::ApprovalRow) -> Result<Value> {
        let email_id: Uuid = a.payload["email_id"].as_str().and_then(|s| s.parse().ok()).ok_or_else(|| Error::Invalid("approval has no email".into()))?;
        let e = repo::get_email(&self.pool, email_id).await?;
        if e.status == "sent" { return Err(Error::Conflict("this email was already sent".into())); }
        let gmail = self.gmail.as_ref().filter(|g| g.oauth().is_connected()).ok_or_else(|| Error::Other("Gmail is not connected: connect it in Email & Outreach".into()))?;
        let to = e.to_addr.clone().ok_or_else(|| Error::Invalid("recipient missing".into()))?;
        let mut attachments = vec![];
        if let Some(v) = e.attach_resume_id {
            let r = Self::resume_from_version(&repo::get_resume_version(&self.pool, v).await?)?;
            attachments.push(Attachment { filename: Self::resume_file_name(r.contact.full_name.as_deref()), mime: "application/pdf".into(), bytes: olaf_docs::export_pdf(&r)? });
        }
        match gmail.send(&OutgoingMessage { to, subject: e.subject.clone(), body: e.body.clone(), attachments, in_reply_to: None }, None).await {
            Ok(sent) => {
                repo::set_email_status(&self.pool, email_id, "sent", Some(&sent.id), Some(&sent.thread_id), None).await?;
                self.notify("email_sent", "Email sent", &e.subject, "/email").await;
                Ok(json!({"gmail_message_id": sent.id, "thread_id": sent.thread_id}))
            }
            Err(err) => { repo::set_email_status(&self.pool, email_id, "failed", None, None, Some(&err.to_string())).await?; Err(err) }
        }
    }

    async fn exec_submit(&self, a: &repo::ApprovalRow, status: ApprovalStatus) -> Result<Value> {
        let app_id = a.application_id.ok_or_else(|| Error::Invalid("approval has no application".into()))?;
        self.guard_not_duplicate(app_id).await?;
        let session = self.sessions.lock().await.remove(&a.id);
        let session = match session {
            Some(s) => s,
            None => {
                // App restarted since preparation: rebuild the form with the same answers and make sure it is unchanged.
                let answers: HashMap<String, String> = serde_json::from_value(a.payload["answers"].clone()).unwrap_or_default();
                let rep = self.prepare_application_for_execution(app_id, &answers, a.payload["fields_hash"].as_str().unwrap_or("")).await?;
                rep
            }
        };
        let approved = ApprovedSubmit::new(a.id, ApprovalKind::SubmitApplication, status)?;
        let r = session.submit(&approved).await;
        self.sidecar.shutdown().await;
        let r = r?;
        repo::set_application_fields(&self.pool, app_id, None, Some(Some(Utc::now() + Duration::days(7))), None, None, Some("submitted")).await?;
        // The click happened: record it. Only a confirmation page makes the status 'applied'.
        let job = repo::get_job(&self.pool, repo::get_application(&self.pool, app_id).await?.job_id).await?;
        if r.confirmed {
            // finish_approval runs after this fn returns, but the DB gate needs an executed approval: mark it now.
            repo::finish_approval(&self.pool, a.id, true, &json!({"confirmed": true, "url": r.url, "excerpt": r.excerpt})).await?;
            repo::set_application_status(&self.pool, app_id, ApplicationStatus::Applied).await?;
            self.notify("submitted", "Application submitted", &format!("{} at {}", job.title, job.company_name), "/applications").await;
            return Ok(json!({"confirmed": true, "already_finalized": true}));
        }
        self.notify("action_needed", "Please verify your application", &format!("{} at {}: the site did not show a confirmation. Check your email or the site, then mark it applied.", job.title, job.company_name), "/applications").await;
        Ok(json!({"confirmed": false, "url": r.url, "excerpt": r.excerpt}))
    }

    async fn prepare_application_for_execution(&self, app_id: Uuid, answers: &HashMap<String, String>, expected_hash: &str) -> Result<FormSession> {
        let rep = self.prepare_application(app_id, answers).await?;
        let ap = rep.approval.ok_or_else(|| Error::Other(format!("the form can no longer be prepared automatically ({})", rep.detail)))?;
        if rep.outcome != "awaiting_approval" { self.cancel_approval(ap.id).await?; return Err(Error::Conflict("the form now needs different answers; review it again".into())); }
        let new_hash = ap.payload["fields_hash"].as_str().unwrap_or("").to_string();
        let session = self.sessions.lock().await.remove(&ap.id).ok_or_else(|| Error::Other("session lost".into()))?;
        let _ = repo::cancel_approval(&self.pool, ap.id).await;
        if new_hash != expected_hash { self.sidecar.shutdown().await; return Err(Error::Conflict("the application form changed since you reviewed it; prepare it again".into())); }
        Ok(session)
    }

    async fn exec_answers(&self, a: &repo::ApprovalRow) -> Result<Value> {
        let app_id = a.application_id.ok_or_else(|| Error::Invalid("approval has no application".into()))?;
        let answers: HashMap<String, String> = serde_json::from_value(a.payload["answers"].clone()).unwrap_or_default();
        let missing: Vec<&str> = a.payload["questions"].as_array().into_iter().flatten().filter_map(|q| q["label"].as_str()).filter(|l| answers.get(*l).map(|v| v.trim().is_empty()).unwrap_or(true)).collect();
        if !missing.is_empty() { return Err(Error::Invalid(format!("still unanswered: {}", missing.join("; ")))); }
        // finish this approval first (answers recorded), then continue with the form.
        repo::finish_approval(&self.pool, a.id, true, &json!({"answered": answers.len()})).await?;
        let rep = self.prepare_application(app_id, &answers).await?;
        Ok(json!({"already_finalized": true, "next": rep.outcome, "approval": rep.approval.map(|x| x.id)}))
    }

    // ------------------------------------------------------------ follow-ups

    pub async fn follow_ups_due(&self) -> Result<Vec<repo::ApplicationRow>> { repo::applications_needing_follow_up(&self.pool, 7).await }

    /// Draft a polite follow-up (never sent without approval) and schedule the next check.
    pub async fn prepare_follow_up(&self, app_id: Uuid, recipient_email: Option<&str>) -> Result<repo::EmailRow> {
        let app = repo::get_application(&self.pool, app_id).await?;
        let e = self.generate_email(app.job_id, EmailKind::FollowUp, None, recipient_email, app.tailored_resume_id).await?;
        repo::set_application_fields(&self.pool, app_id, None, Some(Some(Utc::now() + Duration::days(7))), None, None, None).await?;
        Ok(e)
    }

    // ------------------------------------------------------------ data control

    pub async fn export_user_data(&self, path: &std::path::Path) -> Result<()> {
        let v = repo::export_all(&self.pool).await?;
        crate::write_private(path, serde_json::to_string_pretty(&v)?.as_bytes())
    }

    /// Delete personal data from the database AND the stored files (uploads, exported resumes).
    pub async fn delete_all_user_data(&self, include_jobs: bool) -> Result<()> {
        repo::delete_all_user_data(&self.pool, include_jobs).await?;
        let _ = std::fs::remove_dir_all(self.cfg.paths.documents());
        self.sessions.lock().await.clear();
        self.sidecar.shutdown().await;
        Ok(())
    }

    pub async fn disconnect_gmail(&self) -> Result<()> { match &self.gmail { Some(g) => g.oauth().disconnect().await, None => Ok(()) } }
}
