use olaf_core::prefs::BrowserPreference;
use olaf_core::{Error, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BrowserChoice { pub executable: PathBuf, pub managed: bool, pub label: String }

const CANDIDATES: &[(&str, &str)] = &[
    ("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "Google Chrome"),
    ("/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge", "Microsoft Edge"),
    ("/Applications/Brave Browser.app/Contents/MacOS/Brave Browser", "Brave"),
    ("/Applications/Chromium.app/Contents/MacOS/Chromium", "Chromium"),
    ("/usr/bin/google-chrome", "Google Chrome"), ("/usr/bin/google-chrome-stable", "Google Chrome"), ("/usr/bin/chromium", "Chromium"), ("/usr/bin/chromium-browser", "Chromium"), ("/usr/bin/microsoft-edge", "Microsoft Edge"),
];

/// Reuse an already-installed Chromium-family browser (no download needed).
pub fn find_installed_browser() -> Option<BrowserChoice> { find_in(CANDIDATES.iter().map(|(p, l)| (Path::new(*p), *l))) }

pub fn find_in<'a>(c: impl Iterator<Item = (&'a Path, &'a str)>) -> Option<BrowserChoice> {
    for (p, label) in c { if p.is_file() { return Some(BrowserChoice { executable: p.to_path_buf(), managed: false, label: label.into() }); } }
    None
}

/// Where the app-managed Chromium lives (Playwright's browsers dir, kept inside the app data dir).
pub fn managed_dir(app_data: &Path) -> PathBuf { app_data.join("browsers") }

pub fn find_managed(app_data: &Path) -> Option<BrowserChoice> {
    let dir = managed_dir(app_data);
    for e in std::fs::read_dir(&dir).ok()?.flatten() {
        if !e.file_name().to_string_lossy().starts_with("chromium-") { continue; }
        for rel in ["chrome-mac/Chromium.app/Contents/MacOS/Chromium", "chrome-mac-arm64/Chromium.app/Contents/MacOS/Chromium", "chrome-linux/chrome"] {
            let p = e.path().join(rel);
            if p.is_file() { return Some(BrowserChoice { executable: p, managed: true, label: "olaf-managed Chromium".into() }); }
        }
    }
    None
}

/// Decide which browser to use. Never downloads.
pub fn choose(pref: BrowserPreference, app_data: &Path) -> Option<BrowserChoice> {
    match pref {
        BrowserPreference::PreferInstalled => find_installed_browser().or_else(|| find_managed(app_data)),
        BrowserPreference::ManagedOnly => find_managed(app_data),
    }
}

/// Download Chromium with Playwright's installer into the app data dir. REQUIRES explicit consent.
pub async fn install_managed_chromium(consent: bool, node_path: &Path, sidecar_dir: &Path, app_data: &Path) -> Result<BrowserChoice> {
    if !consent { return Err(Error::ApprovalRequired("downloading Chromium requires your explicit consent".into())); }
    let cli = sidecar_dir.join("node_modules/playwright-core/cli.js");
    if !cli.exists() { return Err(Error::Other("playwright-core is not installed in the sidecar directory".into())); }
    let out = tokio::process::Command::new(node_path).arg(cli).args(["install", "chromium"]).env("PLAYWRIGHT_BROWSERS_PATH", managed_dir(app_data)).output().await?;
    if !out.status.success() { return Err(Error::Network(format!("Chromium download failed: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("")))); }
    find_managed(app_data).ok_or_else(|| Error::Other("Chromium installed but binary not found".into()))
}
