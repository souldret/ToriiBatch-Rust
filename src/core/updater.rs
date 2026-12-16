// language: Rust, file: src/core/updater.rs, target: Windows, Cargo
use serde::Deserialize;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Duration;
use tracing::{info, warn};

pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/souldret/ToriiBatch-Rust/releases/latest";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const MIN_VALID_EXE_BYTES: u64 = 1_000_000; // 1 MB sanity floor for PE binary

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub latest_version: String,
    pub html_url: String,
    pub download_url: Option<String>,
    pub asset_size: Option<u64>,
    pub is_newer: bool,
}

#[derive(Debug, Clone)]
pub enum SelfUpdateProgress {
    Downloading { downloaded: u64, total: Option<u64> },
    Installing,
    DoneRestarting,
    Failed(String),
}

#[derive(Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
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

fn pick_windows_asset(assets: &[GitHubAsset]) -> Option<&GitHubAsset> {
    assets
        .iter()
        .find(|a| {
            let low = a.name.to_ascii_lowercase();
            low.ends_with(".exe") && (low.contains("win64") || low.contains("toriibatch"))
        })
        .or_else(|| {
            assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
        })
}

pub async fn check_latest_release() -> Result<UpdateInfo, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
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
            download_url: None,
            asset_size: None,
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

    let asset = pick_windows_asset(&rel.assets);
    let is_newer = is_newer_version(CURRENT_VERSION, &rel.tag_name);
    Ok(UpdateInfo {
        latest_version: rel.tag_name,
        html_url: rel.html_url,
        download_url: asset.map(|a| a.browser_download_url.clone()),
        asset_size: asset.map(|a| a.size),
        is_newer,
    })
}

/// Removes leftover `.old` / `.update.exe` / `.part` files from a prior self-update.
pub fn cleanup_old_update_artifacts() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    for suffix in ["old", "update.exe", "update.exe.part"] {
        let cand = artifact_path(&exe, suffix);
        if cand.is_file() {
            let _ = fs::remove_file(&cand);
        }
    }
}

fn artifact_path(exe: &Path, suffix: &str) -> PathBuf {
    let name = exe
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("ToriiBatch.exe");
    exe.with_file_name(format!("{name}.{suffix}"))
}

/// Validates that `path` is a non-trivial Windows PE executable (`MZ` magic header).
pub fn validate_pe_binary(path: &Path, expected_size: Option<u64>) -> Result<(), String> {
    let meta = fs::metadata(path).map_err(|e| format!("İndirilen dosya okunamadı: {e}"))?;
    let size = meta.len();
    if size < MIN_VALID_EXE_BYTES {
        return Err(format!(
            "İndirilen dosya geçersiz veya eksik ({size} bayt)."
        ));
    }
    if let Some(exp) = expected_size
        && exp > 0
        && size != exp
    {
        return Err(format!(
            "Dosya boyutu eşleşmiyor (beklenen: {exp}, indirilen: {size})."
        ));
    }
    let mut header = [0u8; 2];
    let mut f = File::open(path).map_err(|e| format!("Dosya açılamadı: {e}"))?;
    std::io::Read::read_exact(&mut f, &mut header)
        .map_err(|e| format!("Dosya başlığı okunamadı: {e}"))?;
    if &header != b"MZ" {
        return Err("İndirilen dosya geçerli bir Windows çalıştırılabilir (PE) dosyası değil.".into());
    }
    Ok(())
}

/// Atomically swaps `current_exe` with `staged_new_exe` via rename-in-place (rolls back on failure).
pub fn swap_executable(current_exe: &Path, staged_new_exe: &Path) -> Result<(), String> {
    let old_exe = artifact_path(current_exe, "old");
    if old_exe.exists() {
        let _ = fs::remove_file(&old_exe);
    }

    fs::rename(current_exe, &old_exe).map_err(|e| {
        format!(
            "Mevcut uygulama yeniden adlandırılamadı (yazma izni gerekli olabilir): {e}"
        )
    })?;

    if let Err(e) = fs::rename(staged_new_exe, current_exe) {
        // Roll back immediately so the user is never left without their executable
        let _ = fs::rename(&old_exe, current_exe);
        return Err(format!("Yeni sürüm yerleştirilemedi (geri alındı): {e}"));
    }

    Ok(())
}

