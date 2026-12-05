//! Explainable job ranking. Every point of the score is attributable to a named component with
//! evidence, so the UI can show *why* a job matches.

pub mod skills;

use chrono::{DateTime, Utc};
use jobpilot_core::job::{EmploymentType, RemoteType};
use jobpilot_core::prefs::SearchPrefs;
use jobpilot_core::profile::Profile;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The subset of job fields ranking needs (decoupled from the DB row type).
#[derive(Debug, Clone)]
pub struct JobView<'a> {
    pub title: &'a str,
    pub company_name: &'a str,
    pub description_text: &'a str,
    pub location: Option<&'a str>,
    pub remote_type: RemoteType,
    pub employment_type: EmploymentType,
    pub published_at: Option<DateTime<Utc>>,
    pub discovered_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Component {
    pub name: String,
    pub weight: f64,
    /// 0.0..=1.0
    pub fraction: f64,
    pub points: f64,
    pub detail: String,
    pub matched: Vec<String>,
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Score {
    /// 0..=100
    pub total: f64,
    pub components: Vec<Component>,
    /// Hard-filter reasons; when non-empty the job should not be shortlisted (total is 0).
    pub excluded: Vec<String>,
    pub summary: String,
}

pub const W_SKILLS: f64 = 35.0;
pub const W_TITLE: f64 = 25.0;
pub const W_EXPERIENCE: f64 = 15.0;
pub const W_LOCATION: f64 = 10.0;
pub const W_EMPLOYMENT: f64 = 5.0;
pub const W_RECENCY: f64 = 10.0;

fn comp(name: &str, weight: f64, fraction: f64, detail: String, matched: Vec<String>, missing: Vec<String>) -> Component {
    let fraction = fraction.clamp(0.0, 1.0);
    Component { name: name.into(), weight, fraction, points: (weight * fraction * 10.0).round() / 10.0, detail, matched, missing }
}

pub fn score(job: &JobView, prefs: &SearchPrefs, profile: Option<&Profile>, now: DateTime<Utc>) -> Score {
    let mut excluded = vec![];

    // ---- hard filters
    let company_l = job.company_name.to_lowercase();
    if prefs.excluded_companies.iter().any(|c| !c.trim().is_empty() && company_l.contains(&c.trim().to_lowercase())) {
        excluded.push(format!("company '{}' is on your exclusion list", job.company_name));
    }
    if !prefs.employment_types.is_empty() && job.employment_type != EmploymentType::Unknown && !prefs.employment_types.contains(&job.employment_type) {
        excluded.push(format!("employment type {:?} is not in your preferences", job.employment_type));
    }
    if !prefs.remote_types.is_empty() && job.remote_type != RemoteType::Unknown && !prefs.remote_types.contains(&job.remote_type) {
        excluded.push(format!("work mode {:?} is not in your preferences", job.remote_type));
    }
    let age_days = (now - job.published_at.unwrap_or(job.discovered_at)).num_days().max(0);
    if let Some(max) = prefs.max_job_age_days {
        if age_days > max as i64 {
            excluded.push(format!("older than your {max}-day limit ({age_days} days)"));
        }
    }

    let components = vec![
        skills_component(job, prefs, profile),
        title_component(job, prefs, profile),
        experience_component(job, prefs, profile),
        location_component(job, prefs),
        employment_component(job, prefs),
        recency_component(job, prefs, age_days),
    ];
    let raw_total: f64 = components.iter().map(|c| c.points).sum();
    let total = if excluded.is_empty() { (raw_total * 10.0).round() / 10.0 } else { 0.0 };
    let summary = if !excluded.is_empty() {
        format!("Excluded: {}", excluded.join("; "))
    } else {
        let mut parts: Vec<String> = components.iter().filter(|c| c.fraction >= 0.7).map(|c| c.name.to_lowercase()).collect();
        if parts.is_empty() { parts.push("no strong signals".into()); }
        format!("Strong on {}", parts.join(", "))
    };
    Score { total, components, excluded, summary }
}

// ------------------------------------------------------------------ skills

fn skills_component(job: &JobView, prefs: &SearchPrefs, profile: Option<&Profile>) -> Component {
    let mut mine: BTreeSet<String> = prefs.skills.iter().map(|s| skills::canonicalize(s)).collect();
    if let Some(p) = profile {
        mine.extend(p.skill_names().iter().map(|s| skills::canonicalize(s)));
    }
    let theirs = skills::extract(&format!("{} {}", job.title, job.description_text));
    if mine.is_empty() {
        return comp("Skills", W_SKILLS, 0.5, "Add skills to your profile or preferences to get skill matching (neutral score used).".into(), vec![], vec![]);
    }
    if theirs.is_empty() {
        return comp("Skills", W_SKILLS, 0.4, "No recognizable technologies in the job text (neutral-low score used).".into(), vec![], vec![]);
    }
    let matched: Vec<String> = theirs.intersection(&mine).cloned().collect();
    let missing: Vec<String> = theirs.difference(&mine).cloned().collect();
    // A posting that lists 15 technologies shouldn't require all 15: cap the denominator at 6.
    let denom = theirs.len().min(6) as f64;
    let fraction = (matched.len() as f64 / denom).min(1.0);
    let detail = format!("{} of {} technologies in the posting match your skills", matched.len(), theirs.len());
    comp("Skills", W_SKILLS, fraction, detail, matched, missing)
}

// ------------------------------------------------------------------ title

static SENIORITY: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)\b(senior|sr|junior|jr|lead|staff|principal|intern|internship|associate|graduate|entry[- ]level|i{1,3}|iv|[1-4])\b").unwrap());

