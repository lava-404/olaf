//! Resume Studio, email drafting and Writing DNA.
use crate::Engine;
use olaf_ai::dna::{self, WritingProfile};
use olaf_ai::email::{generate_email, EmailContext, EmailKind};
use olaf_ai::tailor::{tailor_resume, tailor_without_model, GroundingReport};
use olaf_core::resume::TailoredResume;
use olaf_core::{Error, Result};
use olaf_db::repo;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat { Pdf, Docx, Text }

impl Engine {
    /// Tailor the canonical profile to one job and store it as a new resume version (history is kept).
    /// Uses the local model when one is installed; otherwise the deterministic, model-free selector
    /// (flagged in the grounding report) so the feature never silently disappears.
    pub async fn tailor_for_job(&self, job_id: Uuid) -> Result<repo::ResumeVersionRow> {
        let job = repo::get_job(&self.pool, job_id).await?;
        let profile = self.profile().await?.ok_or_else(|| Error::Invalid("import or enter your profile first".into()))?;
        let (resume, report) = match tailor_resume(&*self.backend, &profile, &job.title, &job.company_name, &job.description_text).await {
            Ok(x) => x,
            Err(Error::NoModel) => {
                let mut r = GroundingReport { used_fallback: true, model: "none".into(), injection_signals: olaf_ai::injection::injection_signals(&job.description_text), ..Default::default() };
                r.rejected.push("no local model installed: bullets were selected by relevance and keep your original wording".into());
                (tailor_without_model(&profile, &job.title, &job.description_text), r)
            }
            Err(e) => return Err(e),
        };
        let original = self.ensure_original_version().await?;
        let row = repo::insert_resume_version(&self.pool, Some(job_id), Some(original.id), "tailored", &serde_json::to_value(&resume)?, Some(&serde_json::to_value(&report)?), Some(&report.model), false).await?;
        if let Some(app) = repo::application_for_job(&self.pool, job_id).await? { repo::set_application_fields(&self.pool, app.id, None, None, Some(row.id), None, None).await?; }
        Ok(row)
    }

    /// Snapshot of the canonical profile as the preserved "original" version (created once per profile version).
    pub(crate) async fn ensure_original_version(&self) -> Result<repo::ResumeVersionRow> {
        let (profile, ver) = repo::get_profile(&self.pool).await?.ok_or_else(|| Error::Invalid("no profile".into()))?;
        let marker = format!("profile-v{ver}");
        if let Some(v) = repo::get_setting::<Uuid>(&self.pool, &format!("original_version:{marker}")).await? { if let Ok(r) = repo::get_resume_version(&self.pool, v).await { return Ok(r); } }
        let as_resume = TailoredResume {
            contact: profile.contact.clone(), summary: profile.summary.clone(), education: profile.education.clone(),
            experience: profile.experience.iter().map(|e| olaf_core::resume::TailoredExperience { id: e.id.clone(), company: e.company.clone(), title: e.title.clone(), location: e.location.clone(), start: e.start.clone(), end: e.end.clone(), bullets: e.bullets.iter().map(|b| olaf_core::resume::TailoredBullet { source_id: b.id.clone(), text: b.text.clone(), rewritten: false }).collect() }).collect(),
            projects: profile.projects.iter().map(|p| olaf_core::resume::TailoredProject { id: p.id.clone(), name: p.name.clone(), url: p.url.clone(), technologies: p.technologies.clone(), bullets: p.bullets.iter().map(|b| olaf_core::resume::TailoredBullet { source_id: b.id.clone(), text: b.text.clone(), rewritten: false }).collect() }).collect(),
            skills: profile.skills.iter().map(|s| s.name.clone()).collect(), achievements: profile.achievements.iter().map(|a| a.text.clone()).collect(), certifications: profile.certifications.clone(), links: profile.links.clone(),
        };
        let row = repo::insert_resume_version(&self.pool, None, None, "original", &serde_json::to_value(&as_resume)?, None, None, false).await?;
        repo::set_setting(&self.pool, &format!("original_version:{marker}"), &row.id).await?;
        Ok(row)
    }

    /// Save the user's manual edits as a NEW version (the generated one is kept in history).
    pub async fn save_edited_resume(&self, version_id: Uuid, edited: &TailoredResume) -> Result<repo::ResumeVersionRow> {
        let base = repo::get_resume_version(&self.pool, version_id).await?;
        let r = repo::insert_resume_version(&self.pool, base.job_id, Some(base.id), "tailored", &serde_json::to_value(edited)?, base.grounding.as_ref(), base.model.as_deref(), true).await?;
        if let Some(j) = base.job_id { if let Some(app) = repo::application_for_job(&self.pool, j).await? { repo::set_application_fields(&self.pool, app.id, None, None, Some(r.id), None, None).await?; } }
        Ok(r)
    }

    pub fn resume_from_version(v: &repo::ResumeVersionRow) -> Result<TailoredResume> { Ok(serde_json::from_value(v.content.clone())?) }

    pub async fn export_resume(&self, version_id: Uuid, format: ExportFormat) -> Result<Vec<u8>> {
        let r = Self::resume_from_version(&repo::get_resume_version(&self.pool, version_id).await?)?;
        match format { ExportFormat::Pdf => olaf_docs::export_pdf(&r), ExportFormat::Docx => olaf_docs::export_docx(&r), ExportFormat::Text => Ok(olaf_core::resume::render_text(&r).into_bytes()) }
    }

