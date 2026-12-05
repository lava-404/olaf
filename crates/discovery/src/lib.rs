//! Job discovery: independent connectors for public ATS job-board APIs, normalization into
//! `NormalizedJob`, ATS detection from career-page URLs, and a curated seed list.
//!
//! IMPORTANT: connector response parsing is written against each vendor's *documented* public
//! schema. It has been exercised against hand-authored fixtures only (see tests/ and docs/TESTING.md);
//! it has NOT been verified against live responses from this repository's build environment.
//! Run `cargo test -p jobpilot-discovery --test live -- --ignored` to verify on a networked machine.

pub mod connectors;
pub mod curated;
pub mod detect;
pub mod html;
pub mod http;

use chrono::{DateTime, TimeZone, Utc};
use jobpilot_core::job::{AtsKind, EmploymentType, NormalizedJob, RemoteType};
use jobpilot_core::{Error, Result};
use serde_json::Value;

pub use http::HttpClient;

/// Base URLs for each vendor API; overridable so tests can point at a local HTTP server.
#[derive(Debug, Clone)]
pub struct Endpoints {
    pub greenhouse: String,
    pub lever: String,
    pub ashby: String,
    pub smartrecruiters: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            greenhouse: "https://boards-api.greenhouse.io".into(),
            lever: "https://api.lever.co".into(),
            ashby: "https://api.ashbyhq.com".into(),
            smartrecruiters: "https://api.smartrecruiters.com".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BoardRef {
    pub kind: AtsKind,
    pub token: String,
    pub company_name: String,
}

/// Board tokens end up in URL paths; accept only a conservative character set.
pub fn validate_token(token: &str) -> Result<()> {
    let ok = !token.is_empty() && token.len() <= 100 && token.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if ok { Ok(()) } else { Err(Error::Invalid(format!("invalid board token: {token:?}"))) }
}

#[derive(Debug, Clone, Default)]
pub struct FetchStats {
    pub pages: u32,
    pub listed: usize,
    pub skipped: usize,
}

#[derive(Debug)]
pub struct FetchResult {
    pub jobs: Vec<NormalizedJob>,
    /// True only if every page was fetched; safe to close jobs missing from the listing.
    pub complete: bool,
    pub stats: FetchStats,
}

/// Fetch all postings for one board and normalize them.
pub async fn fetch_board(http: &HttpClient, ep: &Endpoints, board: &BoardRef) -> Result<FetchResult> {
    validate_token(&board.token)?;
    match board.kind {
        AtsKind::Greenhouse => connectors::greenhouse::fetch(http, ep, board).await,
        AtsKind::Lever => connectors::lever::fetch(http, ep, board).await,
        AtsKind::Ashby => connectors::ashby::fetch(http, ep, board).await,
        AtsKind::SmartRecruiters => connectors::smartrecruiters::fetch(http, ep, board).await,
    }
}

// ---- shared extraction helpers (tolerant: missing/odd fields become None, never invented) ----

pub(crate) fn s(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(|x| x.as_str()).map(|x| x.trim().to_string()).filter(|x| !x.is_empty())
}

pub(crate) fn parse_dt(v: &Value, key: &str) -> Option<DateTime<Utc>> {
    let x = v.get(key)?;
    if let Some(st) = x.as_str() {
        return DateTime::parse_from_rfc3339(st).ok().map(|d| d.with_timezone(&Utc));
    }
    if let Some(n) = x.as_i64() {
        // milliseconds since epoch (Lever)
        return Utc.timestamp_millis_opt(n).single();
    }
    None
}

pub(crate) fn infer_remote(location: Option<&str>, explicit: Option<&str>) -> RemoteType {
    if let Some(e) = explicit {
        match e.to_lowercase().replace(['-', ' ', '_'], "").as_str() {
            "remote" => return RemoteType::Remote,
            "hybrid" => return RemoteType::Hybrid,
            "onsite" => return RemoteType::Onsite,
            _ => {}
        }
    }
    if let Some(l) = location {
        let l = l.to_lowercase();
        if l.contains("hybrid") { return RemoteType::Hybrid; }
        if l.contains("remote") { return RemoteType::Remote; }
    }
    RemoteType::Unknown
}

pub(crate) fn infer_employment(explicit: Option<&str>, title: &str) -> EmploymentType {
    if let Some(e) = explicit {
        let e = e.to_lowercase().replace(['-', ' ', '_'], "");
        if e.contains("intern") { return EmploymentType::Internship; }
        if e.contains("parttime") { return EmploymentType::PartTime; }
        if e.contains("contract") || e.contains("temporary") || e.contains("freelance") { return EmploymentType::Contract; }
        if e.contains("fulltime") || e.contains("permanent") { return EmploymentType::FullTime; }
    }
    let t = title.to_lowercase();
    if t.contains("intern") && !t.contains("internal") { return EmploymentType::Internship; }
    EmploymentType::Unknown
}
