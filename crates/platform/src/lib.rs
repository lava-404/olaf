//! OS-specific integration. On macOS secrets live in the login Keychain; elsewhere (Linux dev/CI) a 0600 file
//! is used and a warning is logged. Everything here is behind `olaf_core::secrets::SecretStore`.

use olaf_core::secrets::{FileSecretStore, SecretStore};
use std::path::Path;
use std::sync::Arc;

#[cfg(target_os = "macos")]
mod keychain {
    use olaf_core::secrets::SecretStore;
    use olaf_core::{Error, Result};

    /// macOS Keychain (generic password items, service = `service`).
    pub struct KeychainStore { service: String }
    impl KeychainStore { pub fn new(service: &str) -> Self { Self { service: service.into() } } }
    fn map(e: keyring::Error) -> Error { Error::Other(format!("keychain: {e}")) }
    impl SecretStore for KeychainStore {
        fn get(&self, key: &str) -> Result<Option<String>> {
            match keyring::Entry::new(&self.service, key).map_err(map)?.get_password() { Ok(v) => Ok(Some(v)), Err(keyring::Error::NoEntry) => Ok(None), Err(e) => Err(map(e)) }
        }
        fn set(&self, key: &str, value: &str) -> Result<()> { keyring::Entry::new(&self.service, key).map_err(map)?.set_password(value).map_err(map) }
        fn delete(&self, key: &str) -> Result<()> {
            match keyring::Entry::new(&self.service, key).map_err(map)?.delete_credential() { Ok(()) | Err(keyring::Error::NoEntry) => Ok(()), Err(e) => Err(map(e)) }
        }
    }
}
#[cfg(target_os = "macos")]
pub use keychain::KeychainStore;

/// The secret store to use on this platform. `fallback_file` is used only when no keychain exists.
pub fn default_secret_store(fallback_file: &Path) -> Arc<dyn SecretStore> {
    #[cfg(target_os = "macos")]
    { let _ = fallback_file; return Arc::new(KeychainStore::new("olaf")); }
    #[cfg(not(target_os = "macos"))]
    { tracing::warn!("no OS keychain on this platform: secrets are stored in a 0600 file ({})", fallback_file.display()); Arc::new(FileSecretStore::new(fallback_file)) }
}

pub fn is_macos() -> bool { cfg!(target_os = "macos") }

/// Resident memory of this process in KiB (Linux: /proc; macOS: `ps`). For the in-app diagnostics panel.
pub fn rss_kib() -> Option<u64> {
    #[cfg(target_os = "linux")]
    { let s = std::fs::read_to_string("/proc/self/status").ok()?; return s.lines().find(|l| l.starts_with("VmRSS:"))?.split_whitespace().nth(1)?.parse().ok(); }
    #[cfg(not(target_os = "linux"))]
    { let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().ok()?; return String::from_utf8_lossy(&out.stdout).trim().parse().ok(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_store_round_trips_on_this_platform_without_touching_other_keys() {
        let d = tempfile::tempdir().unwrap();
        let s = default_secret_store(&d.path().join("secrets.json"));
        let key = format!("olaf-test-{}", std::process::id());
        assert_eq!(s.get(&key).unwrap(), None);
        s.set(&key, "v1").unwrap(); s.set(&key, "v2").unwrap();
        assert_eq!(s.get(&key).unwrap().as_deref(), Some("v2"));
        s.delete(&key).unwrap(); s.delete(&key).unwrap(); // deleting twice is fine
        assert_eq!(s.get(&key).unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    #[cfg(not(target_os = "macos"))]
    fn fallback_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.json");
        FileSecretStore::new(&p).set("k", "v").unwrap();
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn rss_is_reported() { assert!(rss_kib().unwrap_or(0) > 1000); }
}