    /// Original vs tailored, line by line.
    pub async fn compare_with_original(&self, version_id: Uuid) -> Result<Vec<olaf_docs::DiffLine>> {
        let v = repo::get_resume_version(&self.pool, version_id).await?;
        let original = match v.parent_id { Some(p) => repo::get_resume_version(&self.pool, p).await?, None => self.ensure_original_version().await? };
        let o = Self::resume_from_version(&original)?;
        Ok(olaf_docs::compare(&olaf_core::resume::render_text(&o), &Self::resume_from_version(&v)?))
    }

    // ------------------------------------------------------------ writing DNA

    pub async fn add_writing_sample(&self, source: &str, label: Option<&str>, content: &str) -> Result<repo::WritingSampleRow> {
        if content.trim().len() < 20 { return Err(Error::Invalid("sample is too short".into())); }
        if !matches!(source, "pasted" | "uploaded" | "gmail") { return Err(Error::Invalid("bad sample source".into())); }
        repo::add_writing_sample(&self.pool, source, label, content.trim()).await
    }

    /// Upload a writing sample file (PDF/DOCX/text); text is extracted locally.
    pub async fn add_writing_sample_file(&self, label: &str, bytes: &[u8]) -> Result<repo::WritingSampleRow> {
        let (_, text) = olaf_docs::extract_text(bytes)?;
        self.add_writing_sample("uploaded", Some(label), &text).await
    }

    /// (Re)generate the writing profile from all samples. Preserves the user's notes if they had edited it.
    pub async fn analyze_writing(&self) -> Result<WritingProfile> {
        let samples: Vec<String> = repo::list_writing_samples(&self.pool).await?.into_iter().map(|s| s.content).collect();
        let mut p = dna::analyze(&samples).map_err(Error::Invalid)?;
        if let Some((old, _)) = repo::get_writing_profile(&self.pool).await? { if let Ok(o) = serde_json::from_value::<WritingProfile>(old) { p.notes = o.notes; } }
        repo::save_writing_profile(&self.pool, &serde_json::to_value(&p)?, false).await?;
        Ok(p)
    }
    pub async fn writing_profile(&self) -> Result<Option<WritingProfile>> { Ok(repo::get_writing_profile(&self.pool).await?.and_then(|(v, _)| serde_json::from_value(v).ok())) }
    pub async fn save_writing_profile(&self, p: &WritingProfile) -> Result<()> { repo::save_writing_profile(&self.pool, &serde_json::to_value(p)?, true).await }
    pub async fn delete_writing_dna(&self) -> Result<()> { repo::delete_writing_dna(&self.pool).await }

    // ------------------------------------------------------------ email drafts

    /// Edit a draft (recipient/subject/body) before it is queued for approval.
    pub async fn update_email_draft(&self, email_id: Uuid, to: Option<&str>, subject: &str, body: &str) -> Result<repo::EmailRow> {
        if let Some(t) = to.filter(|t| !t.trim().is_empty()) { olaf_mail::OutgoingMessage { to: t.into(), subject: subject.into(), body: body.into(), ..Default::default() }.to_raw(None)?; }
        repo::update_email_draft(&self.pool, email_id, to.filter(|t| !t.trim().is_empty()), subject, body).await
    }

    /// Generate a draft. Writing DNA is used only if the user enabled it AND a profile exists.
    pub async fn generate_email(&self, job_id: Uuid, kind: EmailKind, recipient_name: Option<&str>, recipient_email: Option<&str>, attach_resume: Option<Uuid>) -> Result<repo::EmailRow> {
        let job = repo::get_job(&self.pool, job_id).await?;
        let profile = self.profile().await?.ok_or_else(|| Error::Invalid("import or enter your profile first".into()))?;
        let settings = self.app_settings().await?;
        let dna = if settings.writing_dna_enabled { self.writing_profile().await? } else { None };
        let ctx = EmailContext { profile: &profile, job_title: &job.title, company: &job.company_name, job_description: &job.description_text, recipient_name, recipient_role: None, kind, writing: dna.as_ref(), preset_style: &settings.communication_style, resume_attached: attach_resume.is_some() };
        let e = match generate_email(&*self.backend, &ctx).await {
            Ok(e) => e,
            Err(Error::NoModel) => {
                let (subject, body) = olaf_ai::email::template_email(&ctx);
                let text = format!("{}\n\n{}\n\n{}", olaf_ai::email::greeting(&ctx), body, olaf_ai::email::sign_off(&ctx));
                olaf_ai::email::GeneratedEmail { subject, body: text, style_source: if dna.is_some() { "writing_dna".into() } else { "preset".into() }, rejected: vec!["no local model installed: used a fill-in template built from your profile".into()], injection_signals: vec![], used_fallback: true, model: "none".into() }
            }
            Err(e) => return Err(e),
        };
        repo::insert_email(&self.pool, Some(job_id), kind.as_str(), recipient_email, &e.subject, &e.body, attach_resume, Some(&e.model)).await
    }
}
