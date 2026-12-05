//! INTEGRATION TESTS against a real, app-managed PostgreSQL 16 (downloaded on first run).
//! Run: cargo test -p jobpilot-db -- --test-threads=1 --nocapture
//! Binaries are cached in $JOBPILOT_TEST_PG_CACHE (default /tmp/jobpilot-pg-cache).

use chrono::Utc;
use jobpilot_core::job::*;
use jobpilot_core::profile::*;
use jobpilot_core::secrets::{FileSecretStore, MemorySecretStore, SecretStore};
use jobpilot_core::status::*;
use jobpilot_core::Error;
use jobpilot_db::{migrate, repo, AppPaths, ManagedPostgres};
use std::path::PathBuf;
use std::sync::Arc;

fn cache() -> PathBuf {
    PathBuf::from(std::env::var("JOBPILOT_TEST_PG_CACHE").unwrap_or_else(|_| "/tmp/jobpilot-pg-cache".into()))
}

fn paths(name: &str) -> AppPaths {
    let root = std::env::temp_dir().join(format!("jobpilot-test-{name}-{}", uuid::Uuid::new_v4().simple()));
    let mut p = AppPaths::new(root);
    p.install_override = Some(cache());
    p
}

fn job(source: AtsKind, board: &str, id: &str, company: &str, title: &str, loc: &str) -> NormalizedJob {
    NormalizedJob {
        source, source_job_id: id.into(), company_name: company.into(), board_token: board.into(), title: title.into(),
        location: Some(loc.into()), remote_type: RemoteType::Remote, employment_type: EmploymentType::FullTime, department: None,
        description_text: "Rust and PostgreSQL".into(), description_html: None, job_url: format!("https://x.test/{id}"),
        apply_url: format!("https://x.test/{id}/apply"), published_at: None, updated_at: None, raw: serde_json::json!({"id": id}),
    }
}

#[tokio::test]
async fn managed_lifecycle_persistence_crash_recovery_backup_restore() {
    let p = paths("lifecycle");
    let secrets: Arc<dyn SecretStore> = Arc::new(FileSecretStore::new(p.root.join("secrets.json")));

    // --- first run: download/install, initdb, start, migrate
    let t0 = std::time::Instant::now();
    let pg = ManagedPostgres::start(p.clone(), secrets.clone()).await.expect("first start");
    println!("first start (incl. download if uncached): {:?}", t0.elapsed());
    migrate(&pg.pool().await).await.expect("migrate");
    migrate(&pg.pool().await).await.expect("migrate is idempotent");
    assert!(pg.is_healthy().await);

    // loopback only + scram + random password stored in the secret store
    let listen: String = sqlx::query_scalar("SHOW listen_addresses").fetch_one(&pg.pool().await).await.unwrap();
    assert_eq!(listen, "127.0.0.1");
    let enc: String = sqlx::query_scalar("SHOW password_encryption").fetch_one(&pg.pool().await).await.unwrap();
    assert_eq!(enc, "scram-sha-256");
    assert!(secrets.get("postgres.password").unwrap().unwrap().len() >= 32);

    // --- write data
    let pool = pg.pool().await;
    let mut prof = Profile::default();
    prof.contact.full_name = Some("Test User".into());
    prof.skills.push(Skill { id: "".into(), name: "Rust".into(), category: None });
    repo::save_profile(&pool, &prof).await.unwrap();
    let (loaded, v) = repo::get_profile(&pool).await.unwrap().unwrap();
    assert_eq!(v, 1);
    assert_eq!(loaded.skills[0].id, "skill-1", "ids assigned on save");

    // --- clean restart: data persists, same password works
    pg.stop().await.unwrap();
    drop(pg);
    let pg = ManagedPostgres::start(p.clone(), secrets.clone()).await.expect("restart");
    let pool = pg.pool().await;
    assert_eq!(repo::get_profile(&pool).await.unwrap().unwrap().0.contact.full_name.as_deref(), Some("Test User"));

    // --- backup
    let dump = pg.backup(3).await.expect("backup");
    assert!(dump.exists());
    assert_eq!(pg.list_backups().unwrap().len(), 1);

    // --- mutate, then restore -> mutation gone
    prof.contact.full_name = Some("Changed".into());
    repo::save_profile(&pool, &prof).await.unwrap();
    pg.restore(&dump).await.expect("restore");
    let pool = pg.pool().await;
    assert_eq!(repo::get_profile(&pool).await.unwrap().unwrap().0.contact.full_name.as_deref(), Some("Test User"));

    // --- crash recovery: SIGKILL the postmaster, then ensure_running must bring it back with data intact
    let pid: i32 = std::fs::read_to_string(p.pg_data().join("postmaster.pid")).unwrap().lines().next().unwrap().trim().parse().unwrap();
    std::process::Command::new("kill").args(["-9", &pid.to_string()]).status().unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    assert!(!pg.is_healthy().await, "server should be down after SIGKILL");
    let restarted = pg.ensure_running().await.expect("recover");
    assert!(restarted);
    assert!(pg.is_healthy().await);
    let pool = pg.pool().await;
    assert_eq!(repo::get_profile(&pool).await.unwrap().unwrap().0.contact.full_name.as_deref(), Some("Test User"));
    assert!(!pg.ensure_running().await.unwrap(), "no restart when healthy");

    // --- connection handling: many concurrent queries through the small pool
    let mut hs = vec![];
    for i in 0..40 {
        let pool = pool.clone();
        hs.push(tokio::spawn(async move { sqlx::query_scalar::<_, i32>("SELECT $1::int").bind(i).fetch_one(&pool).await.unwrap() }));
    }
    for (i, h) in hs.into_iter().enumerate() { assert_eq!(h.await.unwrap(), i as i32); }

    pg.stop().await.unwrap();
    drop(pg);

    // --- wrong password in secret store is rejected (secure local connections)
    secrets.set("postgres.password", "not-the-password").unwrap();
    let res = ManagedPostgres::start(p.clone(), secrets.clone()).await;
    assert!(res.is_err(), "start with wrong password must fail, not silently reinitialize");

    // --- data dir from another major version is refused
    std::fs::write(p.pg_data().join("PG_VERSION"), "15\n").unwrap();
    match ManagedPostgres::start(p.clone(), secrets.clone()).await { Err(Error::Database(m)) => assert!(m.contains("upgrade"), "{m}"), Err(e) => panic!("unexpected {e}"), Ok(_) => panic!("must refuse") }

    let _ = std::fs::remove_dir_all(&p.root);
}

