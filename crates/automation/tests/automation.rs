//! Browser automation tests with REAL Chromium (Playwright) against LOCAL test pages served over HTTP.
//! The Chromium binary comes from OLAF_TEST_CHROMIUM (default /tmp/chromium; run `node sidecar/tools/get-test-chromium.mjs`).
//! These pages imitate common ATS form structure; they are not the real Greenhouse/Lever/Ashby sites.
use olaf_automation::*;
use olaf_core::profile::*;
use olaf_core::status::{ApprovalKind, ApprovalStatus};
use olaf_core::Error;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

const GREENHOUSE: &str = r#"<!doctype html><html><head><title>Apply - Acme</title></head><body>
<h1>Backend Engineer</h1>
<form id="app" method="POST" action="/submit" enctype="multipart/form-data">
 <label for="fn">First Name *</label><input id="fn" name="first_name" required>
 <label for="ln">Last Name *</label><input id="ln" name="last_name" required>
 <label for="em">Email *</label><input id="em" name="email" type="email" required>
 <label for="ph">Phone</label><input id="ph" name="phone" type="tel">
 <label for="li">LinkedIn Profile</label><input id="li" name="linkedin">
 <label for="gh">GitHub URL</label><input id="gh" name="github">
 <label for="cv">Resume/CV *</label><input id="cv" name="resume" type="file" style="display:none">
 <label for="wa">Are you legally authorized to work in the United States? *</label>
 <select id="wa" name="work_auth" required><option value="">Select</option><option value="yes">Yes</option><option value="no">No</option></select>
 <label for="g">Gender</label><select id="g" name="gender"><option value="">Select</option><option value="f">Female</option><option value="m">Male</option><option value="x">Decline to self-identify</option></select>
 <label for="why">Why do you want to work here? *</label><textarea id="why" name="why" required></textarea>
 <input id="trap" name="website2" tabindex="-1" style="position:absolute;left:-9999px" autocomplete="off">
 <input type="hidden" name="csrf" value="tok">
 <button type="submit">Submit Application</button>
</form></body></html>"#;

struct Srv { base: String, hits: Arc<Mutex<Vec<String>>>, posts: Arc<Mutex<Vec<Vec<u8>>>> }

