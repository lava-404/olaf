//! Ashby Job Postings API: GET {base}/posting-api/job-board/{name}?includeCompensation=true
//! Returns all listed jobs in one response.

use crate::{infer_employment, infer_remote, parse_dt, s, BoardRef, Endpoints, FetchResult, FetchStats, HttpClient};
use jobpilot_core::job::{AtsKind, NormalizedJob, RemoteType};
use jobpilot_core::{Error, Result};
use serde_json::Value;

pub async fn fetch(http: &HttpClient, ep: &Endpoints, board: &BoardRef) -> Result<FetchResult> {
    let url = format!("{}/posting-api/job-board/{}?includeCompensation=true", ep.ashby.trim_end_matches('/'), board.token);
    let v = http.get_json(&url, "ashby").await?;
    let jobs = v.get("jobs").and_then(|j| j.as_array()).ok_or_else(|| Error::SourceUnavailable("ashby: response has no `jobs` array".into()))?;
    let (mut out, mut skipped) = (Vec::new(), 0);
    for j in jobs {
        // Unlisted postings are not public; skip them.
        if j.get("isListed").and_then(|b| b.as_bool()) == Some(false) { skipped += 1; continue; }
        match normalize(board, j) { Some(n) => out.push(n), None => skipped += 1 }
    }
    Ok(FetchResult { jobs: out, complete: true, stats: FetchStats { pages: 1, listed: jobs.len(), skipped } })
}

pub fn normalize(board: &BoardRef, j: &Value) -> Option<NormalizedJob> {
    let id = s(j, "id")?;
    let title = s(j, "title")?;
    let job_url = s(j, "jobUrl")?;
    let location = s(j, "location");
    let mut remote = infer_remote(location.as_deref(), s(j, "workplaceType").as_deref());
    if remote == RemoteType::Unknown && j.get("isRemote").and_then(|b| b.as_bool()) == Some(true) { remote = RemoteType::Remote; }
    Some(NormalizedJob {
        source: AtsKind::Ashby,
        source_job_id: id,
        company_name: board.company_name.clone(),
        board_token: board.token.clone(),
        remote_type: remote,
        employment_type: infer_employment(s(j, "employmentType").as_deref(), &title),
        department: s(j, "department").or_else(|| s(j, "team")),
        title,
        location,
        description_text: s(j, "descriptionPlain").unwrap_or_default(),
        description_html: s(j, "descriptionHtml"),
        apply_url: s(j, "applyUrl").unwrap_or_else(|| job_url.clone()),
        job_url,
        published_at: parse_dt(j, "publishedAt"),
        updated_at: None,
        raw: j.clone(),
    })
}
