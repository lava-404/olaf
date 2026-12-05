//! Gmail tests. IMPORTANT: Google's servers are replaced by a local wiremock server, so these are MOCKED
//! API tests of olaf's real OAuth/MIME/HTTP code. They are NOT a live Gmail integration test; see docs/GMAIL.md
//! for the manual live-test procedure (requires a Google OAuth client and a test account).
use base64::{engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD}, Engine};
use olaf_core::secrets::{MemorySecretStore, SecretStore};
use olaf_core::Error;
use olaf_mail::oauth::{pkce_challenge, TOKEN_KEY};
use olaf_mail::*;
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

fn cfg(srv: &MockServer) -> OAuthConfig {
    OAuthConfig { client_id: "client-123".into(), client_secret: Some("shh".into()), auth_url: "https://accounts.example.test/auth".into(), token_url: format!("{}/token", srv.uri()), revoke_url: format!("{}/revoke", srv.uri()), scopes: Scopes::send_only() }
}
fn id_token(email: &str) -> String { format!("x.{}.y", URL_SAFE_NO_PAD.encode(json!({"email": email}).to_string())) }

/// Plays the browser: parse the consent URL, then hit the loopback redirect.
async fn browser(auth_url: &str, code: &str, state_override: Option<&str>) -> (String, String) {
    let u = url::Url::parse(auth_url).unwrap();
    let q: std::collections::HashMap<_, _> = u.query_pairs().into_owned().collect();
    let state = state_override.unwrap_or(&q["state"]).to_string();
    let _ = reqwest::get(format!("{}?code={code}&state={state}", q["redirect_uri"])).await;
    (q["code_challenge"].clone(), q["state"].clone())
}

struct TokenServer { challenge: Arc<Mutex<Option<String>>>, grants: Arc<Mutex<Vec<String>>> }
impl Respond for TokenServer {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let body = String::from_utf8_lossy(&req.body).to_string();
        let form: std::collections::HashMap<String, String> = url::form_urlencoded::parse(body.as_bytes()).into_owned().collect();
        self.grants.lock().unwrap().push(form["grant_type"].clone());
        match form["grant_type"].as_str() {
            "authorization_code" => {
                let ok = self.challenge.lock().unwrap().as_deref() == Some(pkce_challenge(&form["code_verifier"]).as_str()) && form["code"] == "auth-code-1" && form["client_secret"] == "shh";
                if ok { ResponseTemplate::new(200).set_body_json(json!({"access_token": "at-1", "expires_in": 3600, "refresh_token": "rt-1", "scope": "openid email gmail.send", "id_token": id_token("me@example.test")})) }
                else { ResponseTemplate::new(400).set_body_json(json!({"error": "invalid_grant"})) }
            }
            "refresh_token" if form["refresh_token"] == "rt-1" => ResponseTemplate::new(200).set_body_json(json!({"access_token": "at-2", "expires_in": 3600})),
            _ => ResponseTemplate::new(400).set_body_json(json!({"error": "invalid_grant", "error_description": "Token has been expired or revoked."})),
        }
    }
}

async fn connect(srv: &MockServer, secrets: Arc<dyn SecretStore>) -> (OAuthClient, Arc<Mutex<Vec<String>>>) {
    let challenge = Arc::new(Mutex::new(None)); let grants = Arc::new(Mutex::new(vec![]));
    Mock::given(method("POST")).and(path("/token")).respond_with(TokenServer { challenge: challenge.clone(), grants: grants.clone() }).mount(srv).await;
    let oauth = OAuthClient::new(cfg(srv), secrets);
    let session = oauth.begin().await.unwrap();
    let auth_url = session.auth_url.clone();
    let q: std::collections::HashMap<_, _> = url::Url::parse(&auth_url).unwrap().query_pairs().into_owned().collect();
    *challenge.lock().unwrap() = Some(q["code_challenge"].clone()); // known before the code exchange can happen
    let o2 = oauth.clone();
    let h = tokio::spawn(async move { o2.complete(session, Duration::from_secs(10)).await });
    browser(&auth_url, "auth-code-1", None).await;
    h.await.unwrap().expect("oauth flow");
    (oauth, grants)
}

