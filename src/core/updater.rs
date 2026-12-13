// language: Rust, file: src/core/updater.rs, target: Windows, Cargo
use serde::Deserialize;
use std::time::Duration;

pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/souldret/ToriiBatch-Rust/releases/latest";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub latest_version: String,
    pub html_url: String,
    pub is_newer: bool,
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
}

pub fn parse_semver(raw: &str) -> (u64, u64, u64) {
    let cleaned = raw.trim().trim_start_matches(['v', 'V']);
    let cleaned = cleaned.split('-').next().unwrap_or(cleaned);
    let mut parts = cleaned.split('.');
    let major = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    (major, minor, patch)
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    parse_semver(latest) > parse_semver(current)
}

pub async fn check_latest_release() -> Result<UpdateInfo, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .user_agent(format!("ToriiBatch-Rust/{CURRENT_VERSION}"))
        .build()
        .map_err(|e| format!("HTTP istemci hatası: {e}"))?;

    let resp = client
        .get(RELEASES_API_URL)
        .send()
        .await
        .map_err(|e| format!("Güncelleme kontrol edilemedi: {e}"))?;

    if resp.status().as_u16() == 404 {
        return Ok(UpdateInfo {
            latest_version: format!("v{CURRENT_VERSION}"),
            html_url: "https://github.com/souldret/ToriiBatch-Rust/releases".to_string(),
            is_newer: false,
        });
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub API HTTP {}", resp.status().as_u16()));
    }

    let rel: GitHubRelease = resp
        .json()
        .await
        .map_err(|e| format!("Sürüm bilgisi okunamadı: {e}"))?;

    let is_newer = is_newer_version(CURRENT_VERSION, &rel.tag_name);
    Ok(UpdateInfo {
        latest_version: rel.tag_name,
        html_url: rel.html_url,
        is_newer,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_version("1.1.0", "v1.2.0"));
        assert!(is_newer_version("1.1.0", "v2.0.0"));
        assert!(!is_newer_version("1.1.0", "v1.1.0"));
        assert!(!is_newer_version("1.1.0", "v1.0.9"));
    }
}
