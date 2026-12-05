//! SmartRecruiters public Posting API:
//!   list:   GET {base}/v1/companies/{id}/postings?limit=100&offset=N   (no descriptions)
//!   detail: GET {base}/v1/companies/{id}/postings/{postingId}          (jobAd sections, postingUrl, applyUrl)
//! Detail requests are made per posting (rate-limited by HttpClient) up to MAX_DETAILS per run.

use crate::{html::html_to_text, infer_employment, infer_remote, parse_dt, s, BoardRef, Endpoints, FetchResult, FetchStats, HttpClient};
use jobpilot_core::job::{AtsKind, NormalizedJob};
use jobpilot_core::{Error, Result};
use serde_json::Value;

const PAGE: usize = 100;
const MAX_PAGES: u32 = 30;
pub const MAX_DETAILS: usize = 400;

pub async fn fetch(http: &HttpClient, ep: &Endpoints, board: &BoardRef) -> Result<FetchResult> {
    let base = ep.smartrecruiters.trim_end_matches('/');
    let mut listed_items: Vec<Value> = Vec::new();
    let (mut offset, mut pages) = (0usize, 0u32);
    let mut complete = false;
    while pages < MAX_PAGES {
        let url = format!("{base}/v1/companies/{}/postings?limit={PAGE}&offset={offset}", board.token);
        let v = http.get_json(&url, "smartrecruiters").await?;
        let content = v.get("content").and_then(|c| c.as_array()).ok_or_else(|| Error::SourceUnavailable("smartrecruiters: response has no `content` array".into()))?;
        pages += 1;
        let total = v.get("totalFound").and_then(|t| t.as_u64()).unwrap_or(0) as usize;
        listed_items.extend(content.iter().cloned());
        offset += content.len();
        if content.is_empty() || content.len() < PAGE || (total > 0 && offset >= total) { complete = true; break; }
    }
    let listed = listed_items.len();
    let (mut out, mut skipped) = (Vec::new(), 0usize);
    for (i, item) in listed_items.iter().enumerate() {
        let Some(id) = s(item, "id") else { skipped += 1; continue };
        let detail = if i < MAX_DETAILS {
            let url = format!("{base}/v1/companies/{}/postings/{id}", board.token);
            match http.get_json(&url, "smartrecruiters").await {
                Ok(d) => Some(d),
                Err(Error::RateLimited { .. }) => { complete = false; None }
                Err(_) => None,
            }
        } else { complete = false; None };
        match normalize(board, item, detail.as_ref()) { Some(n) => out.push(n), None => skipped += 1 }
    }
    Ok(FetchResult { jobs: out, complete, stats: FetchStats { pages, listed, skipped } })
}

pub fn normalize(board: &BoardRef, item: &Value, detail: Option<&Value>) -> Option<NormalizedJob> {
    let id = s(item, "id")?;
    let title = s(item, "name")?;
    let loc = item.get("location");
    let location = loc.and_then(|l| s(l, "fullLocation")).or_else(|| {
        loc.map(|l| [s(l, "city"), s(l, "region"), s(l, "country").map(|c| c.to_uppercase())].into_iter().flatten().collect::<Vec<_>>().join(", ")).filter(|x| !x.is_empty())
    });
    let remote = if loc.and_then(|l| l.get("remote")).and_then(|b| b.as_bool()) == Some(true) { jobpilot_core::job::RemoteType::Remote }
        else if loc.and_then(|l| l.get("hybrid")).and_then(|b| b.as_bool()) == Some(true) { jobpilot_core::job::RemoteType::Hybrid }
        else { infer_remote(location.as_deref(), None) };
    let sections = detail.and_then(|d| d.get("jobAd")).and_then(|j| j.get("sections"));
    let mut html = String::new();
    if let Some(sec) = sections {
        for k in ["companyDescription", "jobDescription", "qualifications", "additionalInformation"] {
            if let Some(sx) = sec.get(k) {
                if let Some(t) = s(sx, "title") { html.push_str(&format!("<h3>{t}</h3>")); }
                if let Some(t) = s(sx, "text") { html.push_str(&t); }
            }
        }
    }
    let public_url = detail.and_then(|d| s(d, "postingUrl")).unwrap_or_else(|| format!("https://jobs.smartrecruiters.com/{}/{}", board.token, id));
    let apply_url = detail.and_then(|d| s(d, "applyUrl")).unwrap_or_else(|| public_url.clone());
    let employment_label = item.get("typeOfEmployment").and_then(|t| s(t, "label"));
    Some(NormalizedJob {
        source: AtsKind::SmartRecruiters,
        source_job_id: id,
        company_name: item.get("company").and_then(|c| s(c, "name")).unwrap_or_else(|| board.company_name.clone()),
        board_token: board.token.clone(),
        remote_type: remote,
        employment_type: infer_employment(employment_label.as_deref(), &title),
        department: item.get("department").and_then(|d| s(d, "label")),
        title,
        location,
        description_text: if html.is_empty() { String::new() } else { html_to_text(&html, false) },
        description_html: if html.is_empty() { None } else { Some(html) },
        job_url: public_url,
        apply_url,
        published_at: parse_dt(item, "releasedDate"),
        updated_at: None,
        raw: item.clone(),
    })
}