#[tokio::test]
async fn oauth_pkce_flow_stores_tokens_and_builds_correct_consent_url() {
    let srv = MockServer::start().await;
    let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::default());
    let (oauth, _) = connect(&srv, secrets.clone()).await;
    assert!(oauth.is_connected());
    assert_eq!(oauth.connected_email().as_deref(), Some("me@example.test"));
    let s = secrets.get(TOKEN_KEY).unwrap().unwrap();
    assert!(s.contains("rt-1"));

    // consent URL properties
    let session = oauth.begin().await.unwrap();
    let q: std::collections::HashMap<_, _> = url::Url::parse(&session.auth_url).unwrap().query_pairs().into_owned().collect();
    assert_eq!(q["response_type"], "code");
    assert_eq!(q["code_challenge_method"], "S256");
    assert_eq!(q["access_type"], "offline");
    assert!(q["redirect_uri"].starts_with("http://127.0.0.1:") && q["redirect_uri"].ends_with("/callback"));
    assert!(q["scope"].contains("gmail.send") && !q["scope"].contains("readonly") && !q["scope"].contains("gmail.metadata") && !q["scope"].contains("mail.google.com"), "least privilege by default: {}", q["scope"]);
    assert!(q["state"].len() >= 32 && q["code_challenge"].len() >= 43);
    // scopes opt-in
    assert!(Scopes::with_reply_tracking().0.iter().any(|s| s.ends_with("gmail.metadata")));
}

#[tokio::test]
async fn forged_state_is_ignored_and_user_denial_is_reported() {
    let srv = MockServer::start().await;
    let oauth = OAuthClient::new(cfg(&srv), Arc::new(MemorySecretStore::default()));
    // forged redirect (wrong state) must not complete the flow; the genuine one afterwards must
    Mock::given(method("POST")).and(path("/token")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"access_token":"a","expires_in":3600,"refresh_token":"r"}))).mount(&srv).await;
    let session = oauth.begin().await.unwrap(); let u = session.auth_url.clone();
    let o = oauth.clone();
    let h = tokio::spawn(async move { o.complete(session, Duration::from_secs(10)).await });
    browser(&u, "evil", Some("wrong-state")).await;
    assert!(!h.is_finished(), "forged state must not complete the flow");
    browser(&u, "good", None).await;
    assert!(h.await.unwrap().is_ok());

    // user clicks "Deny"
    let session = oauth.begin().await.unwrap();
    let q: std::collections::HashMap<_, _> = url::Url::parse(&session.auth_url).unwrap().query_pairs().into_owned().collect();
    let o = oauth.clone();
    let h = tokio::spawn(async move { o.complete(session, Duration::from_secs(10)).await });
    let _ = reqwest::get(format!("{}?error=access_denied&state={}", q["redirect_uri"], q["state"])).await;
    assert!(matches!(h.await.unwrap(), Err(Error::Other(m)) if m.contains("access_denied")));

    // nobody ever signs in -> timeout
    let session = oauth.begin().await.unwrap();
    assert!(oauth.complete(session, Duration::from_millis(200)).await.is_err());

    // unconfigured build
    let un = OAuthClient::new(OAuthConfig { client_id: String::new(), ..cfg(&srv) }, Arc::new(MemorySecretStore::default()));
    assert!(matches!(un.begin().await, Err(Error::Invalid(m)) if m.contains("not configured")));
}

