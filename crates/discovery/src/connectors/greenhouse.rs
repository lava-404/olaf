//! Greenhouse Job Board API: GET {base}/v1/boards/{token}/jobs?content=true
//! Returns every open job in one response (no pagination). `content` is entity-escaped HTML.

use crate::{html::html_to_text, infer_employment, infer_remote, parse_dt, s, BoardRef, Endpoints, FetchResult, FetchStats, HttpClient};
use jobpilot_core::job::{AtsKind, NormalizedJob};
use jobpilot_core::{Error, Result};
use serde_json::Value;

pub async fn fetch(http: &HttpClient, ep: &Endpoints, board: &BoardRef) -> Result<FetchResult> {
    let url = format!("{}/v1/boards/{}/jobs?content=true", ep.greenhouse.trim_end_matches('/'), board.token);
    let v = http.get_json(&url, "greenhouse").await?;
    let jobs = v.get("jobs").and_then(|j| j.as_array()).ok_or_else(|| Error::SourceUnavailable("greenhouse: response has no `jobs` array".into()))?;
    let mut out = Vec::new();
    let mut skipped = 0;
    for j in jobs {
        match normalize(board, j) {
            Some(n) => out.push(n),
            None => skipped += 1,
        }
    }
    Ok(FetchResult { stats: FetchStats { pages: 1, listed: jobs.len(), skipped }, jobs: out, complete: true })
}

pub fn normalize(board: &BoardRef, j: &Value) -> Option<NormalizedJob> {
    let id = j.get("id").and_then(|x| x.as_i64().map(|n| n.to_string()).or_else(|| x.as_str().map(String::from)))?;
    let title = s(j, "title")?;
    let url = s(j, "absolute_url")?;
    let location = j.get("location").and_then(|l| s(l, "name"));
    let content = s(j, "content");
    let department = j.get("departments").and_then(|d| d.as_array()).and_then(|d| d.first()).and_then(|d| s(d, "name"));
    // `first_published` is the publication date when present; `updated_at` is NOT a publication date.
    let published_at = parse_dt(j, "first_published");
    Some(NormalizedJob {
        source: AtsKind::Greenhouse,
        source_job_id: id,
        company_name: s(j, "company_name").unwrap_or_else(|| board.company_name.clone()),
        board_token: board.token.clone(),
        remote_type: infer_remote(location.as_deref(), None),
        employment_type: infer_employment(None, &title),
        title,
        location,
        department,
        description_text: content.as_deref().map(|c| html_to_text(c, true)).unwrap_or_default(),
        description_html: content.map(|c| crate::html::decode_entities(&c)),
        job_url: url.clone(),
        apply_url: url,
        published_at,
        updated_at: parse_dt(j, "updated_at"),
        raw: j.clone(),
    })
}
