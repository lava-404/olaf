//! Model catalog, installed-model discovery, compatibility checks, and resumable downloads.
//! Nothing here downloads or loads anything unless a function is explicitly called by user action.

use futures_util::StreamExt;
use jobpilot_core::{Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogModel {
    pub id: String,
    pub name: String,
    pub description: String,
    pub url: String,
    pub filename: String,
    /// Approximate download size. Treat as an estimate: the real size is read from the server at download time.
    pub approx_size_bytes: u64,
    /// Approximate RAM needed with the default context (weights + KV cache + overhead). Estimate.
    pub approx_ram_bytes: u64,
    pub context_tokens: u32,
    pub sha256: Option<String>,
}

const GB: u64 = 1024 * 1024 * 1024;

/// Curated list. URLs/sizes are NOT verified from the build environment (Hugging Face is unreachable
/// there); the downloader validates the GGUF header and size after download. Users can also import any local .gguf.
pub fn catalog() -> Vec<CatalogModel> {
    vec![
        CatalogModel {
            id: "qwen2.5-1.5b-instruct-q4km".into(), name: "Qwen2.5 1.5B Instruct (Q4_K_M)".into(),
            description: "Smallest recommended model. Fast on any Apple Silicon Mac; acceptable quality for short emails and resume bullets.".into(),
            url: "https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/qwen2.5-1.5b-instruct-q4_k_m.gguf".into(),
            filename: "qwen2.5-1.5b-instruct-q4_k_m.gguf".into(), approx_size_bytes: (1.1 * GB as f64) as u64, approx_ram_bytes: (2 * GB), context_tokens: 8192, sha256: None,
        },
        CatalogModel {
            id: "qwen2.5-3b-instruct-q4km".into(), name: "Qwen2.5 3B Instruct (Q4_K_M)".into(),
            description: "Balanced default: noticeably better instruction following and JSON reliability. Needs ~3.5 GB free RAM.".into(),
            url: "https://huggingface.co/Qwen/Qwen2.5-3B-Instruct-GGUF/resolve/main/qwen2.5-3b-instruct-q4_k_m.gguf".into(),
            filename: "qwen2.5-3b-instruct-q4_k_m.gguf".into(), approx_size_bytes: (2.1 * GB as f64) as u64, approx_ram_bytes: (3.5 * GB as f64) as u64, context_tokens: 8192, sha256: None,
        },
        CatalogModel {
            id: "llama3.2-3b-instruct-q4km".into(), name: "Llama 3.2 3B Instruct (Q4_K_M)".into(),
            description: "Alternative 3B model with strong writing quality.".into(),
            url: "https://huggingface.co/bartowski/Llama-3.2-3B-Instruct-GGUF/resolve/main/Llama-3.2-3B-Instruct-Q4_K_M.gguf".into(),
            filename: "Llama-3.2-3B-Instruct-Q4_K_M.gguf".into(), approx_size_bytes: (2.0 * GB as f64) as u64, approx_ram_bytes: (3.5 * GB as f64) as u64, context_tokens: 8192, sha256: None,
        },
        CatalogModel {
            id: "qwen2.5-7b-instruct-q4km".into(), name: "Qwen2.5 7B Instruct (Q4_K_M)".into(),
            description: "Best quality in this list; recommended only on Macs with 16 GB+ RAM.".into(),
            url: "https://huggingface.co/Qwen/Qwen2.5-7B-Instruct-GGUF/resolve/main/qwen2.5-7b-instruct-q4_k_m.gguf".into(),
            filename: "qwen2.5-7b-instruct-q4_k_m.gguf".into(), approx_size_bytes: (4.7 * GB as f64) as u64, approx_ram_bytes: (6.5 * GB as f64) as u64, context_tokens: 8192, sha256: None,
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledModel {
    pub filename: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub catalog_id: Option<String>,
    pub valid_gguf: bool,
}

/// GGUF files start with the magic "GGUF" followed by a little-endian u32 version (2 or 3).
pub fn check_gguf_header(path: &Path) -> Result<()> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut h = [0u8; 8];
    f.read_exact(&mut h).map_err(|_| Error::Invalid("file too small to be a GGUF model".into()))?;
    if &h[0..4] != b"GGUF" { return Err(Error::Invalid("not a GGUF file (bad magic)".into())); }
    let v = u32::from_le_bytes([h[4], h[5], h[6], h[7]]);
    if !(2..=3).contains(&v) { return Err(Error::Invalid(format!("unsupported GGUF version {v}"))); }
    Ok(())
}

pub fn list_installed(models_dir: &Path) -> Result<Vec<InstalledModel>> {
    let cat = catalog();
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir(models_dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("gguf") { continue; }
            let filename = p.file_name().unwrap().to_string_lossy().into_owned();
            v.push(InstalledModel {
                size_bytes: e.metadata().map(|m| m.len()).unwrap_or(0),
                catalog_id: cat.iter().find(|c| c.filename == filename).map(|c| c.id.clone()),
                valid_gguf: check_gguf_header(&p).is_ok(),
                filename, path: p,
            });
        }
    }
    v.sort_by(|a, b| a.filename.cmp(&b.filename));
    Ok(v)
}

pub fn remove_model(models_dir: &Path, filename: &str) -> Result<()> {
    if filename.contains('/') || filename.contains('\\') || filename.contains("..") || !filename.ends_with(".gguf") {
        return Err(Error::Invalid("invalid model filename".into()));
    }
    let p = models_dir.join(filename);
    if !p.exists() { return Err(Error::NotFound(filename.into())); }
    std::fs::remove_file(p)?;
    Ok(())
}

/// Copy a user-chosen local .gguf into the models directory after validating its header.
pub fn import_local(models_dir: &Path, src: &Path) -> Result<InstalledModel> {
    check_gguf_header(src)?;
    std::fs::create_dir_all(models_dir)?;
    let name = src.file_name().ok_or_else(|| Error::Invalid("bad path".into()))?.to_string_lossy().into_owned();
    let dst = models_dir.join(&name);
    std::fs::copy(src, &dst)?;
    list_installed(models_dir)?.into_iter().find(|m| m.filename == name).ok_or_else(|| Error::Other("import failed".into()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Compatibility {
    pub ok: bool,
    pub warnings: Vec<String>,
    pub total_ram_bytes: Option<u64>,
    pub free_disk_bytes: Option<u64>,
}

pub fn total_ram_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let s = std::fs::read_to_string("/proc/meminfo").ok()?;
        let kb: u64 = s.lines().find(|l| l.starts_with("MemTotal:"))?.split_whitespace().nth(1)?.parse().ok()?;
        return Some(kb * 1024);
    }
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("sysctl").args(["-n", "hw.memsize"]).output().ok()?;
        return String::from_utf8_lossy(&out.stdout).trim().parse().ok();
    }
    #[allow(unreachable_code)]
    None
}

fn free_disk_bytes(dir: &Path) -> Option<u64> {
    let out = std::process::Command::new("df").args(["-Pk"]).arg(dir).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let kb: u64 = s.lines().nth(1)?.split_whitespace().nth(3)?.parse().ok()?;
    Some(kb * 1024)
}

pub fn check_compatibility(model: &CatalogModel, models_dir: &Path) -> Compatibility {
    let ram = total_ram_bytes();
    let disk = { let _ = std::fs::create_dir_all(models_dir); free_disk_bytes(models_dir) };
    let mut warnings = vec![];
    let mut ok = true;
    if let Some(r) = ram {
        if model.approx_ram_bytes > r { ok = false; warnings.push("This model needs more RAM than this machine has.".into()); }
        else if model.approx_ram_bytes * 2 > r { warnings.push("Tight on RAM: other apps may slow down while this model is loaded.".into()); }
    } else { warnings.push("Could not determine installed RAM.".into()); }
    if let Some(d) = disk {
        if model.approx_size_bytes + 512 * 1024 * 1024 > d { ok = false; warnings.push("Not enough free disk space for the download.".into()); }
    }
    Compatibility { ok, warnings, total_ram_bytes: ram, free_disk_bytes: disk }
}

#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub downloaded: u64,
    pub total: Option<u64>,
}

/// Download `url` to `models_dir/filename` with resume support (`.part` file + Range), size and header
/// verification and optional SHA-256. Only call after explicit user consent. `cancel` aborts promptly.
pub async fn download(url: &str, models_dir: &Path, filename: &str, sha256: Option<&str>, cancel: &AtomicBool, mut on_progress: impl FnMut(Progress)) -> Result<PathBuf> {
    if filename.contains('/') || filename.contains("..") || !filename.ends_with(".gguf") { return Err(Error::Invalid("invalid model filename".into())); }
    if !url.starts_with("https://") && !url.starts_with("http://127.0.0.1") && !url.starts_with("http://localhost") {
        return Err(Error::Invalid("model downloads must use https".into()));
    }
    std::fs::create_dir_all(models_dir)?;
    let dest = models_dir.join(filename);
    let part = models_dir.join(format!("{filename}.part"));
    let existing = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    let client = reqwest::Client::builder().user_agent("JobPilot").connect_timeout(std::time::Duration::from_secs(15)).build().map_err(|e| Error::Network(e.to_string()))?;
    let mut req = client.get(url);
    if existing > 0 { req = req.header("Range", format!("bytes={existing}-")); }
    let resp = req.send().await.map_err(|e| Error::Network(e.without_url().to_string()))?;
    let status = resp.status();
    let (mut file, mut downloaded, total) = if status.as_u16() == 206 {
        let total = resp.content_length().map(|l| l + existing);
        (std::fs::OpenOptions::new().append(true).open(&part)?, existing, total)
    } else if status.is_success() {
        // Server ignored Range (or fresh download): start over.
        (std::fs::File::create(&part)?, 0, resp.content_length())
    } else if status.as_u16() == 416 {
        // Range not satisfiable: the .part may already be complete; fall through to verification.
        (std::fs::OpenOptions::new().append(true).open(&part)?, existing, Some(existing))
    } else {
        return Err(Error::Network(format!("download failed: HTTP {status}")));
    };
    let mut stream = resp.bytes_stream();
    let mut last_report = std::time::Instant::now();
    while let Some(chunk) = stream.next().await {
        if cancel.load(Ordering::Relaxed) { return Err(Error::Cancelled); }
        let chunk = chunk.map_err(|e| Error::Network(e.without_url().to_string()))?;
        file.write_all(&chunk)?;
        downloaded += chunk.len() as u64;
        if last_report.elapsed().as_millis() > 200 { on_progress(Progress { downloaded, total }); last_report = std::time::Instant::now(); }
    }
    file.flush()?;
    drop(file);
    on_progress(Progress { downloaded, total });
    if let Some(t) = total { if downloaded != t { return Err(Error::Network(format!("incomplete download ({downloaded}/{t} bytes); retry to resume"))); } }
    if let Err(e) = check_gguf_header(&part) { let _ = std::fs::remove_file(&part); return Err(e); }
    if let Some(expected) = sha256 {
        let mut h = Sha256::new();
        let mut f = std::fs::File::open(&part)?;
        std::io::copy(&mut f, &mut h)?;
        let got = hex::encode(h.finalize());
        if !got.eq_ignore_ascii_case(expected) { let _ = std::fs::remove_file(&part); return Err(Error::Invalid("checksum mismatch; download discarded".into())); }
    }
    std::fs::rename(&part, &dest)?;
    Ok(dest)
}