#[tokio::test]
async fn tokens_refresh_when_expired_and_clear_on_revocation() {
    let srv = MockServer::start().await;
    let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::default());
    let (oauth, grants) = connect(&srv, secrets.clone()).await;
    assert_eq!(oauth.access_token().await.unwrap(), "at-1", "fresh token is reused, no refresh");
    assert_eq!(grants.lock().unwrap().iter().filter(|g| *g == "refresh_token").count(), 0);

    // expire it
    let mut t = oauth.load().unwrap().unwrap(); t.expires_at = chrono::Utc::now() - chrono::Duration::minutes(1);
    secrets.set(TOKEN_KEY, &serde_json::to_string(&t).unwrap()).unwrap();
    assert_eq!(oauth.access_token().await.unwrap(), "at-2");
    assert_eq!(oauth.load().unwrap().unwrap().refresh_token.as_deref(), Some("rt-1"), "refresh token retained");

    // Google revokes access -> invalid_grant -> local tokens cleared, user told to reconnect
    let mut t = oauth.load().unwrap().unwrap(); t.expires_at = chrono::Utc::now() - chrono::Duration::minutes(1); t.refresh_token = Some("revoked".into());
    secrets.set(TOKEN_KEY, &serde_json::to_string(&t).unwrap()).unwrap();
    let e = oauth.access_token().await.unwrap_err();
    assert!(e.to_string().contains("reconnect") && !e.to_string().contains("revoked."), "{e}");
    assert!(!oauth.is_connected());
}

#[tokio::test]
async fn disconnect_revokes_remotely_and_deletes_local_tokens() {
    let srv = MockServer::start().await;
    let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::default());
    let (oauth, _) = connect(&srv, secrets.clone()).await;
    Mock::given(method("POST")).and(path("/revoke")).respond_with(ResponseTemplate::new(200)).expect(1).mount(&srv).await;
    oauth.disconnect().await.unwrap();
    assert!(secrets.get(TOKEN_KEY).unwrap().is_none());
    assert!(!oauth.is_connected());
}

fn decode_raw(req: &Request) -> (String, serde_json::Value) {
    let v: serde_json::Value = serde_json::from_slice(&req.body).unwrap();
    (String::from_utf8(URL_SAFE_NO_PAD.decode(v["raw"].as_str().unwrap()).unwrap()).unwrap(), v)
}

#[tokio::test]
async fn send_builds_valid_mime_with_attachment_and_handles_401_refresh() {
    let srv = MockServer::start().await;
    let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::default());
    let (oauth, grants) = connect(&srv, secrets).await;
    let gmail = GmailClient::with_base(oauth, &srv.uri());

    let captured: Arc<Mutex<Vec<Request>>> = Default::default();
    struct Send(Arc<Mutex<Vec<Request>>>);
    impl Respond for Send { fn respond(&self, r: &Request) -> ResponseTemplate {
        self.0.lock().unwrap().push(r.clone());
        // first call carries the stale token -> 401; after refresh it carries at-2 -> 200
        if r.headers.get("authorization").unwrap().to_str().unwrap() == "Bearer at-1" { ResponseTemplate::new(401).set_body_json(json!({"error":{"message":"Invalid Credentials"}})) }
        else { ResponseTemplate::new(200).set_body_json(json!({"id": "msg1", "threadId": "thr1"})) } } }
    Mock::given(method("POST")).and(path("/gmail/v1/users/me/messages/send")).respond_with(Send(captured.clone())).mount(&srv).await;

    let msg = OutgoingMessage { to: "recruiter@acme.test".into(), subject: "Backend Engineer – Lavanya".into(), body: "Hi Sam,\n\nI built a Rust service. ünïcode ✓\n\nBest,\nLavanya".into(),
        attachments: vec![Attachment { filename: "resume.pdf".into(), mime: "application/pdf".into(), bytes: b"%PDF-1.4 fake pdf bytes".to_vec() }], in_reply_to: None };
    let sent = gmail.send(&msg, None).await.unwrap();
    assert_eq!(sent, SentMessage { id: "msg1".into(), thread_id: "thr1".into() });
    assert_eq!(captured.lock().unwrap().len(), 2, "one 401 then one retry");
    assert_eq!(grants.lock().unwrap().iter().filter(|g| *g == "refresh_token").count(), 1);

    let (raw, _) = decode_raw(&captured.lock().unwrap()[1]);
    assert!(raw.contains("To: recruiter@acme.test\r\n"));
    assert!(raw.contains("From: me@example.test\r\n"));
    assert!(raw.contains("Subject: =?UTF-8?B?"), "non-ASCII subject is RFC 2047 encoded");
    assert!(raw.contains("multipart/mixed") && raw.contains("filename=\"resume.pdf\"") && raw.contains("Content-Type: application/pdf"));
    let b64 = STANDARD.encode(b"%PDF-1.4 fake pdf bytes");
    assert!(raw.replace("\r\n", "").contains(&b64), "attachment bytes present");
    let body_b64: String = raw.split("Content-Transfer-Encoding: base64\r\n\r\n").nth(1).unwrap().split("\r\n--").next().unwrap().replace("\r\n", "");
    assert_eq!(String::from_utf8(STANDARD.decode(body_b64).unwrap()).unwrap(), "Hi Sam,\r\n\r\nI built a Rust service. ünïcode ✓\r\n\r\nBest,\r\nLavanya");
}