fn title_tokens(t: &str) -> BTreeSet<String> {
    let t = SENIORITY.replace_all(t, " ");
    t.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '+' && c != '#')
        .filter(|w| w.len() > 1 && !matches!(*w, "and" | "the" | "of" | "for" | "at" | "in"))
        .map(|w| match w {
            "developer" | "programmer" | "swe" | "sde" => "engineer".to_string(),
            "frontend" | "front" | "fe" => "frontend".to_string(),
            "backend" | "back" | "be" => "backend".to_string(),
            "fullstack" | "full" | "stack" => "fullstack".to_string(),
            "js" => "javascript".to_string(),
            other => other.to_string(),
        })
        .collect()
}

fn title_component(job: &JobView, prefs: &SearchPrefs, profile: Option<&Profile>) -> Component {
    let mut wanted: Vec<String> = prefs.titles.clone();
    if wanted.is_empty() {
        if let Some(p) = profile { wanted = p.experience.iter().map(|e| e.title.clone()).collect(); }
    }
    if wanted.is_empty() {
        return comp("Title", W_TITLE, 0.5, "No target job titles set (neutral score used).".into(), vec![], vec![]);
    }
    let jt = title_tokens(job.title);
    let mut best = (0.0, String::new());
    for w in &wanted {
        let wt = title_tokens(w);
        if wt.is_empty() { continue; }
        let inter = jt.intersection(&wt).count() as f64;
        // Containment of the wanted title in the job title, lightly penalizing extra words.
        let contain = inter / wt.len() as f64;
        let jacc = inter / jt.union(&wt).count() as f64;
        let s = 0.7 * contain + 0.3 * jacc;
        if s > best.0 { best = (s, w.clone()); }
    }
    let detail = if best.0 > 0.0 { format!("'{}' ~ your target '{}'", job.title, best.1) } else { format!("'{}' does not resemble your target titles", job.title) };
    comp("Title", W_TITLE, best.0, detail, if best.0 > 0.0 { vec![best.1] } else { vec![] }, vec![])
}

// ------------------------------------------------------------------ experience

