use crate::browser::BrowserChoice;
use crate::mapping::{map_fields, FormField, Mapping, Unanswered};
use crate::sidecar::Sidecar;
use olaf_core::profile::Profile;
use olaf_core::status::{ApprovalKind, ApprovalStatus};
use olaf_core::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use uuid::Uuid;

/// Proof that the user approved THIS submit. Can only be built from an approval in the `Approved` state.
#[derive(Debug, Clone)]
pub struct ApprovedSubmit { approval_id: Uuid }

impl ApprovedSubmit {
    pub fn new(approval_id: Uuid, kind: ApprovalKind, status: ApprovalStatus) -> Result<Self> {
        if kind != ApprovalKind::SubmitApplication { return Err(Error::ApprovalRequired("approval is not for submitting an application".into())); }
        if status != ApprovalStatus::Approved { return Err(Error::ApprovalRequired(format!("approval is '{}', not approved", status.as_str()))); }
        Ok(Self { approval_id })
    }
    pub fn approval_id(&self) -> Uuid { self.approval_id }
}

#[derive(Debug, Clone, Serialize)]
pub struct Prepared {
    pub url: String,
    pub title: String,
    pub fields: Vec<FormField>,
    pub mapping: Mapping,
    /// What is actually in the form right now (read back from the page), for the approval preview.
    pub form_values: Vec<Value>,
    pub unanswered_required: Vec<Unanswered>,
    pub screenshot: Option<PathBuf>,
    pub applied_answers: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum PrepareOutcome {
    /// Form detected and filled; waiting for the user's approval. Nothing has been submitted.
    Ready(Box<Prepared>),
    /// A human must act (CAPTCHA/login). olaf never solves or bypasses these.
    NeedsHuman { reason: String, url: String },
    Unsupported { reason: String, url: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct SubmitResult { pub url: String, pub title: String, /// true only if the confirmation page text looks like a success message
    pub confirmed: bool, pub excerpt: String }

#[derive(Deserialize)]
struct Detect { fields: Vec<FormField>, captcha: bool, login: bool, #[serde(rename = "hasSubmit")] has_submit: bool, title: String, url: String }

pub struct FormSession { sidecar: Arc<Sidecar>, url: String }

impl FormSession {
    /// Open the application URL, detect the form and autofill from the verified profile. Never submits.
    /// `answers` maps a field LABEL to the user's own answer (used for questions olaf will not answer itself).
    pub async fn prepare(sidecar: &Arc<Sidecar>, browser: &BrowserChoice, headless: bool, url: &str, profile: &Profile, resume_pdf: Option<&Path>, answers: &HashMap<String, String>, screenshot: Option<&Path>) -> Result<(FormSession, PrepareOutcome)> {
        sidecar.request("launch", json!({"executablePath": browser.executable, "headless": headless})).await?;
        sidecar.request("open", json!({"url": url})).await?;
        let d: Detect = serde_json::from_value(sidecar.request("detect", json!({})).await?).map_err(|e| Error::Other(format!("bad detect result: {e}")))?;
        let session = FormSession { sidecar: sidecar.clone(), url: d.url.clone() };
        if d.captcha { return Ok((session, PrepareOutcome::NeedsHuman { reason: "captcha".into(), url: d.url })); }
        if d.login { return Ok((session, PrepareOutcome::NeedsHuman { reason: "login required".into(), url: d.url })); }
        if d.fields.is_empty() || !d.has_submit { return Ok((session, PrepareOutcome::Unsupported { reason: "no standard application form was found on this page".into(), url: d.url })); }

        let mut mapping = map_fields(&d.fields, profile);
        let mut values: Vec<Value> = mapping.fills.iter().map(|f| json!({"id": f.id, "value": f.value})).collect();
        let mut applied = 0;
        let mut still: Vec<Unanswered> = vec![];
        for u in std::mem::take(&mut mapping.unanswered) {
            match answers.get(&u.label) {
                Some(a) if u.kind != "file" => {
                    // Selecting from a list: the answer must match an option, never a guess.
                    let v = if u.options.is_empty() { Some(a.clone()) } else { u.options.iter().find(|o| o.value.eq_ignore_ascii_case(a) || o.label.eq_ignore_ascii_case(a)).map(|o| o.value.clone()) };
                    match v {
                        Some(v) if matches!(u.kind.as_str(), "radio") => { let target = u.options.iter().find(|o| o.value == v).and_then(|o| o.olaf_id.clone()).unwrap_or(u.id.clone()); values.push(json!({"id": target, "checked": true})); applied += 1; }
                        Some(v) if u.kind == "checkbox" => { values.push(json!({"id": u.id, "checked": v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("yes")})); applied += 1; }
                        Some(v) => { values.push(json!({"id": u.id, "value": v})); applied += 1; }
                        None => still.push(u),
                    }
                }
                _ => still.push(u),
            }
        }
        mapping.unanswered = still;
        if !values.is_empty() { sidecar.request("fill", json!({"values": values})).await?; }
        if let (Some(id), Some(p)) = (&mapping.resume_field, resume_pdf) { sidecar.request("upload", json!({"fieldId": id, "path": p})).await?; }
        let snap = sidecar.request("snapshot", json!({"screenshotPath": screenshot})).await?;
        let unanswered_required = mapping.unanswered.iter().filter(|u| u.required).cloned().collect();
        let prepared = Prepared { url: d.url, title: d.title, fields: d.fields, mapping, form_values: snap["values"].as_array().cloned().unwrap_or_default(), unanswered_required, screenshot: screenshot.map(Path::to_path_buf), applied_answers: applied };
        Ok((session, PrepareOutcome::Ready(Box::new(prepared))))
    }

    /// Submit. Consumes the session (a form can be submitted once) and requires `ApprovedSubmit`.
    pub async fn submit(self, approved: &ApprovedSubmit) -> Result<SubmitResult> {
        let token = Uuid::new_v4().to_string();
        self.sidecar.request("arm_submit", json!({"token": token})).await?;
        let r = self.sidecar.request("submit", json!({"token": token})).await?;
        let text = r["text"].as_str().unwrap_or("").to_string();
        tracing::info!(approval = %approved.approval_id(), "application form submitted");
        let t = text.to_lowercase();
        let confirmed = ["thank you", "thanks for applying", "application has been submitted", "application received", "successfully submitted", "we have received your application", "application submitted"].iter().any(|k| t.contains(k));
        Ok(SubmitResult { url: r["url"].as_str().unwrap_or(&self.url).to_string(), title: r["title"].as_str().unwrap_or("").to_string(), confirmed, excerpt: text })
    }
}