/// Downloads the release binary with streaming progress, validates it, swaps the running exe,
/// and spawns the newly updated binary.
pub async fn download_and_apply_update(
    download_url: String,
    expected_size: Option<u64>,
    progress_tx: Sender<SelfUpdateProgress>,
) {
    let current_exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            let _ = progress_tx.send(SelfUpdateProgress::Failed(format!(
                "Çalışan uygulama yolu bulunamadı: {e}"
            )));
            return;
        }
    };

    let part_path = artifact_path(&current_exe, "update.exe.part");
    let staged_path = artifact_path(&current_exe, "update.exe");
    let _ = fs::remove_file(&part_path);
    let _ = fs::remove_file(&staged_path);

    let client = match reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(300))
        .user_agent(format!("ToriiBatch-Rust/{CURRENT_VERSION}"))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            let _ = progress_tx.send(SelfUpdateProgress::Failed(format!(
                "HTTP istemci hatası: {e}"
            )));
            return;
        }
    };

    let mut resp = match client.get(&download_url).send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            let _ = progress_tx.send(SelfUpdateProgress::Failed(format!(
                "İndirme başarısız: HTTP {}",
                r.status().as_u16()
            )));
            return;
        }
        Err(e) => {
            let _ = progress_tx.send(SelfUpdateProgress::Failed(format!(
                "İndirme bağlantı hatası: {e}"
            )));
            return;
        }
    };

    let total = resp.content_length().or(expected_size);
    let mut file = match File::create(&part_path) {
        Ok(f) => f,
        Err(e) => {
            let _ = progress_tx.send(SelfUpdateProgress::Failed(format!(
                "Geçici güncelleme dosyası oluşturulamadı (klasör salt-okunur olabilir): {e}"
            )));
            return;
        }
    };

    let mut downloaded: u64 = 0;
    let mut last_report: u64 = 0;
    let _ = progress_tx.send(SelfUpdateProgress::Downloading { downloaded: 0, total });

    loop {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                if let Err(e) = file.write_all(&chunk) {
                    drop(file);
                    let _ = fs::remove_file(&part_path);
                    let _ = progress_tx.send(SelfUpdateProgress::Failed(format!(
                        "Disk yazma hatası: {e}"
                    )));
                    return;
                }
                downloaded += chunk.len() as u64;
                if downloaded.saturating_sub(last_report) >= 131_072 {
                    last_report = downloaded;
                    let _ = progress_tx.send(SelfUpdateProgress::Downloading { downloaded, total });
                }
            }
            Ok(None) => break,
            Err(e) => {
                drop(file);
                let _ = fs::remove_file(&part_path);
                let _ = progress_tx.send(SelfUpdateProgress::Failed(format!(
                    "İndirme kesildi: {e}"
                )));
                return;
            }
        }
    }

    if let Err(e) = file.flush() {
        drop(file);
        let _ = fs::remove_file(&part_path);
        let _ = progress_tx.send(SelfUpdateProgress::Failed(format!(
            "Dosya diske yazılamadı: {e}"
        )));
        return;
    }
    drop(file);

    let _ = progress_tx.send(SelfUpdateProgress::Downloading { downloaded, total });
    let _ = progress_tx.send(SelfUpdateProgress::Installing);

    if let Err(e) = validate_pe_binary(&part_path, total) {
        let _ = fs::remove_file(&part_path);
        let _ = progress_tx.send(SelfUpdateProgress::Failed(e));
        return;
    }

    if let Err(e) = fs::rename(&part_path, &staged_path) {
        let _ = fs::remove_file(&part_path);
        let _ = progress_tx.send(SelfUpdateProgress::Failed(format!(
            "Güncelleme dosyası hazırlanamadı: {e}"
        )));
        return;
    }

    if let Err(e) = swap_executable(&current_exe, &staged_path) {
        let _ = fs::remove_file(&staged_path);
        let _ = progress_tx.send(SelfUpdateProgress::Failed(e));
        return;
    }

    info!("Güncelleme yüklendi, yeni sürüm başlatılıyor: {}", current_exe.display());
    if let Err(e) = std::process::Command::new(&current_exe).spawn() {
        warn!("Yeni sürüm otomatik başlatılamadı: {}", e);
        let _ = progress_tx.send(SelfUpdateProgress::Failed(format!(
            "Güncelleme uygulandı ancak yeniden başlatılamadı, uygulamayı elle açın: {e}"
        )));
        return;
    }

    let _ = progress_tx.send(SelfUpdateProgress::DoneRestarting);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_version("1.1.0", "v1.2.0"));
        assert!(is_newer_version("1.1.0", "v2.0.0"));
        assert!(!is_newer_version("1.1.0", "v1.1.0"));
        assert!(!is_newer_version("1.1.0", "v1.0.9"));
    }

    #[test]
    fn swap_executable_replaces_and_keeps_old_backup() {
        let dir = tempdir().unwrap();
        let cur = dir.path().join("ToriiBatch.exe");
        let staged = dir.path().join("ToriiBatch.exe.update.exe");
        fs::write(&cur, b"MZ-old").unwrap();
        fs::write(&staged, b"MZ-new").unwrap();

        swap_executable(&cur, &staged).unwrap();
        assert_eq!(fs::read(&cur).unwrap(), b"MZ-new");
        assert_eq!(fs::read(dir.path().join("ToriiBatch.exe.old")).unwrap(), b"MZ-old");
        assert!(!staged.exists());
    }

    #[test]
    fn validate_pe_rejects_non_mz_or_tiny() {
        let dir = tempdir().unwrap();
        let bad = dir.path().join("bad.exe");
        fs::write(&bad, b"<html>404</html>").unwrap();
        assert!(validate_pe_binary(&bad, None).is_err());
    }
}