fn serve() -> Srv {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.server_addr());
    let (hits, posts) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
    let (h2, p2) = (hits.clone(), posts.clone());
    std::thread::spawn(move || {
        for mut req in server.incoming_requests() {
            let (h, p) = (h2.clone(), p2.clone());
            std::thread::spawn(move || {
                let url = req.url().to_string();
                h.lock().unwrap().push(format!("{} {}", req.method(), url));
                let html = |b: &str| tiny_http::Response::from_string(b.to_string()).with_header("Content-Type: text/html".parse::<tiny_http::Header>().unwrap());
                let _ = match (req.method().as_str(), url.as_str()) {
                    ("POST", "/submit") => { let mut body = vec![]; std::io::Read::read_to_end(req.as_reader(), &mut body).unwrap(); p.lock().unwrap().push(body); req.respond(html("<html><title>Done</title><body><h2>Thank you for applying!</h2>We have received your application.</body></html>")) }
                    (_, "/greenhouse.html") => req.respond(html(GREENHOUSE)),
                    (_, "/captcha.html") => req.respond(html(r#"<html><body><form><input name=a> <div class="g-recaptcha" data-sitekey="x"></div><button type=submit>Submit</button></form></body></html>"#)),
                    (_, "/login.html") => req.respond(html(r#"<html><body><form><input name=u><input type=password name=p><button>Sign in</button></form></body></html>"#)),
                    (_, "/plain.html") => req.respond(html("<html><body><p>We are not hiring right now.</p></body></html>")),
                    (_, "/slow.html") => { std::thread::sleep(std::time::Duration::from_secs(25)); req.respond(html("<html>late</html>")) }
                    _ => req.respond(tiny_http::Response::empty(404)),
                };
            });
        }
    });
    Srv { base, hits, posts }
}

fn chromium() -> BrowserChoice {
    let p = PathBuf::from(std::env::var("OLAF_TEST_CHROMIUM").unwrap_or_else(|_| "/tmp/chromium".into()));
    assert!(p.exists(), "test Chromium missing at {p:?}: run `node sidecar/tools/get-test-chromium.mjs` (needs `npm ci` in sidecar/)");
    BrowserChoice { executable: p, managed: false, label: "test chromium".into() }
}
fn sidecar() -> Arc<Sidecar> { Arc::new(Sidecar::new(SidecarConfig::new("node", concat!(env!("CARGO_MANIFEST_DIR"), "/../../sidecar/olaf-sidecar.mjs")))) }

fn profile() -> Profile {
    let mut p = Profile::default();
    p.contact = Contact { full_name: Some("Lavanya Test".into()), email: Some("lav@example.test".into()), phone: Some("+91 98765 43210".into()), location: Some("Mumbai".into()) };
    p.links = vec![Link { id: "l1".into(), label: "LinkedIn".into(), url: "https://linkedin.com/in/lavtest".into() }, Link { id: "l2".into(), label: "GitHub".into(), url: "https://github.com/lavtest".into() }];
    p
}
fn resume(dir: &tempfile::TempDir) -> PathBuf { let p = dir.path().join("Lavanya_Test_Resume.pdf"); std::fs::write(&p, b"%PDF-1.4\n%fake resume for upload test\n").unwrap(); p }
fn val<'a>(p: &'a Prepared, label_contains: &str) -> Option<String> {
    let id = p.fields.iter().find(|f| f.label.contains(label_contains))?.id.clone();
    p.form_values.iter().find(|v| v["id"] == id).and_then(|v| v["value"].as_str().map(String::from))
}
fn chromium_procs() -> usize { String::from_utf8_lossy(&std::process::Command::new("sh").args(["-c", "pgrep -fc '/tmp/chromium' || true"]).output().unwrap().stdout).trim().parse().unwrap_or(0) }

#[tokio::test]
async fn nothing_is_started_until_a_workflow_needs_the_browser() {
    let s = sidecar();
    assert!(!s.is_running().await && s.pid().await.is_none(), "constructing the sidecar spawns nothing");
}

#[tokio::test]
async fn detect_fill_upload_review_then_approved_submit() {
    let srv = serve(); let dir = tempfile::tempdir().unwrap(); let sc = sidecar();
    let shot = dir.path().join("preview.png");
    let (session, outcome) = FormSession::prepare(&sc, &chromium(), true, &format!("{}/greenhouse.html", srv.base), &profile(), Some(&resume(&dir)), &HashMap::new(), Some(&shot)).await.unwrap();
    let PrepareOutcome::Ready(p) = outcome else { panic!("expected Ready, got {outcome:?}") };

    // detection: visible fields found, honeypot + hidden input skipped, labels resolved
    let labels: Vec<_> = p.fields.iter().map(|f| f.label.as_str()).collect();
    assert!(labels.iter().any(|l| l.starts_with("First Name")) && labels.iter().any(|l| l.contains("Resume")), "{labels:?}");
    assert!(!p.fields.iter().any(|f| f.name == "website2" || f.name == "csrf"), "honeypot/hidden fields must not be touched");
    assert!(p.fields.iter().find(|f| f.name == "email").unwrap().required);
    assert!(p.fields.iter().find(|f| f.name == "work_auth").unwrap().options.len() == 2);

    // autofill from the verified profile only
    assert_eq!(val(&p, "First Name").as_deref(), Some("Lavanya"));
    assert_eq!(val(&p, "Last Name").as_deref(), Some("Test"));
    assert_eq!(val(&p, "Email").as_deref(), Some("lav@example.test"));
    assert_eq!(val(&p, "LinkedIn").as_deref(), Some("https://linkedin.com/in/lavtest"));
    assert_eq!(val(&p, "GitHub").as_deref(), Some("https://github.com/lavtest"));
    assert_eq!(val(&p, "Resume").as_deref(), Some("Lavanya_Test_Resume.pdf"), "resume uploaded into the (hidden) file input");

    // never guessed: eligibility, EEO demographics, and free-text questions stay EMPTY and are reported
    assert_eq!(val(&p, "legally authorized").as_deref(), Some(""));
    assert_eq!(val(&p, "Gender").as_deref(), Some(""));
    assert_eq!(val(&p, "Why do you want").as_deref(), Some(""));
    let un: HashMap<_, _> = p.mapping.unanswered.iter().map(|u| (u.label.clone(), u.sensitive)).collect();
    assert_eq!(un.get("Are you legally authorized to work in the United States? *"), Some(&true));
    assert_eq!(un.get("Gender"), Some(&true));
    assert_eq!(un.get("Why do you want to work here? *"), Some(&false));
    assert_eq!(p.unanswered_required.len(), 2);
    assert!(shot.exists() && std::fs::metadata(&shot).unwrap().len() > 1000, "preview screenshot written");

    // filled, but NOTHING submitted yet
    assert!(srv.posts.lock().unwrap().is_empty());

    // approval gating: pending / rejected / wrong-kind approvals cannot produce an ApprovedSubmit
    for st in [ApprovalStatus::Pending, ApprovalStatus::Rejected, ApprovalStatus::Cancelled, ApprovalStatus::Executed] {
        assert!(matches!(ApprovedSubmit::new(Uuid::new_v4(), ApprovalKind::SubmitApplication, st), Err(Error::ApprovalRequired(_))), "{st:?}");
    }
    assert!(ApprovedSubmit::new(Uuid::new_v4(), ApprovalKind::SendEmail, ApprovalStatus::Approved).is_err());
    // the sidecar itself also refuses a submit that was never armed
    assert!(sc.request("submit", serde_json::json!({"token": "forged"})).await.is_err());
    assert!(srv.posts.lock().unwrap().is_empty(), "still nothing submitted");

    // approved: submit really posts the filled form, including the uploaded file
    let approved = ApprovedSubmit::new(Uuid::new_v4(), ApprovalKind::SubmitApplication, ApprovalStatus::Approved).unwrap();
    // The user answers the questions olaf refuses to answer by itself is covered in the next test; here the required
    // fields are empty so the browser's own validation blocks submission:
    let r = session.submit(&approved).await.unwrap();
    assert!(!r.confirmed, "required fields were empty; the page must not claim success");
    assert!(srv.posts.lock().unwrap().is_empty(), "HTML5 validation stopped an incomplete form: olaf does not force it");
    sc.shutdown().await;
}

#[tokio::test]
async fn user_answers_complete_the_form_and_approved_submit_posts_it_once() {
    let srv = serve(); let dir = tempfile::tempdir().unwrap(); let sc = sidecar();
    let mut answers = HashMap::new();
    answers.insert("Are you legally authorized to work in the United States? *".to_string(), "Yes".to_string());
    answers.insert("Why do you want to work here? *".to_string(), "I like building reliable backend systems.".to_string());
    answers.insert("Gender".to_string(), "Not a listed option".to_string()); // does not match an option -> must stay unanswered
    let (session, outcome) = FormSession::prepare(&sc, &chromium(), true, &format!("{}/greenhouse.html", srv.base), &profile(), Some(&resume(&dir)), &answers, None).await.unwrap();
    let PrepareOutcome::Ready(p) = outcome else { panic!("{outcome:?}") };
    assert_eq!(p.applied_answers, 2);
    assert_eq!(val(&p, "legally authorized").as_deref(), Some("yes"), "select answered by matching an option");
    assert_eq!(val(&p, "Gender").as_deref(), Some(""), "an answer that matches no option is never forced");
    assert!(p.unanswered_required.is_empty());
    assert!(srv.posts.lock().unwrap().is_empty());

    let approved = ApprovedSubmit::new(Uuid::new_v4(), ApprovalKind::SubmitApplication, ApprovalStatus::Approved).unwrap();
    let r = session.submit(&approved).await.unwrap();
    assert!(r.confirmed, "{r:?}");
    let posts = srv.posts.lock().unwrap();
    assert_eq!(posts.len(), 1, "exactly one submission");
    let body = String::from_utf8_lossy(&posts[0]).to_string();
    for needle in ["Lavanya", "lav@example.test", "I like building reliable backend systems.", "Lavanya_Test_Resume.pdf", "%PDF-1.4"] { assert!(body.contains(needle), "posted form lacks {needle}"); }
    assert!(!body.contains("name=\"website2\"\r\n\r\nx") && body.contains("name=\"website2\"\r\n\r\n\r\n"), "honeypot stayed empty");
    drop(posts);
    // a consumed session cannot submit again; arming is single-use at the sidecar too
    assert!(sc.request("submit", serde_json::json!({"token": "anything"})).await.is_err());
    assert_eq!(srv.posts.lock().unwrap().len(), 1);
    sc.shutdown().await;
}

#[tokio::test]
async fn captcha_login_and_unsupported_pages_are_handled_gracefully() {
    let srv = serve(); let sc = sidecar(); let b = chromium(); let none = HashMap::new();
    let (_, o) = FormSession::prepare(&sc, &b, true, &format!("{}/captcha.html", srv.base), &profile(), None, &none, None).await.unwrap();
    assert!(matches!(o, PrepareOutcome::NeedsHuman { ref reason, .. } if reason == "captcha"), "{o:?}");
    let (_, o) = FormSession::prepare(&sc, &b, true, &format!("{}/login.html", srv.base), &profile(), None, &none, None).await.unwrap();
    assert!(matches!(o, PrepareOutcome::NeedsHuman { ref reason, .. } if reason.contains("login")), "{o:?}");
    let (_, o) = FormSession::prepare(&sc, &b, true, &format!("{}/plain.html", srv.base), &profile(), None, &none, None).await.unwrap();
    assert!(matches!(o, PrepareOutcome::Unsupported { .. }), "{o:?}");
    assert!(srv.posts.lock().unwrap().is_empty());
    // non-http URLs are refused outright
    assert!(sc.request("open", serde_json::json!({"url": "file:///etc/passwd"})).await.is_err());
    sc.shutdown().await;
}

#[tokio::test]
async fn cancel_kills_the_sidecar_and_browser_immediately() {
    let srv = serve(); let sc = sidecar(); let b = chromium();
    let before = chromium_procs();
    let url = format!("{}/slow.html", srv.base);
    let sc2 = sc.clone();
    let task = tokio::spawn(async move { FormSession::prepare(&sc2, &b, true, &url, &profile(), None, &HashMap::new(), None).await.map(|_| ()) });
    // wait until the browser is up and the slow page request is in flight
    for _ in 0..400 { if srv.hits.lock().unwrap().iter().any(|h| h.contains("slow.html")) { break; } tokio::time::sleep(std::time::Duration::from_millis(100)).await; }
    assert!(srv.hits.lock().unwrap().iter().any(|h| h.contains("slow.html")), "browser never requested the slow page");
    assert!(chromium_procs() > before, "a browser process should be running");
    let t = std::time::Instant::now();
    sc.kill().await;
    let res = tokio::time::timeout(std::time::Duration::from_secs(5), task).await.expect("in-flight step must end promptly after cancel").unwrap();
    assert!(res.is_err(), "the interrupted step reports failure");
    for _ in 0..30 { if chromium_procs() <= before { break; } tokio::time::sleep(std::time::Duration::from_millis(100)).await; }
    assert!(chromium_procs() <= before, "no orphaned browser processes after cancel");
    println!("cancel -> everything stopped in {:?}", t.elapsed());
}

#[test]
fn mapping_rules_and_browser_discovery() {
    let fields: Vec<FormField> = serde_json::from_value(serde_json::json!([
        {"id":"a","type":"text","label":"Full Name"},{"id":"b","type":"text","label":"Current Company"},
        {"id":"c","type":"text","label":"Expected salary (USD)","required":true},{"id":"d","type":"text","label":"Do you require visa sponsorship?"},
        {"id":"e","type":"file","label":"Cover Letter"},{"id":"f","type":"file","label":"Upload your CV"},{"id":"g","type":"text","label":"What is your favorite color?"}
    ])).unwrap();
    let mut p = profile();
    p.experience = vec![Experience { id: "e1".into(), company: "Acme Labs".into(), title: "Intern".into(), location: None, start: None, end: None, bullets: vec![] }];
    let m = map_fields(&fields, &p);
    assert_eq!(m.fills.iter().map(|f| (f.id.as_str(), f.value.as_str())).collect::<Vec<_>>(), vec![("a", "Lavanya Test"), ("b", "Acme Labs")]);
    assert_eq!(m.resume_field.as_deref(), Some("f"));
    let sens: Vec<_> = m.unanswered.iter().filter(|u| u.sensitive).map(|u| u.id.as_str()).collect();
    assert_eq!(sens, vec!["c", "d"], "salary and sponsorship are never auto-answered");
    assert!(m.unanswered.iter().any(|u| u.id == "e" && !u.sensitive) && m.unanswered.iter().any(|u| u.id == "g"));
    // browser discovery
    let d = tempfile::tempdir().unwrap(); let fake = d.path().join("chrome"); std::fs::write(&fake, b"x").unwrap();
    let found = olaf_automation::browser::find_in([(fake.as_path(), "Fake")].into_iter()).unwrap();
    assert_eq!(found.executable, fake);
    assert!(olaf_automation::browser::choose(olaf_core::prefs::BrowserPreference::ManagedOnly, d.path()).is_none());
}

#[tokio::test]
async fn chromium_download_requires_explicit_consent() {
    let d = tempfile::tempdir().unwrap();
    let r = install_managed_chromium(false, std::path::Path::new("node"), d.path(), d.path()).await;
    assert!(matches!(r, Err(Error::ApprovalRequired(_))));
    assert!(!d.path().join("browsers").exists(), "nothing was downloaded or created without consent");
}
