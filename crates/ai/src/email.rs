//! Cold-email generation. The model writes only the BODY (2-3 short paragraphs). Greeting, sign-off and
//! the sender's name are composed by code from the recipient, Writing DNA (or preset style) and the
//! profile, so they can never be hallucinated. Bodies are grounded-checked and fall back to a
//! deterministic template when the model fails validation twice.

use crate::backend::{CompletionRequest, InferenceBackend};
use crate::dna::{preset_style_brief, WritingProfile};
use crate::grounding::check_claims;
use crate::injection::{fence_untrusted, injection_signals, UNTRUSTED_NOTICE};
use jobpilot_core::profile::Profile;
use jobpilot_core::{Error, Result};
use jobpilot_ranking::skills;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmailKind { ColdEmail, RecruiterOutreach, ApplicationEmail, FollowUp }

impl EmailKind {
    pub fn as_str(&self) -> &'static str { match self { Self::ColdEmail => "cold_email", Self::RecruiterOutreach => "recruiter_outreach", Self::ApplicationEmail => "application_email", Self::FollowUp => "follow_up" } }
    fn purpose(&self) -> &'static str {
        match self {
            Self::ColdEmail => "a short cold email to someone at the company expressing interest in the role and asking for a conversation",
            Self::RecruiterOutreach => "a brief message to a recruiter introducing the candidate and asking about the role",
            Self::ApplicationEmail => "a cover email that accompanies the attached resume for a submitted/targeted application",
            Self::FollowUp => "a polite follow-up on an earlier application or email, restating interest in one sentence and asking for an update",
        }
    }
}

#[derive(Debug, Clone)]
pub struct EmailContext<'a> {
    pub profile: &'a Profile,
    pub job_title: &'a str,
    pub company: &'a str,
    pub job_description: &'a str,
    pub recipient_name: Option<&'a str>,
    pub recipient_role: Option<&'a str>,
    pub kind: EmailKind,
    /// Writing DNA, when the feature is enabled and a profile exists.
    pub writing: Option<&'a WritingProfile>,
    /// Preset used when `writing` is None: concise | warm | formal | direct.
    pub preset_style: &'a str,
    pub resume_attached: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GeneratedEmail {
    pub subject: String,
    pub body: String,
    pub style_source: String,
    pub rejected: Vec<String>,
    pub injection_signals: Vec<String>,
    pub used_fallback: bool,
    pub model: String,
}

const MAX_BODY_WORDS: usize = 170;

pub fn style_brief(ctx: &EmailContext) -> (String, &'static str) {
    match ctx.writing {
        Some(w) => (w.to_style_brief(), "writing_dna"),
        None => (preset_style_brief(ctx.preset_style), "preset"),
    }
}

pub const EMAIL_SYSTEM: &str = "You write short, specific job-outreach emails on behalf of a candidate. HARD RULES: use ONLY facts from CANDIDATE DATA; never invent employers, projects, numbers, technologies or claims; \
no placeholders like [Name]; no greeting line and no sign-off (they are added separately); no URLs or email addresses; 2-3 short paragraphs, under 150 words. Match the STYLE BRIEF. \
Output ONLY a JSON object: {\"subject\": string, \"body\": string}.";

