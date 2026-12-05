use jobpilot_core::{Error, Result};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use tracing::{debug, warn};

/// Polite HTTP client: per-host spacing, bounded retries with backoff, Retry-After support.
#[derive(Clone)]
pub struct HttpClient {
    inner: reqwest::Client,
    last_hit: Arc<Mutex<HashMap<String, Instant>>>,
    pub min_interval: Duration,
    pub max_retries: u32,
    pub max_body_bytes: usize,
}

impl HttpClient {
    pub fn new() -> Result<Self> {
        let inner = reqwest::Client::builder()
            .user_agent(concat!("JobPilot/", env!("CARGO_PKG_VERSION"), " (open-source local job agent)"))
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()
            .map_err(|e| Error::Network(e.to_string()))?;
        Ok(Self { inner, last_hit: Default::default(), min_interval: Duration::from_millis(300), max_retries: 3, max_body_bytes: 20 * 1024 * 1024 })
    }

    pub fn without_delays(mut self) -> Self {
        self.min_interval = Duration::ZERO;
        self
    }

    async fn pace(&self, host: &str) {
        if self.min_interval.is_zero() { return; }
        let wait = {
            let mut m = self.last_hit.lock().await;
            let now = Instant::now();
            let next = m.get(host).map(|t| *t + self.min_interval).unwrap_or(now);
            let at = next.max(now);
            m.insert(host.to_string(), at);
            at - now
        };
        if !wait.is_zero() { tokio::time::sleep(wait).await; }
    }

    async fn get_bytes(&self, url: &str, source: &str) -> Result<Vec<u8>> {
        let host = url::Url::parse(url).map_err(|e| Error::Invalid(e.to_string()))?.host_str().unwrap_or("").to_string();
        let mut attempt = 0;
        loop {
            self.pace(&host).await;
            let resp = self.inner.get(url).header("Accept", "application/json, text/html;q=0.8, */*;q=0.5").send().await;
            match resp {
                Err(e) => {
                    if attempt < self.max_retries && (e.is_timeout() || e.is_connect()) {
                        attempt += 1;
                        tokio::time::sleep(backoff(attempt)).await;
                        continue;
                    }
                    return Err(Error::Network(format!("{source}: {}", e.without_url())));
                }
                Ok(r) => {
                    let status = r.status();
                    if status.is_success() {
                        if r.content_length().map(|n| n as usize > self.max_body_bytes).unwrap_or(false) {
                            return Err(Error::SourceUnavailable(format!("{source}: response too large")));
                        }
                        let b = r.bytes().await.map_err(|e| Error::Network(format!("{source}: {}", e.without_url())))?;
                        if b.len() > self.max_body_bytes {
                            return Err(Error::SourceUnavailable(format!("{source}: response too large")));
                        }
                        return Ok(b.to_vec());
                    }
                    if status.as_u16() == 429 {
                        let retry_after = r.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
                        if attempt < self.max_retries && retry_after.map(|s| s <= 30).unwrap_or(true) {
                            attempt += 1;
                            let d = retry_after.map(Duration::from_secs).unwrap_or_else(|| backoff(attempt));
                            warn!("{source}: rate limited, waiting {:?}", d);
                            tokio::time::sleep(d).await;
                            continue;
                        }
                        return Err(Error::RateLimited { source_name: source.into(), retry_after_secs: retry_after });
                    }
                    if status.is_server_error() && attempt < self.max_retries {
                        attempt += 1;
                        debug!("{source}: {status}, retry {attempt}");
                        tokio::time::sleep(backoff(attempt)).await;
                        continue;
                    }
                    if status.as_u16() == 404 {
                        return Err(Error::NotFound(format!("{source}: board not found (404)")));
                    }
                    return Err(Error::SourceUnavailable(format!("{source}: HTTP {status}")));
                }
            }
        }
    }

    pub async fn get_json(&self, url: &str, source: &str) -> Result<serde_json::Value> {
        let b = self.get_bytes(url, source).await?;
        serde_json::from_slice(&b).map_err(|e| Error::SourceUnavailable(format!("{source}: invalid JSON ({e})")))
    }

    /// Fetch a user-supplied page (career-page detection). Applies an SSRF guard.
    pub async fn get_public_page(&self, url: &str) -> Result<String> {
        guard_public_url(url)?;
        let mut b = self.get_bytes(url, "career page").await?;
        b.truncate(2 * 1024 * 1024);
        Ok(String::from_utf8_lossy(&b).into_owned())
    }
}

fn backoff(attempt: u32) -> Duration {
    Duration::from_millis(500 * 2u64.pow(attempt.min(5)))
}

/// Reject non-http(s) URLs and literal loopback/private/link-local hosts for user-supplied URLs.
/// (DNS names resolving to private IPs are NOT resolved here; documented limitation.)
pub fn guard_public_url(raw: &str) -> Result<()> {
    let u = url::Url::parse(raw).map_err(|e| Error::Invalid(format!("bad url: {e}")))?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err(Error::Invalid("only http(s) URLs are allowed".into()));
    }
    let host = u.host_str().ok_or_else(|| Error::Invalid("url has no host".into()))?;
    let lower = host.to_lowercase();
    if lower == "localhost" || lower.ends_with(".localhost") || lower.ends_with(".local") || lower.ends_with(".internal") {
        return Err(Error::Invalid("local hosts are not allowed".into()));
    }
    if let Ok(ip) = host.trim_matches(|c| c == '[' || c == ']').parse::<IpAddr>() {
        let bad = match ip {
            IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified() || v4.is_broadcast(),
            IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified() || (v6.segments()[0] & 0xfe00) == 0xfc00 || (v6.segments()[0] & 0xffc0) == 0xfe80,
        };
        if bad { return Err(Error::Invalid("private or loopback addresses are not allowed".into())); }
    }
    Ok(())
}
