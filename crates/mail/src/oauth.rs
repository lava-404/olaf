use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::{DateTime, Duration, Utc};
use olaf_core::secrets::SecretStore;
use olaf_core::{Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

pub const TOKEN_KEY: &str = "gmail.tokens";

#[derive(Debug, Clone)]
pub struct Scopes(pub Vec<String>);
impl Scopes {
    /// Narrowest useful set: send mail + know which account is connected.
    pub fn send_only() -> Self { Self(vec!["openid".into(), "email".into(), "https://www.googleapis.com/auth/gmail.send".into()]) }
    /// Adds a RESTRICTED scope (metadata only) used to detect replies for follow-up suggestions.
    pub fn with_reply_tracking() -> Self { let mut s = Self::send_only(); s.0.push("https://www.googleapis.com/auth/gmail.metadata".into()); s }
}

#[derive(Debug, Clone)]
pub struct OAuthConfig {
    /// The shared desktop OAuth client. Per Google, a desktop client "secret" is not confidential.
    pub client_id: String,
    pub client_secret: Option<String>,
    pub auth_url: String,
    pub token_url: String,
    pub revoke_url: String,
    pub scopes: Scopes,
}

impl OAuthConfig {
    pub fn google(client_id: impl Into<String>, client_secret: Option<String>, scopes: Scopes) -> Self {
        Self { client_id: client_id.into(), client_secret, auth_url: "https://accounts.google.com/o/oauth2/v2/auth".into(), token_url: "https://oauth2.googleapis.com/token".into(), revoke_url: "https://oauth2.googleapis.com/revoke".into(), scopes }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: DateTime<Utc>,
    pub scope: String,
    pub email: Option<String>,
}

#[derive(Deserialize)]
struct TokenResponse { access_token: String, expires_in: i64, refresh_token: Option<String>, #[serde(default)] scope: String, id_token: Option<String> }

/// A started authorization: open `auth_url` in the user's browser, then call `OAuthClient::complete`.
pub struct AuthSession {
    pub auth_url: String,
    state: String,
    verifier: String,
    redirect_uri: String,
    listener: TcpListener,
}

#[derive(Clone)]
pub struct OAuthClient {
    cfg: OAuthConfig,
    http: reqwest::Client,
    secrets: Arc<dyn SecretStore>,
    refresh_lock: Arc<Mutex<()>>,
}

fn rand_string(n_uuids: usize) -> String { (0..n_uuids).map(|_| uuid::Uuid::new_v4().simple().to_string()).collect() }

pub fn pkce_challenge(verifier: &str) -> String { URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())) }

impl OAuthClient {
    pub fn new(cfg: OAuthConfig, secrets: Arc<dyn SecretStore>) -> Self {
        Self { cfg, http: reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).build().expect("http client"), secrets, refresh_lock: Default::default() }
    }

    pub fn is_configured(&self) -> bool { !self.cfg.client_id.trim().is_empty() }

    /// Binds a loopback listener on a free port and builds the consent URL (PKCE S256 + random state).
    pub async fn begin(&self) -> Result<AuthSession> {
        if !self.is_configured() { return Err(Error::Invalid("Gmail OAuth client is not configured in this build (see docs/GMAIL.md)".into())); }
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let redirect_uri = format!("http://127.0.0.1:{port}/callback");
        let (state, verifier) = (rand_string(2), rand_string(3));
        let mut u = url::Url::parse(&self.cfg.auth_url).map_err(|e| Error::Invalid(e.to_string()))?;
        u.query_pairs_mut()
            .append_pair("client_id", &self.cfg.client_id)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", &self.cfg.scopes.0.join(" "))
            .append_pair("state", &state)
            .append_pair("code_challenge", &pkce_challenge(&verifier))
            .append_pair("code_challenge_method", "S256")
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent");
        Ok(AuthSession { auth_url: u.to_string(), state, verifier, redirect_uri, listener })
    }

    /// Wait for the browser redirect, validate state, exchange the code, store tokens.
    pub async fn complete(&self, session: AuthSession, timeout: std::time::Duration) -> Result<StoredTokens> {
        let code = tokio::time::timeout(timeout, wait_for_code(&session.listener, &session.state)).await.map_err(|_| Error::Other("timed out waiting for Google sign-in".into()))??;
        let mut form = vec![("grant_type", "authorization_code".to_string()), ("code", code), ("redirect_uri", session.redirect_uri.clone()), ("client_id", self.cfg.client_id.clone()), ("code_verifier", session.verifier.clone())];
        if let Some(s) = &self.cfg.client_secret { form.push(("client_secret", s.clone())); }
        let tr = self.token_request(&form).await?;
        let email = tr.id_token.as_deref().and_then(email_from_id_token);
        let tokens = StoredTokens { access_token: tr.access_token, refresh_token: tr.refresh_token, expires_at: Utc::now() + Duration::seconds(tr.expires_in), scope: tr.scope, email };
        if tokens.refresh_token.is_none() { return Err(Error::Other("Google did not return a refresh token; revoke olaf's access in your Google account and try again".into())); }
        self.save(&tokens)?;
        Ok(tokens)
    }

    async fn token_request(&self, form: &[(&str, String)]) -> Result<TokenResponse> {
        let resp = self.http.post(&self.cfg.token_url).form(form).send().await.map_err(|e| Error::Network(e.without_url().to_string()))?;
        let status = resp.status();
        let body = resp.text().await.map_err(|e| Error::Network(e.to_string()))?;
        if !status.is_success() {
            let err = serde_json::from_str::<serde_json::Value>(&body).ok().and_then(|v| v.get("error").and_then(|e| e.as_str()).map(String::from)).unwrap_or_default();
            // Never include the response body in errors: it may echo credentials.
            return Err(if err == "invalid_grant" { Error::Other("Gmail authorization expired or was revoked; reconnect your account".into()) } else { Error::Network(format!("token endpoint returned HTTP {status} {err}")) });
        }
        serde_json::from_str(&body).map_err(|e| Error::Network(format!("bad token response: {e}")))
    }

    pub fn load(&self) -> Result<Option<StoredTokens>> {
        match self.secrets.get(TOKEN_KEY)? { Some(s) => Ok(serde_json::from_str(&s).ok()), None => Ok(None) }
    }
    fn save(&self, t: &StoredTokens) -> Result<()> { self.secrets.set(TOKEN_KEY, &serde_json::to_string(t)?) }
    pub fn is_connected(&self) -> bool { self.load().ok().flatten().map(|t| t.refresh_token.is_some()).unwrap_or(false) }
    pub fn connected_email(&self) -> Option<String> { self.load().ok().flatten().and_then(|t| t.email) }

    /// A valid access token, refreshing if it expires within 60 s. On `invalid_grant` the stored tokens are cleared.
    pub async fn access_token(&self) -> Result<String> {
        let _g = self.refresh_lock.lock().await;
        let t = self.load()?.ok_or_else(|| Error::Other("Gmail is not connected".into()))?;
        if t.expires_at > Utc::now() + Duration::seconds(60) { return Ok(t.access_token); }
        self.refresh_locked(t).await
    }

    /// Force a refresh (used after a 401).
    pub async fn force_refresh(&self) -> Result<String> {
        let _g = self.refresh_lock.lock().await;
        let t = self.load()?.ok_or_else(|| Error::Other("Gmail is not connected".into()))?;
        self.refresh_locked(t).await
    }

    async fn refresh_locked(&self, mut t: StoredTokens) -> Result<String> {
        let rt = t.refresh_token.clone().ok_or_else(|| Error::Other("no refresh token; reconnect Gmail".into()))?;
        let mut form = vec![("grant_type", "refresh_token".to_string()), ("refresh_token", rt), ("client_id", self.cfg.client_id.clone())];
        if let Some(s) = &self.cfg.client_secret { form.push(("client_secret", s.clone())); }
        match self.token_request(&form).await {
            Ok(tr) => {
                t.access_token = tr.access_token; t.expires_at = Utc::now() + Duration::seconds(tr.expires_in);
                if let Some(r) = tr.refresh_token { t.refresh_token = Some(r); }
                self.save(&t)?;
                Ok(t.access_token)
            }
            Err(e) => { if e.to_string().contains("reconnect") { let _ = self.secrets.delete(TOKEN_KEY); } Err(e) }
        }
    }

    /// Disconnect: revoke at Google (best effort) and delete local tokens.
    pub async fn disconnect(&self) -> Result<()> {
        if let Some(t) = self.load()? {
            let tok = t.refresh_token.unwrap_or(t.access_token);
            let _ = self.http.post(&self.cfg.revoke_url).form(&[("token", tok)]).send().await;
        }
        self.secrets.delete(TOKEN_KEY)
    }
}

