//! Resume tailoring. The model may only SELECT, ORDER and lightly REPHRASE existing profile bullets;
//! structural facts (employers, titles, dates, degrees, certifications, contact) are copied by code.
//! Every rewrite passes `grounding::check_rewrite`; failures fall back to the user's original text.

use crate::backend::{CompletionRequest, InferenceBackend};
use crate::grounding::{check_claims, check_rewrite, profile_corpus};
use crate::injection::{fence_untrusted, injection_signals, UNTRUSTED_NOTICE};
use jobpilot_core::profile::*;
use jobpilot_core::{Error, Result};
use jobpilot_ranking::skills;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

pub use jobpilot_core::resume::*;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct GroundingReport {
    pub accepted_rewrites: usize,
    pub rejected: Vec<String>,
    pub injection_signals: Vec<String>,
    pub used_fallback: bool,
    pub attempts: u32,
    pub model: String,
}

const MAX_BULLETS: usize = 5;
const MAX_PROJECTS: usize = 4;
const MAX_JOB_CHARS: usize = 6000;

pub const TAILOR_SYSTEM: &str = "You tailor a candidate's resume to a job by SELECTING and ORDERING the candidate's existing bullet points and lightly rephrasing them to use the job's vocabulary. \
HARD RULES: (1) Only use bullet/skill/project IDs from the candidate data. (2) A rephrased bullet may not add any new fact, number, technology, employer, metric or claim that is not in its original bullet. \
(3) If unsure, copy the original text exactly. (4) Output ONLY one JSON object, no prose.";

