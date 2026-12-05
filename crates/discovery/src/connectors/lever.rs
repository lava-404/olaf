//! Lever Postings API: GET {base}/v0/postings/{site}?mode=json&skip=N&limit=100
//! Paginated with skip/limit; returns a bare JSON array. `createdAt` is epoch milliseconds.

use crate::{infer_employment, infer_remote, parse_dt, s, BoardRef, Endpoints, FetchResult, FetchStats, HttpClient};
use jobpilot_core::job::{AtsKind, NormalizedJob};
use jobpilot_core::{Error, Result};
use serde_json::Value;

const PAGE: usize = 100;
const MAX_PAGES: u32 = 50;

pub async fn fetch(http: &HttpClient, ep: &Endpoints, board: &BoardRef) -> Result<FetchResult> {
    let mut out = Vec::new();
    let (mut skip, mut pages, mut listed, mut skipped) = (0usize, 0u32, 0usize, 0usize);
    let mut complete = false;
    while pages < MAX_PAGES {
        let url = format!("{}/v0/postings/{}?mode=json&skip={}&limit={}", ep.lever.trim_end_matches('/'), board.token, skip, PAGE);
        let v = http.get_json(&url, "lever").await?;
        let arr = v.as_array().ok_or_else(|| Error::SourceUnavailable("lever: expected a JSON array".into()))?;
        pages += 1;
        listed += arr.len();
        for p in arr {
            match normalize(board, p) { Some(n) => out.push(n), None => skipped += 1 }
        }
        if arr.len() < PAGE { complete = true; break; }
        skip += PAGE;
    }
    Ok(FetchResult { jobs: out, complete, stats: FetchStats { pages, listed, skipped } })
}

pub fn normalize(board: &BoardRef, p: &Value) -> Option<NormalizedJob> {
    let id = s(p, "id")?;
    let title = s(p, "text")?;
    let cat = p.get("categories").cloned().unwrap_or(Value::Null);
    let location = s(&cat, "location").or_else(|| cat.get("allLocations").and_then(|a| a.as_array()).and_then(|a| a.first()).and_then(|x| x.as_str()).map(String::from));
    let mut text = s(p, "descriptionPlain").unwrap_or_default();
    if let Some(lists) = p.get("lists").and_then(|l| l.as_array()) {
        for l in lists {
            if let Some(h) = s(l, "text") { text.push_str(&format!("\n\n{h}\n")); }
            if let Some(c) = s(l, "content") { text.push_str(&crate::html::html_to_text(&c, false)); }
        }
    }
    if let Some(a) = s(p, "additionalPlain") { text.push_str(&format!("\n\n{a}")); }
    let hosted = s(p, "hostedUrl")?;
    let apply = s(p, "applyUrl").unwrap_or_else(|| format!("{hosted}/apply"));
    Some(NormalizedJob {
        source: AtsKind::Lever,
        source_job_id: id,
        company_name: board.company_name.clone(),
        board_token: board.token.clone(),
        remote_type: infer_remote(location.as_deref(), s(p, "workplaceType").as_deref()),
        employment_type: infer_employment(s(&cat, "commitment").as_deref(), &title),
        department: s(&cat, "department").or_else(|| s(&cat, "team")),
        title,
        location,
        description_text: text.trim().to_string(),
        description_html: s(p, "description"),
        job_url: hosted,
        apply_url: apply,
        // Lever's createdAt is when the posting was created on the public site.
        published_at: parse_dt(p, "createdAt"),
        updated_at: None,
        raw: p.clone(),
    })
}