fn email_from_id_token(jwt: &str) -> Option<String> {
    // Only used for display; the token comes straight from Google's token endpoint over TLS.
    let payload = jwt.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload).ok()?;
    serde_json::from_slice::<serde_json::Value>(&bytes).ok()?.get("email")?.as_str().map(String::from)
}

async fn wait_for_code(listener: &TcpListener, expected_state: &str) -> Result<String> {
    loop {
        let (mut sock, _) = listener.accept().await?;
        let mut buf = vec![0u8; 8192];
        let n = sock.read(&mut buf).await?;
        let req = String::from_utf8_lossy(&buf[..n]).to_string();
        let target = req.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/").to_string();
        let respond = |body: &str| format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}", body.len(), body);
        if !target.starts_with("/callback") {
            let _ = sock.write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").await; continue;
        }
        let u = url::Url::parse(&format!("http://127.0.0.1{target}")).map_err(|e| Error::Invalid(e.to_string()))?;
        let q: std::collections::HashMap<_, _> = u.query_pairs().into_owned().collect();
        if let Some(err) = q.get("error") {
            let _ = sock.write_all(respond("<h3>olaf: sign-in was not completed.</h3>You can close this tab.").as_bytes()).await;
            return Err(Error::Other(format!("Google sign-in failed: {err}")));
        }
        if q.get("state").map(String::as_str) != Some(expected_state) {
            // Ignore stray/forged requests (CSRF) and keep waiting for the genuine redirect.
            let _ = sock.write_all(respond("<h3>olaf: invalid request.</h3>").as_bytes()).await; continue;
        }
        let Some(code) = q.get("code") else { continue };
        let _ = sock.write_all(respond("<h3>olaf is connected to Gmail.</h3>You can close this tab and return to the app.").as_bytes()).await;
        return Ok(code.clone());
    }
}