static YEARS: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)(\d{1,2})\s*(?:\+|-|–|to)?\s*(?:\d{1,2})?\s*\+?\s*(?:years|yrs)").unwrap());

pub fn required_years(text: &str) -> Option<u32> {
    // The *minimum* of the numbers quoted with "years" near experience context.
    let mut found: Vec<u32> = vec![];
    for line in text.lines() {
        let l = line.to_lowercase();
        // Only lines that talk about experience count ("founded 12 years ago" must not).
        if !(l.contains("experience") || l.contains(" exp ") || l.contains("exp.") || l.contains("minimum of")) || l.contains("years ago") { continue; }
        for c in YEARS.captures_iter(line) {
            if let Ok(n) = c[1].parse::<u32>() { if n <= 20 { found.push(n); } }
        }
    }
    found.into_iter().min()
}

fn seniority_level(title: &str) -> Option<u32> {
    let t = title.to_lowercase();
    if t.contains("intern") { return Some(0); }
    if t.contains("junior") || t.contains("graduate") || t.contains("entry") || t.contains("associate") { return Some(1); }
    if t.contains("principal") || t.contains("staff") || t.contains("director") || t.contains("head of") { return Some(5); }
    if t.contains("senior") || t.contains("lead") || t.contains("sr.") || t.contains("sr ") { return Some(4); }
    None
}

fn user_level(prefs: &SearchPrefs, profile: Option<&Profile>) -> Option<(u32, f64)> {
    if let Some(l) = &prefs.experience_level {
        let lvl = match l.to_lowercase().as_str() {
            "intern" | "internship" | "student" => 0,
            "junior" | "entry" | "graduate" | "fresher" => 1,
            "mid" | "mid-level" | "intermediate" => 3,
            "senior" => 4,
            "staff" | "principal" | "lead" => 5,
            _ => return None,
        };
        let yrs = match lvl { 0 => 0.0, 1 => 1.0, 3 => 3.0, 4 => 6.0, _ => 9.0 };
        return Some((lvl, yrs));
    }
    profile.map(|p| {
        let yrs = estimate_years(p);
        let lvl = if yrs < 0.5 { 0 } else if yrs < 2.0 { 1 } else if yrs < 4.0 { 3 } else if yrs < 8.0 { 4 } else { 5 };
        (lvl, yrs)
    })
}

static YEAR_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(19|20)\d{2}").unwrap());

/// Rough professional experience in years from experience entries (not education).
pub fn estimate_years(p: &Profile) -> f64 {
    let now_year = 2026.0 + 11.0 / 12.0; // only used as an upper bound for "present"; ranking passes no clock here
    let mut total = 0.0;
    for e in &p.experience {
        let start = e.start.as_deref().and_then(|s| YEAR_RE.find(s)).and_then(|m| m.as_str().parse::<f64>().ok());
        let end_s = e.end.as_deref().unwrap_or("");
        let end = if end_s.to_lowercase().contains("present") || end_s.is_empty() { Some(now_year) } else { YEAR_RE.find(end_s).and_then(|m| m.as_str().parse::<f64>().ok()) };
        if let (Some(s), Some(e)) = (start, end) { if e >= s { total += (e - s).max(0.25); } }
    }
    total
}