fn profile_for_prompt(p: &Profile) -> Value {
    serde_json::json!({
        "experience": p.experience.iter().map(|e| serde_json::json!({"id": e.id, "company": e.company, "title": e.title, "bullets": e.bullets.iter().map(|b| serde_json::json!({"id": b.id, "text": b.text})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "projects": p.projects.iter().map(|x| serde_json::json!({"id": x.id, "name": x.name, "technologies": x.technologies, "bullets": x.bullets.iter().map(|b| serde_json::json!({"id": b.id, "text": b.text})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "skills": p.skills.iter().map(|s| serde_json::json!({"id": s.id, "name": s.name})).collect::<Vec<_>>(),
        "achievements": p.achievements.iter().map(|a| serde_json::json!({"id": a.id, "text": a.text})).collect::<Vec<_>>(),
    })
}

pub fn build_prompt(p: &Profile, job_title: &str, company: &str, job_description: &str) -> (String, String) {
    let jd: String = job_description.chars().take(MAX_JOB_CHARS).collect();
    let user = format!(
        "{UNTRUSTED_NOTICE}\n\nTarget role: {job_title} at {company}\n\n{job}\n\nCANDIDATE DATA (trusted, JSON):\n{profile}\n\n\
Return JSON exactly like:\n{{\"summary\": string|null (<=60 words, only facts from candidate data),\n \"skill_ids\": [ids most relevant first],\n \"experience\": [{{\"id\": experience id, \"bullets\": [{{\"source_id\": bullet id, \"text\": rephrased or identical text}}]}}],\n \"projects\": [{{\"id\": project id, \"bullets\": [{{\"source_id\": bullet id, \"text\": ...}}]}}] (max {MAX_PROJECTS}),\n \"achievement_ids\": [ids]}}\nKeep at most {MAX_BULLETS} bullets per entry, most relevant first.",
        job = fence_untrusted("job_description", &jd),
        profile = serde_json::to_string(&profile_for_prompt(p)).unwrap_or_default(),
    );
    (TAILOR_SYSTEM.to_string(), user)
}

fn find_bullet<'a>(bullets: &'a [Bullet], id: &str) -> Option<&'a Bullet> { bullets.iter().find(|b| b.id == id) }

fn tailored_bullets(raw: Option<&Value>, source: &[Bullet], entry_skills: &BTreeSet<String>, corpus: &str, report: &mut GroundingReport) -> Vec<TailoredBullet> {
    let mut out: Vec<TailoredBullet> = vec![];
    for b in raw.and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        if out.len() >= MAX_BULLETS { break; }
        let Some(id) = b.get("source_id").and_then(|x| x.as_str()) else { report.rejected.push("bullet without source_id dropped".into()); continue };
        let Some(orig) = find_bullet(source, id) else { report.rejected.push(format!("unknown bullet id '{id}' dropped")); continue };
        if out.iter().any(|t| t.source_id == id) { continue; }
        let text = b.get("text").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        if text == orig.text.trim() || text.is_empty() {
            out.push(TailoredBullet { source_id: id.into(), text: orig.text.clone(), rewritten: false });
            continue;
        }
        let problems = check_rewrite(&orig.text, &text, entry_skills, corpus);
        if problems.is_empty() {
            report.accepted_rewrites += 1;
            out.push(TailoredBullet { source_id: id.into(), text, rewritten: true });
        } else {
            report.rejected.push(format!("rewrite of '{id}' rejected ({}); original kept", problems.join("; ")));
            out.push(TailoredBullet { source_id: id.into(), text: orig.text.clone(), rewritten: false });
        }
    }
    if out.is_empty() {
        out = source.iter().take(3).map(|b| TailoredBullet { source_id: b.id.clone(), text: b.text.clone(), rewritten: false }).collect();
    }
    out
}

/// Validate model JSON against the profile and assemble the resume. Pure and deterministic.
pub fn assemble(profile: &Profile, raw: &Value, report: &mut GroundingReport) -> TailoredResume {
    let corpus = profile_corpus(profile);
    // --- experience: ALL employment is kept (truthful history); the model only chooses bullets/order within it.
    let raw_exp = raw.get("experience").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut experience = vec![];
    for e in &profile.experience {
        let entry_skills: BTreeSet<String> = e.bullets.iter().flat_map(|b| skills::extract(&b.text)).collect();
        let r = raw_exp.iter().find(|x| x.get("id").and_then(|i| i.as_str()) == Some(e.id.as_str()));
        experience.push(TailoredExperience {
            id: e.id.clone(), company: e.company.clone(), title: e.title.clone(), location: e.location.clone(), start: e.start.clone(), end: e.end.clone(),
            bullets: tailored_bullets(r.and_then(|x| x.get("bullets")), &e.bullets, &entry_skills, &corpus, report),
        });
    }
    for r in &raw_exp {
        let id = r.get("id").and_then(|i| i.as_str()).unwrap_or("?");
        if !profile.experience.iter().any(|e| e.id == id) { report.rejected.push(format!("unknown experience id '{id}' dropped")); }
    }
    // --- projects: model picks and orders up to MAX_PROJECTS; if it picks none, keep first 3.
    let raw_proj = raw.get("projects").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut projects = vec![];
    for r in &raw_proj {
        if projects.len() >= MAX_PROJECTS { break; }
        let id = r.get("id").and_then(|i| i.as_str()).unwrap_or("");
        let Some(p) = profile.projects.iter().find(|p| p.id == id) else { report.rejected.push(format!("unknown project id '{id}' dropped")); continue };
        if projects.iter().any(|x: &TailoredProject| x.id == p.id) { continue; }
        let mut allowed: BTreeSet<String> = p.technologies.iter().map(|t| skills::canonicalize(t)).collect();
        allowed.extend(p.bullets.iter().flat_map(|b| skills::extract(&b.text)));
        projects.push(TailoredProject { id: p.id.clone(), name: p.name.clone(), url: p.url.clone(), technologies: p.technologies.clone(), bullets: tailored_bullets(r.get("bullets"), &p.bullets, &allowed, &corpus, report) });
    }
    if projects.is_empty() {
        for p in profile.projects.iter().take(3) {
            projects.push(TailoredProject { id: p.id.clone(), name: p.name.clone(), url: p.url.clone(), technologies: p.technologies.clone(), bullets: p.bullets.iter().take(MAX_BULLETS).map(|b| TailoredBullet { source_id: b.id.clone(), text: b.text.clone(), rewritten: false }).collect() });
        }
    }
    // --- skills: ids -> verified names only; append the rest of the profile skills after the selected ones.
    let mut skill_names: Vec<String> = vec![];
    for id in raw.get("skill_ids").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        let id = id.as_str().unwrap_or("");
        match profile.skills.iter().find(|s| s.id == id) {
            Some(s) => { if !skill_names.contains(&s.name) { skill_names.push(s.name.clone()); } }
            None => report.rejected.push(format!("unknown skill id '{id}' dropped (skills cannot be invented)")),
        }
    }
    for s in &profile.skills { if !skill_names.contains(&s.name) { skill_names.push(s.name.clone()); } }
    // --- achievements
    let mut achievements = vec![];
    for id in raw.get("achievement_ids").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        let id = id.as_str().unwrap_or("");
        match profile.achievements.iter().find(|a| a.id == id) { Some(a) => achievements.push(a.text.clone()), None => report.rejected.push(format!("unknown achievement id '{id}' dropped")) }
    }
    if achievements.is_empty() { achievements = profile.achievements.iter().take(3).map(|a| a.text.clone()).collect(); }
    // --- summary
    let summary = match raw.get("summary").and_then(|s| s.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => {
            let problems = check_claims(s, profile, &BTreeSet::new(), 70);
            if problems.is_empty() { Some(s.to_string()) } else { report.rejected.push(format!("generated summary rejected ({}); profile summary used", problems.join("; "))); profile.summary.clone() }
        }
        None => profile.summary.clone(),
    };
    TailoredResume { contact: profile.contact.clone(), summary, education: profile.education.clone(), experience, projects, skills: skill_names, achievements, certifications: profile.certifications.clone(), links: profile.links.clone() }
}

/// Model-free tailoring: keep original wording, pick the bullets that overlap most with the job.
pub fn tailor_without_model(profile: &Profile, job_title: &str, job_description: &str) -> TailoredResume {
    let want = skills::extract(&format!("{job_title} {job_description}"));
    let jd_l = job_description.to_lowercase();
    let rank = |b: &Bullet| -> usize {
        let have = skills::extract(&b.text);
        have.intersection(&want).count() * 3 + b.text.split_whitespace().filter(|w| w.len() > 5 && jd_l.contains(&w.to_lowercase())).count()
    };
    let pick = |bs: &[Bullet]| -> Vec<TailoredBullet> {
        let mut v: Vec<&Bullet> = bs.iter().collect();
        v.sort_by_key(|b| std::cmp::Reverse(rank(b)));
        v.into_iter().take(MAX_BULLETS).map(|b| TailoredBullet { source_id: b.id.clone(), text: b.text.clone(), rewritten: false }).collect()
    };
    let mut projects: Vec<&Project> = profile.projects.iter().collect();
    projects.sort_by_key(|p| std::cmp::Reverse(p.technologies.iter().filter(|t| want.contains(&skills::canonicalize(t))).count() * 3 + p.bullets.iter().map(&rank).sum::<usize>()));
    let mut sk: Vec<&Skill> = profile.skills.iter().collect();
    sk.sort_by_key(|s| std::cmp::Reverse(want.contains(&skills::canonicalize(&s.name)) as u8));
    TailoredResume {
        contact: profile.contact.clone(), summary: profile.summary.clone(), education: profile.education.clone(),
        experience: profile.experience.iter().map(|e| TailoredExperience { id: e.id.clone(), company: e.company.clone(), title: e.title.clone(), location: e.location.clone(), start: e.start.clone(), end: e.end.clone(), bullets: pick(&e.bullets) }).collect(),
        projects: projects.into_iter().take(MAX_PROJECTS).map(|p| TailoredProject { id: p.id.clone(), name: p.name.clone(), url: p.url.clone(), technologies: p.technologies.clone(), bullets: pick(&p.bullets) }).collect(),
        skills: sk.into_iter().map(|s| s.name.clone()).collect(),
        achievements: profile.achievements.iter().take(3).map(|a| a.text.clone()).collect(),
        certifications: profile.certifications.clone(), links: profile.links.clone(),
    }
}

fn parse_json(s: &str) -> Option<Value> {
    let t = s.trim();
    serde_json::from_str::<Value>(t).ok().or_else(|| {
        let a = t.find('{')?; let b = t.rfind('}')?;
        serde_json::from_str(&t[a..=b]).ok()
    }).filter(|v| v.is_object())
}

/// Tailor with the local model. `Err(NoModel)` is surfaced to the UI; malformed output is retried once, then
/// the deterministic fallback is used and flagged in the report.
pub async fn tailor_resume(backend: &dyn InferenceBackend, profile: &Profile, job_title: &str, company: &str, job_description: &str) -> Result<(TailoredResume, GroundingReport)> {
    let mut report = GroundingReport { model: backend.model_label(), injection_signals: injection_signals(job_description), ..Default::default() };
    let (system, mut user) = build_prompt(profile, job_title, company, job_description);
    for attempt in 1..=2 {
        report.attempts = attempt;
        let out = backend.complete(CompletionRequest { system: system.clone(), user: user.clone(), json: true, max_tokens: 1500, temperature: 0.2 }).await;
        match out {
            Err(Error::NoModel) => return Err(Error::NoModel),
            Err(e) => { report.rejected.push(format!("model error on attempt {attempt}: {e}")); if attempt == 2 { break } }
            Ok(text) => match parse_json(&text) {
                Some(v) => { let r = assemble(profile, &v, &mut report); return Ok((r, report)); }
                None => {
                    report.rejected.push(format!("attempt {attempt}: output was not valid JSON"));
                    user.push_str("\n\nYour previous output was not a single valid JSON object. Output ONLY the JSON object.");
                }
            },
        }
    }
    report.used_fallback = true;
    Ok((tailor_without_model(profile, job_title, job_description), report))
}