#[tokio::test]
async fn message_validation_blocks_header_injection_and_bad_addresses() {
    let base = OutgoingMessage { to: "a@b.test".into(), subject: "Hi".into(), body: "x".into(), ..Default::default() };
    assert!(base.to_raw(None).is_ok());
    for bad_to in ["a@b.test\r\nBcc: evil@x.test", "not-an-address", "a@b.test, c@d.test", "<a@b.test>", "a b@c.test", ""] {
        let m = OutgoingMessage { to: bad_to.into(), ..base.clone() };
        assert!(matches!(m.to_raw(None), Err(Error::Invalid(_))), "{bad_to:?}");
    }
    assert!(OutgoingMessage { subject: "Hi\r\nBcc: evil@x.test".into(), ..base.clone() }.to_raw(None).is_err());
    assert!(OutgoingMessage { subject: "  ".into(), ..base.clone() }.to_raw(None).is_err());
    assert!(OutgoingMessage { attachments: vec![Attachment { filename: "a\r\nX: y".into(), mime: "text/plain".into(), bytes: vec![] }], ..base.clone() }.to_raw(None).is_err());
    let reply = OutgoingMessage { in_reply_to: Some("<abc@mail.gmail.com>".into()), ..base }.to_raw(None).unwrap();
    assert!(String::from_utf8(URL_SAFE_NO_PAD.decode(reply).unwrap()).unwrap().contains("In-Reply-To: <abc@mail.gmail.com>"));
}

#[tokio::test]
async fn api_errors_are_typed_and_secret_free() {
    let srv = MockServer::start().await;
    let (oauth, _) = connect(&srv, Arc::new(MemorySecretStore::default())).await;
    let gmail = GmailClient::with_base(oauth, &srv.uri());
    Mock::given(method("GET")).and(path("/gmail/v1/users/me/profile")).and(header("authorization", "Bearer at-1")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"emailAddress": "me@example.test"}))).mount(&srv).await;
    assert_eq!(gmail.account_email().await.unwrap(), "me@example.test");
    Mock::given(method("POST")).and(path("/gmail/v1/users/me/messages/send")).respond_with(ResponseTemplate::new(429).insert_header("retry-after", "30")).mount(&srv).await;
    let m = OutgoingMessage { to: "a@b.test".into(), subject: "s".into(), body: "b".into(), ..Default::default() };
    assert!(matches!(gmail.send(&m, None).await, Err(Error::RateLimited { retry_after_secs: Some(30), .. })));
    assert!(matches!(gmail.thread_message_count("../x").await, Err(Error::Invalid(_))));
    let disconnected = GmailClient::with_base(OAuthClient::new(cfg(&srv), Arc::new(MemorySecretStore::default())), &srv.uri());
    assert!(disconnected.send(&m, None).await.is_err());
}
