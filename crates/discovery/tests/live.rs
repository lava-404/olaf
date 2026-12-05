//! LIVE tests against real public ATS endpoints. Ignored by default (need internet and DNS for the ATS hosts).
//!   cargo test -p jobpilot-discovery --test live -- --ignored --nocapture
//! They assert structural invariants only (non-empty, ids unique, URLs parse), not specific jobs.
//! NOT RUN in the Linux build sandbox (its DNS resolves only allow-listed hosts) — see docs/TESTING.md.

use jobpilot_core::job::AtsKind;
use jobpilot_discovery::{fetch_board, BoardRef, Endpoints, HttpClient};
use std::collections::HashSet;

async fn check(kind: AtsKind, token: &str) {
    let http = HttpClient::new().unwrap();
    let r = fetch_board(&http, &Endpoints::default(), &BoardRef { kind, token: token.into(), company_name: token.into() })
        .await
        .unwrap_or_else(|e| panic!("{kind:?}/{token}: {e}"));
    println!("{kind:?}/{token}: {} jobs, pages={}, skipped={}, complete={}", r.jobs.len(), r.stats.pages, r.stats.skipped, r.complete);
    assert!(!r.jobs.is_empty(), "expected at least one job");
    assert!(r.stats.skipped * 5 <= r.stats.listed.max(1), "too many unparseable postings: schema drift?");
    let ids: HashSet<_> = r.jobs.iter().map(|j| &j.source_job_id).collect();
    assert_eq!(ids.len(), r.jobs.len(), "duplicate ids within one board");
    for j in r.jobs.iter().take(20) {
        assert!(url::Url::parse(&j.job_url).is_ok(), "bad job url {}", j.job_url);
        assert!(!j.title.is_empty());
        if let Some(p) = j.published_at { assert!(p <= chrono::Utc::now() + chrono::Duration::days(1), "publish date in the future"); }
    }
}

#[tokio::test] #[ignore] async fn greenhouse_live() { check(AtsKind::Greenhouse, "stripe").await }
#[tokio::test] #[ignore] async fn lever_live() { check(AtsKind::Lever, "spotify").await }
#[tokio::test] #[ignore] async fn ashby_live() { check(AtsKind::Ashby, "ramp").await }
#[tokio::test] #[ignore] async fn smartrecruiters_live() { check(AtsKind::SmartRecruiters, "SmartRecruiters").await }
