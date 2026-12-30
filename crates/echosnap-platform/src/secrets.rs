use keyring::Entry;

use crate::{PlatformError, PlatformResult};

const SERVICE_NAME: &str = "EchoSnap";
const LEGACY_SERVICE_NAME: &str = "ZuAnBot";
const API_KEY_ACCOUNT: &str = "ai_api_key";

pub fn backend_name() -> String {
    #[cfg(windows)]
    {
        "Windows 凭据管理器".to_string()
    }
    #[cfg(target_os = "macos")]
    {
        "macOS 钥匙串 (Keychain)".to_string()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        "系统 Secret Service".to_string()
    }
}

fn entry() -> PlatformResult<Entry> {
    Entry::new(SERVICE_NAME, API_KEY_ACCOUNT).map_err(|e| PlatformError::Secret(e.to_string()))
}

pub fn save_api_key(key: &str) -> PlatformResult<()> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return delete_api_key();
    }
    entry()?
        .set_password(trimmed)
        .map_err(|e| PlatformError::Secret(e.to_string()))
}

pub fn get_api_key() -> PlatformResult<Option<String>> {
    match entry()?.get_password() {
        Ok(val) if !val.trim().is_empty() => Ok(Some(val)),
        Ok(_) | Err(keyring::Error::NoEntry) => {
            // Read fallback from legacy ZuAnBot keyring entry for seamless upgrades.
            if let Ok(legacy) = Entry::new(LEGACY_SERVICE_NAME, API_KEY_ACCOUNT) {
                if let Ok(val) = legacy.get_password() {
                    if !val.trim().is_empty() {
                        return Ok(Some(val));
                    }
                }
            }
            Ok(None)
        }
        Err(err) => Err(PlatformError::Secret(err.to_string())),
    }
}

pub fn has_api_key() -> bool {
    get_api_key().ok().flatten().is_some()
}

pub fn delete_api_key() -> PlatformResult<()> {
    match entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(PlatformError::Secret(err.to_string())),
    }
}
