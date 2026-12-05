//! Detect which ATS (and board token) a career-page URL or page HTML belongs to.

use crate::{http::HttpClient, validate_token};
use jobpilot_core::job::AtsKind;
use jobpilot_core::Result;
use once_cell::sync::Lazy;
use regex::Regex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detected {
    pub kind: AtsKind,
    pub token: String,
}

static GREENHOUSE_PATH: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^(?:job-boards|boards)(?:\.eu)?\.greenhouse\.io$").unwrap());

/// Pure URL detection (no network).
pub fn detect_from_url(raw: &str) -> Option<Detected> {
    let u = url::Url::parse(raw.trim()).ok()?;
    let host = u.host_str()?.to_lowercase();
    let segs: Vec<&str> = u.path_segments().map(|s| s.filter(|x| !x.is_empty()).collect()).unwrap_or_default();
    let first = segs.first().copied();
    let found = if GREENHOUSE_PATH.is_match(&host) {
        // boards.greenhouse.io/{token}[/jobs/123]  or  .../embed/job_board?for={token}
        if first == Some("embed") {
            u.query_pairs().find(|(k, _)| k == "for").map(|(_, v)| (AtsKind::Greenhouse, v.to_string()))
        } else {
            first.map(|t| (AtsKind::Greenhouse, t.to_string()))
        }
    } else if host == "jobs.lever.co" || host == "jobs.eu.lever.co" {
        first.map(|t| (AtsKind::Lever, t.to_string()))
    } else if host == "jobs.ashbyhq.com" {
        first.map(|t| (AtsKind::Ashby, t.to_string()))
    } else if host == "jobs.smartrecruiters.com" || host == "careers.smartrecruiters.com" {
        first.map(|t| (AtsKind::SmartRecruiters, t.to_string()))
    } else {
        None
    };
    let (kind, token) = found?;
    validate_token(&token).ok()?;
    Some(Detected { kind, token })
}

static HTML_PATTERNS: Lazy<Vec<(AtsKind, Regex)>> = Lazy::new(|| {
    vec![
        (AtsKind::Greenhouse, Regex::new(r#"(?i)(?:job-boards|boards)(?:\.eu)?\.greenhouse\.io/embed/job_board(?:/js)?\?for=([A-Za-z0-9_.-]+)"#).unwrap()),
        (AtsKind::Greenhouse, Regex::new(r#"(?i)(?:job-boards|boards)(?:\.eu)?\.greenhouse\.io/([A-Za-z0-9_.-]+)"#).unwrap()),
        (AtsKind::Lever, Regex::new(r#"(?i)jobs(?:\.eu)?\.lever\.co/([A-Za-z0-9_.-]+)"#).unwrap()),
        (AtsKind::Ashby, Regex::new(r#"(?i)jobs\.ashbyhq\.com/([A-Za-z0-9_.-]+)"#).unwrap()),
        (AtsKind::SmartRecruiters, Regex::new(r#"(?i)(?:jobs|careers)\.smartrecruiters\.com/([A-Za-z0-9_.-]+)"#).unwrap()),
    ]
});

/// Pure HTML detection: look for links/iframes/scripts pointing at a known ATS.
pub fn detect_from_html(html: &str) -> Option<Detected> {
    for (kind, re) in HTML_PATTERNS.iter() {
        for cap in re.captures_iter(html) {
            let token = cap[1].to_string();
            if matches!(token.as_str(), "embed" | "js" | "api" | "static") { continue; }
            if validate_token(&token).is_ok() {
                return Some(Detected { kind: *kind, token });
            }
        }
    }
    None
}

/// URL first; otherwise fetch the page (SSRF-guarded) and scan it.
pub async fn detect(http: &HttpClient, url: &str) -> Result<Option<Detected>> {
    if let Some(d) = detect_from_url(url) { return Ok(Some(d)); }
    let html = http.get_public_page(url).await?;
    Ok(detect_from_html(&html))
}