fn experience_component(job: &JobView, prefs: &SearchPrefs, profile: Option<&Profile>) -> Component {
    let me = user_level(prefs, profile);
    let req_years = required_years(job.description_text);
    let job_level = seniority_level(job.title);
    let Some((my_lvl, my_years)) = me else {
        return comp("Experience", W_EXPERIENCE, 0.5, "Set your experience level (or add dated experience) to compare against requirements.".into(), vec![], vec![]);
    };
    let mut fraction: f64 = 0.7; // default: nothing contradicts
    let mut notes = vec![];
    if let Some(jl) = job_level {
        let gap = jl as i32 - my_lvl as i32;
        fraction = match gap { i32::MIN..=-3 => 0.5, -2..=-1 => 0.8, 0 => 1.0, 1 => 0.6, 2 => 0.3, _ => 0.1 };
        notes.push(format!("title implies level {jl}, you are ~{my_lvl}"));
    }
    if let Some(y) = required_years(job.description_text) {
        let diff = y as f64 - my_years;
        let f2 = if diff <= 0.0 { 1.0 } else if diff <= 1.0 { 0.7 } else if diff <= 2.0 { 0.4 } else { 0.15 };
        fraction = if job_level.is_some() { fraction.min(f2).max(f2.min(fraction)) } else { f2 };
        notes.push(format!("asks for {y}+ years, you have ~{:.1}", my_years));
    }
    let detail = if notes.is_empty() { "No explicit seniority or years requirement found.".to_string() } else { notes.join("; ") };
    let _ = req_years;
    comp("Experience", W_EXPERIENCE, fraction, detail, vec![], vec![])
}

// ------------------------------------------------------------------ location / employment / recency

fn location_component(job: &JobView, prefs: &SearchPrefs) -> Component {
    let loc_l = job.location.unwrap_or("").to_lowercase();
    let wants_remote = prefs.remote_types.contains(&RemoteType::Remote);
    if job.remote_type == RemoteType::Remote && (wants_remote || prefs.remote_types.is_empty()) {
        return comp("Location", W_LOCATION, 1.0, "Remote role".into(), vec!["remote".into()], vec![]);
    }
    if prefs.locations.is_empty() {
        return comp("Location", W_LOCATION, 0.6, "No preferred locations set.".into(), vec![], vec![]);
    }
    for l in &prefs.locations {
        let ll = l.trim().to_lowercase();
        if !ll.is_empty() && loc_l.contains(&ll) {
            return comp("Location", W_LOCATION, 1.0, format!("Located in '{l}'"), vec![l.clone()], vec![]);
        }
    }
    if loc_l.is_empty() {
        return comp("Location", W_LOCATION, 0.4, "Job lists no location.".into(), vec![], vec![]);
    }
    comp("Location", W_LOCATION, 0.1, format!("'{}' is not in your preferred locations", job.location.unwrap_or("")), vec![], prefs.locations.clone())
}

fn employment_component(job: &JobView, prefs: &SearchPrefs) -> Component {
    if prefs.employment_types.is_empty() {
        return comp("Employment type", W_EMPLOYMENT, 0.6, "No employment-type preference set.".into(), vec![], vec![]);
    }
    if job.employment_type == EmploymentType::Unknown {
        return comp("Employment type", W_EMPLOYMENT, 0.5, "Employment type not stated by the posting.".into(), vec![], vec![]);
    }
    let ok = prefs.employment_types.contains(&job.employment_type);
    comp("Employment type", W_EMPLOYMENT, if ok { 1.0 } else { 0.0 }, format!("{:?}", job.employment_type), if ok { vec![format!("{:?}", job.employment_type)] } else { vec![] }, vec![])
}

fn recency_component(job: &JobView, prefs: &SearchPrefs, age_days: i64) -> Component {
    let basis = if job.published_at.is_some() { "published" } else { "first seen by this app (publication date not provided by the source)" };
    let horizon = prefs.max_job_age_days.unwrap_or(30).max(1) as f64;
    let fraction = if age_days <= 3 { 1.0 } else { (1.0 - (age_days as f64 - 3.0) / (horizon - 3.0).max(1.0)).max(0.0) };
    // A discovery date is a weaker signal than a real publication date.
    let fraction = if job.published_at.is_some() { fraction } else { fraction * 0.8 };
    comp("Recency", W_RECENCY, fraction, format!("{age_days} day(s) since {basis}"), vec![], vec![])
}

pub fn components_sum_weights() -> f64 {
    W_SKILLS + W_TITLE + W_EXPERIENCE + W_LOCATION + W_EMPLOYMENT + W_RECENCY
}
