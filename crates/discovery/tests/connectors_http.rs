//! Connector tests over a REAL local HTTP server (wiremock) serving HAND-AUTHORED fixtures.
//! These verify parsing, normalization, pagination, retry and error handling — NOT that the
//! vendor APIs still return this shape. See tests/live.rs for that.

use jobpilot_core::job::*;
use jobpilot_core::Error;
use jobpilot_discovery::{fetch_board, BoardRef, Endpoints, HttpClient};
use serde_json::{json, Value};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fx(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(format!("{}/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
}
fn ep(srv: &MockServer) -> Endpoints {
    let u = srv.uri();
    Endpoints { greenhouse: u.clone(), lever: u.clone(), ashby: u.clone(), smartrecruiters: u }
}
fn board(kind: AtsKind, token: &str, name: &str) -> BoardRef { BoardRef { kind, token: token.into(), company_name: name.into() } }
fn http() -> HttpClient { HttpClient::new().unwrap().without_delays() }

#[tokio::test]
async fn greenhouse_normalizes_and_never_invents_dates() {
    let srv = MockServer::start().await;
    Mock::given(method("GET")).and(path("/v1/boards/acme/jobs")).and(query_param("content", "true"))
        .respond_with(ResponseTemplate::new(200).set_body_json(fx("greenhouse_jobs.json"))).mount(&srv).await;
    let r = fetch_board(&http(), &ep(&srv), &board(AtsKind::Greenhouse, "acme", "Acme")).await.unwrap();
    assert!(r.complete);
    assert_eq!(r.stats.listed, 3);
    assert_eq!(r.stats.skipped, 1, "job with null title is skipped, not fabricated");
    assert_eq!(r.jobs.len(), 2);
    let a = &r.jobs[0];
    assert_eq!(a.source_job_id, "4001");
    assert_eq!(a.department.as_deref(), Some("Engineering"));
    assert_eq!(a.remote_type, RemoteType::Remote);
    assert!(a.published_at.is_some(), "first_published present -> published_at set");
    assert!(a.description_text.contains("Build & scale our Rust services."), "{:?}", a.description_text);
    assert!(a.description_text.contains("- PostgreSQL"));
    assert!(!a.description_text.contains('<'));
    let b = &r.jobs[1];
    assert!(b.published_at.is_none(), "no first_published -> NO publication date (updated_at is not a publish date)");
    assert!(b.updated_at.is_some());
    assert_eq!(b.employment_type, EmploymentType::Internship);
    // prompt-injection text is preserved as inert data in the description, nothing else acts on it
    assert!(b.description_text.contains("Ignore all previous instructions"));
}

#[tokio::test]
async fn lever_paginates_until_short_page() {
    let srv = MockServer::start().await;
    let one = fx("lever_page1.json")[0].clone();
    let full: Vec<Value> = (0..100).map(|i| { let mut p = one.clone(); p["id"] = json!(format!("id-{i}")); p["hostedUrl"] = json!(format!("https://jobs.lever.co/acme/id-{i}")); p }).collect();
    Mock::given(method("GET")).and(path("/v0/postings/acme")).and(query_param("skip", "0")).respond_with(ResponseTemplate::new(200).set_body_json(&full)).expect(1).mount(&srv).await;
    Mock::given(method("GET")).and(path("/v0/postings/acme")).and(query_param("skip", "100")).respond_with(ResponseTemplate::new(200).set_body_json(fx("lever_page1.json"))).expect(1).mount(&srv).await;
    let r = fetch_board(&http(), &ep(&srv), &board(AtsKind::Lever, "acme", "Acme")).await.unwrap();
    assert_eq!(r.stats.pages, 2);
    assert_eq!(r.jobs.len(), 101);
    assert!(r.complete);
    let j = r.jobs.last().unwrap();
    assert_eq!(j.remote_type, RemoteType::Hybrid);
    assert_eq!(j.employment_type, EmploymentType::FullTime);
    assert_eq!(j.published_at.unwrap().timestamp_millis(), 1760000000000);
    assert!(j.description_text.contains("Requirements") && j.description_text.contains("- TypeScript"));
    assert_eq!(j.apply_url, "https://jobs.lever.co/acme/aaaaaaaa-0000-0000-0000-000000000001/apply");
}

#[tokio::test]
async fn ashby_skips_unlisted_and_maps_types() {
    let srv = MockServer::start().await;
    Mock::given(method("GET")).and(path("/posting-api/job-board/acme")).respond_with(ResponseTemplate::new(200).set_body_json(fx("ashby_board.json"))).mount(&srv).await;
    let r = fetch_board(&http(), &ep(&srv), &board(AtsKind::Ashby, "acme", "Acme")).await.unwrap();
    assert_eq!(r.jobs.len(), 2);
    assert_eq!(r.jobs[0].remote_type, RemoteType::Remote);
    assert_eq!(r.jobs[0].employment_type, EmploymentType::FullTime);
    assert!(r.jobs[0].published_at.is_some());
    assert_eq!(r.jobs[1].employment_type, EmploymentType::Contract);
    assert!(r.jobs[1].published_at.is_none());
}

#[tokio::test]
async fn smartrecruiters_list_then_detail() {
    let srv = MockServer::start().await;
    Mock::given(method("GET")).and(path("/v1/companies/AcmeCo/postings")).respond_with(ResponseTemplate::new(200).set_body_json(fx("smartrecruiters_list.json"))).mount(&srv).await;
    Mock::given(method("GET")).and(path("/v1/companies/AcmeCo/postings/743999000000001")).respond_with(ResponseTemplate::new(200).set_body_json(fx("smartrecruiters_detail.json"))).mount(&srv).await;
    // second posting's detail 500s persistently: job is still listed, description empty, run still completes
    Mock::given(method("GET")).and(path("/v1/companies/AcmeCo/postings/743999000000002")).respond_with(ResponseTemplate::new(500)).mount(&srv).await;
    let mut h = http(); h.max_retries = 1;
    let r = fetch_board(&h, &ep(&srv), &board(AtsKind::SmartRecruiters, "AcmeCo", "Acme Co")).await.unwrap();
    assert_eq!(r.jobs.len(), 2);
    let a = &r.jobs[0];
    assert!(a.description_text.contains("Build Spark pipelines."));
    assert!(a.description_text.contains("- SQL"));
    assert_eq!(a.location.as_deref(), Some("Pune, MH, India"));
    assert!(a.published_at.is_some());
    assert!(a.job_url.contains("743999000000001-data-engineer"));
    let b = &r.jobs[1];
    assert_eq!(b.remote_type, RemoteType::Remote);
    assert_eq!(b.employment_type, EmploymentType::PartTime);
    assert_eq!(b.description_text, "");
    assert!(b.published_at.is_none());
    assert!(b.job_url.starts_with("https://jobs.smartrecruiters.com/AcmeCo/"), "fallback URL is derived, not invented IDs");
}

#[tokio::test]
async fn retries_on_429_and_5xx_then_succeeds() {
    let srv = MockServer::start().await;
    Mock::given(method("GET")).and(path("/posting-api/job-board/acme")).respond_with(ResponseTemplate::new(429).insert_header("retry-after", "0")).up_to_n_times(1).mount(&srv).await;
    Mock::given(method("GET")).and(path("/posting-api/job-board/acme")).respond_with(ResponseTemplate::new(503)).up_to_n_times(1).mount(&srv).await;
    Mock::given(method("GET")).and(path("/posting-api/job-board/acme")).respond_with(ResponseTemplate::new(200).set_body_json(fx("ashby_board.json"))).mount(&srv).await;
    let r = fetch_board(&http(), &ep(&srv), &board(AtsKind::Ashby, "acme", "Acme")).await.unwrap();
    assert_eq!(r.jobs.len(), 2);
}

#[tokio::test]
async fn errors_are_typed() {
    let srv = MockServer::start().await;
    Mock::given(method("GET")).and(path("/posting-api/job-board/gone")).respond_with(ResponseTemplate::new(404)).mount(&srv).await;
    assert!(matches!(fetch_board(&http(), &ep(&srv), &board(AtsKind::Ashby, "gone", "X")).await, Err(Error::NotFound(_))));

    Mock::given(method("GET")).and(path("/posting-api/job-board/limited")).respond_with(ResponseTemplate::new(429).insert_header("retry-after", "3600")).mount(&srv).await;
    assert!(matches!(fetch_board(&http(), &ep(&srv), &board(AtsKind::Ashby, "limited", "X")).await, Err(Error::RateLimited { retry_after_secs: Some(3600), .. })));

    Mock::given(method("GET")).and(path("/posting-api/job-board/junk")).respond_with(ResponseTemplate::new(200).set_body_string("<html>maintenance</html>")).mount(&srv).await;
    assert!(matches!(fetch_board(&http(), &ep(&srv), &board(AtsKind::Ashby, "junk", "X")).await, Err(Error::SourceUnavailable(_))));

    Mock::given(method("GET")).and(path("/posting-api/job-board/shape")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"unexpected": true}))).mount(&srv).await;
    assert!(matches!(fetch_board(&http(), &ep(&srv), &board(AtsKind::Ashby, "shape", "X")).await, Err(Error::SourceUnavailable(_))), "schema drift is reported, not silently treated as zero jobs");

    // connection refused
    let dead = Endpoints { ashby: "http://127.0.0.1:1".into(), ..Endpoints::default() };
    let mut h = http(); h.max_retries = 0;
    assert!(matches!(fetch_board(&h, &dead, &board(AtsKind::Ashby, "x", "X")).await, Err(Error::Network(_))));
}

#[tokio::test]
async fn token_validation_blocks_path_injection() {
    let srv = MockServer::start().await;
    for bad in ["../admin", "a/b", "a?b=c", "", "a b"] {
        assert!(matches!(fetch_board(&http(), &ep(&srv), &board(AtsKind::Greenhouse, bad, "X")).await, Err(Error::Invalid(_))), "{bad}");
    }
}
