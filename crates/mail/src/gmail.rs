use crate::mime::OutgoingMessage;
use crate::oauth::OAuthClient;
use olaf_core::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SentMessage { pub id: String, pub thread_id: String }

#[derive(Clone)]
pub struct GmailClient {
    oauth: OAuthClient,
    http: reqwest::Client,
    base: String,
}

impl GmailClient {
    pub fn new(oauth: OAuthClient) -> Self { Self::with_base(oauth, "https://gmail.googleapis.com") }
    pub fn with_base(oauth: OAuthClient, base: &str) -> Self {
        Self { oauth, http: reqwest::Client::builder().timeout(std::time::Duration::from_secs(60)).build().expect("http client"), base: base.trim_end_matches('/').into() }
    }
    pub fn oauth(&self) -> &OAuthClient { &self.oauth }

    /// One authenticated request with a single refresh-and-retry on 401.
    async fn call(&self, method: reqwest::Method, path: &str, body: Option<serde_json::Value>) -> Result<serde_json::Value> {
        let mut token = self.oauth.access_token().await?;
        for attempt in 0..2 {
            let mut rb = self.http.request(method.clone(), format!("{}{}", self.base, path)).bearer_auth(&token);
            if let Some(b) = &body { rb = rb.json(b); }
            let resp = rb.send().await.map_err(|e| Error::Network(e.without_url().to_string()))?;
            let st = resp.status();
            if st.as_u16() == 401 && attempt == 0 { token = self.oauth.force_refresh().await?; continue; }
            if st.as_u16() == 429 { return Err(Error::RateLimited { source_name: "gmail".into(), retry_after_secs: resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()) }); }
            let text = resp.text().await.map_err(|e| Error::Network(e.to_string()))?;
            if !st.is_success() {
                let reason = serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v.pointer("/error/message").and_then(|m| m.as_str()).map(String::from)).unwrap_or_default();
                return Err(Error::Network(format!("Gmail API HTTP {st}: {}", reason.chars().take(200).collect::<String>())));
            }
            return serde_json::from_str(&text).map_err(|e| Error::Network(format!("bad Gmail response: {e}")));
        }
        Err(Error::Network("Gmail authorization failed".into()))
    }

    /// The connected account's address.
    pub async fn account_email(&self) -> Result<String> {
        let v = self.call(reqwest::Method::GET, "/gmail/v1/users/me/profile", None).await?;
        v.get("emailAddress").and_then(|e| e.as_str()).map(String::from).ok_or_else(|| Error::Network("profile response had no emailAddress".into()))
    }

    /// Send. Callers MUST have an executed/approved `send_email` approval: the engine enforces that;
    /// this layer only performs the HTTP call.
    pub async fn send(&self, msg: &OutgoingMessage, thread_id: Option<&str>) -> Result<SentMessage> {
        let raw = msg.to_raw(self.oauth.connected_email().as_deref())?;
        let mut body = json!({ "raw": raw });
        if let Some(t) = thread_id { body["threadId"] = json!(t); }
        let v = self.call(reqwest::Method::POST, "/gmail/v1/users/me/messages/send", Some(body)).await?;
        Ok(SentMessage { id: v.get("id").and_then(|x| x.as_str()).ok_or_else(|| Error::Network("send response had no id".into()))?.into(), thread_id: v.get("threadId").and_then(|x| x.as_str()).unwrap_or_default().into() })
    }

    /// Number of messages in a thread (requires the opt-in metadata scope). >1 after sending suggests a reply.
    pub async fn thread_message_count(&self, thread_id: &str) -> Result<usize> {
        if thread_id.is_empty() || !thread_id.chars().all(|c| c.is_ascii_alphanumeric()) { return Err(Error::Invalid("bad thread id".into())); }
        let v = self.call(reqwest::Method::GET, &format!("/gmail/v1/users/me/threads/{thread_id}?format=minimal"), None).await?;
        Ok(v.get("messages").and_then(|m| m.as_array()).map(|a| a.len()).unwrap_or(0))
    }
}