#[tokio::test]
async fn repositories_jobs_dedup_applications_approvals() {
    let p = paths("repos");
    let pg = ManagedPostgres::start(p.clone(), Arc::new(MemorySecretStore::default())).await.expect("start");
    let pool = pg.pool().await;
    migrate(&pool).await.unwrap();

    // companies
    let c = repo::upsert_company(&pool, "Acme", "greenhouse", "acme", None, true).await.unwrap();
    let c2 = repo::upsert_company(&pool, "Acme Inc", "greenhouse", "acme", Some("https://acme.test/careers"), false).await.unwrap();
    assert_eq!(c.id, c2.id, "same (ats, token) is one company");

    // jobs: insert, refresh, published vs discovered
    let mut j1 = job(AtsKind::Greenhouse, "acme", "1", "Acme", "Backend Engineer", "Remote - US");
    let o1 = repo::upsert_job(&pool, Some(c.id), &j1).await.unwrap();
    assert!(o1.is_new);
    let row = repo::get_job(&pool, o1.id).await.unwrap();
    assert!(row.published_at.is_none(), "published_at must stay NULL when the source gave none");
    let discovered = row.discovered_at;
    j1.published_at = Some(Utc::now() - chrono::Duration::days(3));
    j1.title = "Backend Engineer II".into();
    let o1b = repo::upsert_job(&pool, Some(c.id), &j1).await.unwrap();
    assert!(!o1b.is_new);
    assert_eq!(o1b.id, o1.id);
    let row = repo::get_job(&pool, o1.id).await.unwrap();
    assert_eq!(row.title, "Backend Engineer II");
    assert!(row.published_at.is_some());
    assert_eq!(row.discovered_at, discovered, "discovery date never changes on refresh");

    // cross-source duplicate
    let j_dup = job(AtsKind::Lever, "acme", "L-9", "ACME", "Backend  Engineer II", "remote - us");
    let od = repo::upsert_job(&pool, None, &j_dup).await.unwrap();
    assert!(od.is_new);
    assert_eq!(od.duplicate_of, Some(o1.id));
    // same-board look-alike is NOT a duplicate
    let j_same = job(AtsKind::Greenhouse, "acme", "2", "Acme", "Backend Engineer II", "Remote - US");
    assert_eq!(repo::upsert_job(&pool, None, &j_same).await.unwrap().duplicate_of, None);

    // closing missing jobs
    let closed = repo::close_missing_jobs(&pool, "greenhouse", "acme", &["1".into()]).await.unwrap();
    assert_eq!(closed, 1);
    let reopened = repo::upsert_job(&pool, None, &j_same).await.unwrap();
    assert!(!reopened.is_new);
    assert!(repo::get_job(&pool, reopened.id).await.unwrap().closed_at.is_none());

    // listing, filtering, pagination, SQL-injection-safe search
    for i in 0..25 {
        repo::upsert_job(&pool, None, &job(AtsKind::Ashby, "bulk", &format!("b{i}"), "Bulk Co", &format!("Engineer {i}"), "NYC")).await.unwrap();
    }
    let q = repo::JobQuery { limit: 10, offset: 0, ..Default::default() };
    let (page1, total) = repo::query_jobs(&pool, &q).await.unwrap();
    assert_eq!(page1.len(), 10);
    assert!(total >= 26);
    let (page3, _) = repo::query_jobs(&pool, &repo::JobQuery { limit: 10, offset: 20, ..Default::default() }).await.unwrap();
    assert!(!page3.is_empty());
    let evil = repo::JobQuery { search: Some("'; DROP TABLE jobs; --".into()), limit: 10, ..Default::default() };
    let (none, _) = repo::query_jobs(&pool, &evil).await.unwrap();
    assert!(none.is_empty());
    assert!(repo::query_jobs(&pool, &q).await.is_ok(), "jobs table must still exist");

    // scores
    repo::upsert_score(&pool, o1.id, 82.5, &serde_json::json!({"skills": 40})).await.unwrap();
    let (hi, _) = repo::query_jobs(&pool, &repo::JobQuery { min_score: Some(80.0), limit: 10, ..Default::default() }).await.unwrap();
    assert_eq!(hi.len(), 1);

    // applications & duplicate prevention
    let app = repo::ensure_application(&pool, o1.id, ApplicationStatus::Shortlisted, Some(82.5)).await.unwrap();
    let again = repo::ensure_application(&pool, o1.id, ApplicationStatus::Shortlisted, None).await.unwrap();
    assert_eq!(app.id, again.id, "one application per job");

    // cannot mark applied without an executed approval
    match repo::set_application_status(&pool, app.id, ApplicationStatus::Applied).await {
        Err(Error::ApprovalRequired(_)) => {}
        other => panic!("expected ApprovalRequired, got {other:?}"),
    }
    let ap = repo::create_approval(&pool, ApprovalKind::SubmitApplication, Some(app.id), Some(o1.id), "Submit to Acme", &serde_json::json!({"fields": {}}), "submit:1").await.unwrap();
    let ap_again = repo::create_approval(&pool, ApprovalKind::SubmitApplication, Some(app.id), Some(o1.id), "Submit to Acme", &serde_json::json!({}), "submit:1").await.unwrap();
    assert_eq!(ap.id, ap_again.id, "idempotent approvals");
    // executing before approval is impossible
    assert!(matches!(repo::finish_approval(&pool, ap.id, true, &serde_json::json!({})).await, Err(Error::ApprovalRequired(_))));
    repo::decide_approval(&pool, ap.id, true).await.unwrap();
    assert!(matches!(repo::decide_approval(&pool, ap.id, false).await, Err(Error::Conflict(_))), "decide only once");
    repo::finish_approval(&pool, ap.id, true, &serde_json::json!({"ok": true})).await.unwrap();
    let applied = repo::set_application_status(&pool, app.id, ApplicationStatus::Applied).await.unwrap();
    assert!(applied.applied_at.is_some());

    // duplicate submitted application for the same dedup key (the Lever twin) is blocked at DB level
    let twin = repo::ensure_application(&pool, od.id, ApplicationStatus::Shortlisted, None).await.unwrap();
    let ap2 = repo::create_approval(&pool, ApprovalKind::SubmitApplication, Some(twin.id), Some(od.id), "Twin", &serde_json::json!({}), "submit:2").await.unwrap();
    repo::decide_approval(&pool, ap2.id, true).await.unwrap();
    repo::finish_approval(&pool, ap2.id, true, &serde_json::json!({})).await.unwrap();
    assert!(matches!(repo::set_application_status(&pool, twin.id, ApplicationStatus::Applied).await, Err(Error::Conflict(_))), "duplicate submission blocked");

    // stats & listing
    let st = repo::stats(&pool, 60.0).await.unwrap();
    assert!(st.total_jobs >= 26);
    let (apps, n) = repo::list_applications(&pool, &repo::ApplicationQuery { status: Some("applied".into()), limit: 10, ..Default::default() }).await.unwrap();
    assert_eq!((apps.len(), n), (1, 1));

    // emails + writing DNA + export + delete
    let e = repo::insert_email(&pool, Some(o1.id), "cold_email", Some("a@b.test"), "Hi", "Body", None, None).await.unwrap();
    let e = repo::set_email_status(&pool, e.id, "sent", Some("gm1"), Some("th1"), None).await.unwrap();
    assert!(e.sent_at.is_some());
    assert!(repo::update_email_draft(&pool, e.id, None, "x", "y").await.is_err(), "sent emails are immutable");
    repo::add_writing_sample(&pool, "pasted", None, "Hello there").await.unwrap();
    repo::save_writing_profile(&pool, &serde_json::json!({"formality": 0.3}), false).await.unwrap();
    let ex = repo::export_all(&pool).await.unwrap();
    assert_eq!(ex["writing_samples"].as_array().unwrap().len(), 1);
    repo::delete_writing_dna(&pool).await.unwrap();
    assert!(repo::get_writing_profile(&pool).await.unwrap().is_none());
    repo::delete_all_user_data(&pool, false).await.unwrap();
    assert_eq!(repo::export_all(&pool).await.unwrap()["applications"].as_array().unwrap().len(), 0);

    pg.stop().await.unwrap();
    let _ = std::fs::remove_dir_all(&p.root);
}
