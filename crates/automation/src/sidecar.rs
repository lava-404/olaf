use olaf_core::{Error, Result};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;

#[derive(Debug, Clone)]
pub struct SidecarConfig {
    pub node_path: PathBuf,
    pub script_path: PathBuf,
    pub request_timeout: Duration,
    /// Extra env for the child (e.g. PLAYWRIGHT_BROWSERS_PATH for the managed Chromium).
    pub env: Vec<(String, String)>,
}

impl SidecarConfig {
    pub fn new(node_path: impl Into<PathBuf>, script_path: impl Into<PathBuf>) -> Self {
        Self { node_path: node_path.into(), script_path: script_path.into(), request_timeout: Duration::from_secs(60), env: vec![] }
    }
}

struct Running { child: Child, stdin: ChildStdin, stdout: BufReader<ChildStdout> }

/// Lazily-spawned sidecar. Constructing it starts nothing; the process exists only between the first
/// request and `shutdown()`/drop (kill_on_drop guarantees no orphaned browser host).
pub struct Sidecar {
    cfg: SidecarConfig,
    inner: Mutex<Option<Running>>,
    next_id: std::sync::atomic::AtomicU64,
    pid: std::sync::Mutex<Option<u32>>,
}

impl Sidecar {
    pub fn new(cfg: SidecarConfig) -> Self { Self { cfg, inner: Mutex::new(None), next_id: 1.into(), pid: std::sync::Mutex::new(None) } }

    pub async fn is_running(&self) -> bool { self.inner.lock().await.is_some() }
    pub async fn pid(&self) -> Option<u32> { self.inner.lock().await.as_ref().and_then(|r| r.child.id()) }

    async fn ensure(&self, g: &mut Option<Running>) -> Result<()> {
        if g.is_some() { return Ok(()); }
        if !self.cfg.script_path.exists() { return Err(Error::Other(format!("automation sidecar script not found at {}", self.cfg.script_path.display()))); }
        let mut cmd = Command::new(&self.cfg.node_path);
        #[cfg(unix)]
        cmd.process_group(0); // own group so cancel kills node AND the browser it launched
        cmd.arg(&self.cfg.script_path).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
        for (k, v) in &self.cfg.env { cmd.env(k, v); }
        if let Some(dir) = self.cfg.script_path.parent() { cmd.current_dir(dir); }
        let mut child = cmd.spawn().map_err(|e| Error::Other(format!("could not start Node.js for browser automation ({}): {e}", self.cfg.node_path.display())))?;
        *self.pid.lock().unwrap() = child.id();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        *g = Some(Running { child, stdin, stdout });
        Ok(())
    }

    pub async fn request(&self, cmd: &str, mut params: Value) -> Result<Value> {
        let mut g = self.inner.lock().await;
        self.ensure(&mut g).await?;
        let id = self.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        params["id"] = json!(id); params["cmd"] = json!(cmd);
        let r = g.as_mut().unwrap();
        let line = format!("{}\n", params);
        r.stdin.write_all(line.as_bytes()).await.map_err(|e| Error::Other(format!("sidecar write failed: {e}")))?;
        let mut buf = String::new();
        let read = tokio::time::timeout(self.cfg.request_timeout, async { loop {
            buf.clear();
            let n = r.stdout.read_line(&mut buf).await.map_err(|e| Error::Other(e.to_string()))?;
            if n == 0 { return Err(Error::Other("automation sidecar exited unexpectedly".into())); }
            if let Ok(v) = serde_json::from_str::<Value>(&buf) { if v["id"] == json!(id) { return Ok(v); } }
        } }).await;
        match read {
            Err(_) => { drop(g); self.kill().await; Err(Error::Other(format!("automation step '{cmd}' timed out"))) }
            Ok(Err(e)) => { drop(g); self.kill().await; Err(e) }
            Ok(Ok(v)) => if v["ok"] == json!(true) { Ok(v["data"].clone()) } else { Err(Error::Other(v["error"].as_str().unwrap_or("automation error").to_string())) },
        }
    }

    /// Immediate cancel: kills the sidecar (and with it the browser it launched). Safe to call from another task
    /// while a request is in flight — the in-flight request then fails fast with a sidecar-exited error.
    pub async fn kill(&self) {
        // Do not wait for the request lock (a long page load may hold it): kill by pid.
        if let Some(pid) = self.pid.lock().unwrap().take() { let _ = std::process::Command::new("kill").args(["-9", "--", &format!("-{pid}")]).status(); }
        if let Ok(mut g) = self.inner.try_lock() { if let Some(mut r) = g.take() { let _ = r.child.kill().await; } }
    }

    pub async fn shutdown(&self) {
        let _ = tokio::time::timeout(Duration::from_secs(5), async { let _ = self.request("close", json!({})).await; }).await;
        self.kill().await;
        *self.inner.lock().await = None;
    }
}