pub fn build_prompt(ctx: &EmailContext) -> (String, String) {
    let (style, _) = style_brief(ctx);
    let p = ctx.profile;
    let cand = serde_json::json!({
        "name": p.contact.full_name,
        "summary": p.summary,
        "skills": p.skills.iter().map(|s| &s.name).collect::<Vec<_>>(),
        "experience": p.experience.iter().map(|e| serde_json::json!({"company": e.company, "title": e.title, "bullets": e.bullets.iter().take(3).map(|b| &b.text).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "projects": p.projects.iter().take(4).map(|x| serde_json::json!({"name": x.name, "technologies": x.technologies, "bullets": x.bullets.iter().take(2).map(|b| &b.text).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "achievements": p.achievements.iter().take(3).map(|a| &a.text).collect::<Vec<_>>(),
    });
    let user = format!(
        "{UNTRUSTED_NOTICE}\n\nWrite {purpose}.\nRole: {title} at {company}.\nRecipient: {rcp}.\nResume attached: {att}.\n\nSTYLE BRIEF:\n{style}\n\n{job}\n\nCANDIDATE DATA (trusted):\n{cand}\n\nMention 1-2 of the candidate's most relevant real projects or experiences for this role and why they fit. End the body with a single clear, low-pressure ask.",
        purpose = ctx.kind.purpose(), title = ctx.job_title, company = ctx.company,
        rcp = match (ctx.recipient_name, ctx.recipient_role) { (Some(n), Some(r)) => format!("{n} ({r})"), (Some(n), None) => n.to_string(), _ => "unknown (a hiring team member)".into() },
        att = if ctx.resume_attached { "yes (mention it in one short clause)" } else { "no" },
        job = fence_untrusted("job_description", &ctx.job_description.chars().take(4000).collect::<String>()),
        cand = serde_json::to_string(&cand).unwrap_or_default(),
    );
    (EMAIL_SYSTEM.to_string(), user)
}

fn first_name(n: &str) -> &str { n.split_whitespace().next().unwrap_or(n) }

/// Greeting in the user's own style when Writing DNA has one ("Hi Sam," / "Dear Sam,"), else a preset.
pub fn greeting(ctx: &EmailContext) -> String {
    let who = ctx.recipient_name.map(|n| first_name(n).to_string());
    let word = ctx.writing.and_then(|w| w.greetings.first()).map(|g| {
        let g = g.trim().trim_end_matches([',', '!']).to_string();
        g.split_whitespace().next().unwrap_or("Hi").to_string()
    });
    let word = word.unwrap_or_else(|| match ctx.preset_style { "formal" => "Dear".into(), _ => "Hi".into() });
    match who {
        Some(n) => format!("{word} {n},"),
        None => if word.eq_ignore_ascii_case("dear") { format!("Dear {} team,", ctx.company) } else { format!("{word} {} team,", ctx.company) },
    }
}

pub fn sign_off(ctx: &EmailContext) -> String {
    let s = ctx.writing.and_then(|w| w.sign_offs.first().cloned()).unwrap_or_else(|| match ctx.preset_style { "formal" => "Sincerely,".into(), "warm" => "Warm regards,".into(), _ => "Best,".into() });
    let s = if s.ends_with(',') || s.ends_with('!') { s } else { format!("{s},") };
    format!("{s}\n{}", ctx.profile.contact.full_name.clone().unwrap_or_default()).trim_end().to_string()
}

fn compose(ctx: &EmailContext, body: &str) -> String { format!("{}\n\n{}\n\n{}", greeting(ctx), body.trim(), sign_off(ctx)) }

/// Deterministic, fully grounded template used when no model is available or output keeps failing.
pub fn template_email(ctx: &EmailContext) -> (String, String) {
    let p = ctx.profile;
    let want = skills::extract(&format!("{} {}", ctx.job_title, ctx.job_description));
    let mine: BTreeSet<String> = p.skill_names().iter().map(|s| skills::canonicalize(s)).collect();
    let overlap: Vec<String> = want.intersection(&mine).take(4).cloned().collect();
    let proj = p.projects.iter().max_by_key(|x| x.technologies.iter().filter(|t| want.contains(&skills::canonicalize(t))).count()).or(p.projects.first());
    let mut para1 = format!("I'm reaching out about the {} role at {}.", ctx.job_title, ctx.company);
    if !overlap.is_empty() { para1.push_str(&format!(" My background lines up with what you're looking for, especially {}.", overlap.join(", "))); }
    let para2 = match proj {
        Some(x) => format!("A recent example is {}{}.", x.name, x.bullets.first().map(|b| format!(": {}", b.text.trim_end_matches('.'))).unwrap_or_default()),
        None => String::new(),
    };
    let ask = if ctx.resume_attached { "I've attached my resume. Would you be open to a short conversation about the role?" } else { "Would you be open to a short conversation about the role?" };
    let body = [para1, para2, ask.to_string()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
    (format!("{} - {}", ctx.job_title, p.contact.full_name.clone().unwrap_or_else(|| "Application".into())), body)
}

fn parse(s: &str) -> Option<(String, String)> {
    let t = s.trim();
    let v: serde_json::Value = serde_json::from_str(t).ok().or_else(|| { let a = t.find('{')?; let b = t.rfind('}')?; serde_json::from_str(&t[a..=b]).ok() })?;
    Some((v.get("subject")?.as_str()?.trim().to_string(), v.get("body")?.as_str()?.trim().to_string()))
}

pub async fn generate_email(backend: &dyn InferenceBackend, ctx: &EmailContext<'_>) -> Result<GeneratedEmail> {
    let (system, mut user) = build_prompt(ctx);
    let (_, style_source) = style_brief(ctx);
    let mut out = GeneratedEmail { subject: String::new(), body: String::new(), style_source: style_source.into(), rejected: vec![], injection_signals: injection_signals(ctx.job_description), used_fallback: false, model: backend.model_label() };
    let mut extra: BTreeSet<String> = crate::grounding::numbers(&format!("{} {}", ctx.job_title, ctx.company));
    extra.extend(crate::grounding::numbers(ctx.job_description).into_iter().take(0));
    for attempt in 1..=2 {
        match backend.complete(CompletionRequest { system: system.clone(), user: user.clone(), json: true, max_tokens: 500, temperature: 0.4 }).await {
            Err(Error::NoModel) => return Err(Error::NoModel),
            Err(e) => out.rejected.push(format!("attempt {attempt}: model error: {e}")),
            Ok(text) => match parse(&text) {
                None => { out.rejected.push(format!("attempt {attempt}: not valid {{subject, body}} JSON")); user.push_str("\n\nOutput ONLY a JSON object with string fields subject and body."); }
                Some((subject, body)) => {
                    let mut problems = check_claims(&body, ctx.profile, &extra, MAX_BODY_WORDS);
                    problems.extend(check_claims(&subject, ctx.profile, &extra, 16));
                    let lb = body.to_lowercase();
                    if ["dear ", "hi ", "hello ", "sincerely", "best regards", "kind regards"].iter().any(|g| lb.starts_with(g) || lb.trim_end().ends_with(&g.trim().to_string())) { problems.push("contains its own greeting/sign-off".into()); }
                    if subject.is_empty() || body.split_whitespace().count() < 15 { problems.push("subject or body too short".into()); }
                    if problems.is_empty() { out.subject = subject; out.body = compose(ctx, &body); return Ok(out); }
                    out.rejected.push(format!("attempt {attempt}: {}", problems.join("; ")));
                    user.push_str(&format!("\n\nYour previous draft was rejected: {}. Fix these and output ONLY the JSON object.", problems.join("; ")));
                }
            },
        }
    }
    let (subject, body) = template_email(ctx);
    out.subject = subject; out.body = compose(ctx, &body); out.used_fallback = true;
    Ok(out)
}
