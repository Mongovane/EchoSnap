use std::time::Duration;

use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::error::{CoreError, Result};
use crate::models::UpdateInfo;
use crate::validation::is_valid_github_repo;

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
    body: Option<String>,
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

/// Checks GitHub Releases over HTTPS with semver comparison.
///
/// Replaces the original insecure HTTP endpoint (`http://www.dongdongtuotuo.top:8080`)
/// and broken `costura.zuanbotupdate.exe` manifest lookup.
pub async fn check_github_update(repo: &str, current_version: &str) -> Result<UpdateInfo> {
    if !is_valid_github_repo(repo) {
        return Err(CoreError::Update(format!("无效的 GitHub 仓库名：{repo}")));
    }
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(format!("EchoSnap/{current_version}"))
        .build()?;

    let resp = client.get(&url).send().await?;
    if resp.status().as_u16() == 404 {
        return Ok(UpdateInfo {
            current_version: current_version.to_string(),
            latest_version: current_version.to_string(),
            has_update: false,
            release_url: format!("https://github.com/{repo}/releases"),
            release_notes: "仓库暂无已发布的 Release 版本".to_string(),
            download_url: None,
            sha256: None,
        });
    }
    if !resp.status().is_success() {
        return Err(CoreError::Update(format!("GitHub API HTTP {}", resp.status().as_u16())));
    }

    let release: GitHubRelease = resp.json().await?;
    let latest_clean = release.tag_name.trim_start_matches(['v', 'V']);
    let has_update = is_newer_version(current_version, latest_clean);

    // Pick Windows installer asset when available, falling back to first asset.
    let asset = release
        .assets
        .iter()
        .find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with(".exe") || n.ends_with(".msi")
        })
        .or_else(|| release.assets.first());

    let sha256 = asset
        .and_then(|a| a.digest.as_deref())
        .and_then(|d| d.strip_prefix("sha256:"))
        .map(str::to_string);

    Ok(UpdateInfo {
        current_version: current_version.to_string(),
        latest_version: latest_clean.to_string(),
        has_update,
        release_url: release.html_url,
        release_notes: release.body.unwrap_or_default(),
        download_url: asset.map(|a| a.browser_download_url.clone()),
        sha256,
    })
}

/// Safe semver comparison supporting pre-release tags and multi-digit segments.
/// Fixes original C# regex `^[0-9]{1,2}\.[0-9]{1,2}\.[0-9]{1,2}$`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let cur = Version::parse(current.trim_start_matches(['v', 'V']));
    let lat = Version::parse(latest.trim_start_matches(['v', 'V']));
    match (cur, lat) {
        (Ok(c), Ok(l)) => l > c,
        _ => false,
    }
}

/// Verifies downloaded installer bytes match the expected SHA-256 hex digest.
pub fn verify_sha256(bytes: &[u8], expected_hex: &str) -> Result<()> {
    let actual = hex::encode(Sha256::digest(bytes));
    if actual.eq_ignore_ascii_case(expected_hex.trim()) {
        Ok(())
    } else {
        Err(CoreError::Update(format!(
            "安装包 SHA-256 校验失败（期望 {expected_hex}，实际 {actual}）"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_handles_prerelease_and_large_patch_numbers() {
        assert!(is_newer_version("3.0.0", "4.0.0"));
        assert!(is_newer_version("4.0.0", "4.0.100"));
        assert!(is_newer_version("4.0.0-beta.1", "4.0.0"));
        assert!(!is_newer_version("4.0.0", "4.0.0-beta.2"));
    }

    #[test]
    fn sha256_verification_rejects_tampered_bytes() {
        let ok_hex = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        assert!(verify_sha256(b"hello", ok_hex).is_ok());
        assert!(verify_sha256(b"hellp", ok_hex).is_err());
    }
}
