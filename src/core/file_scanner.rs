// language: Rust, file: src/core/file_scanner.rs, target: Windows, Cargo
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use tracing::{debug, info, warn};

pub const SUPPORTED_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp", "bmp", "avif"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChapterStatus {
    Pending,
    InProgress,
    Done,
    Error,
    Skipped,
}

impl ChapterStatus {
    pub fn label_tr(self) -> &'static str {
        match self {
            ChapterStatus::Pending => "Bekliyor",
            ChapterStatus::InProgress => "İşleniyor",
            ChapterStatus::Done => "Tamamlandı",
            ChapterStatus::Error => "Hatalı",
            ChapterStatus::Skipped => "Atlandı",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChapterInfo {
    pub name: String,
    pub path: PathBuf,
    pub image_paths: Vec<PathBuf>,
    pub page_count: usize,
    pub status: ChapterStatus,
    pub progress: f32,
    pub completed_pages: usize,
    pub error_message: Option<String>,
    pub selected: bool,
}

impl ChapterInfo {
    pub fn new(name: String, path: PathBuf, image_paths: Vec<PathBuf>) -> Self {
        let page_count = image_paths.len();
        Self {
            name,
            path,
            image_paths,
            page_count,
            status: ChapterStatus::Pending,
            progress: 0.0,
            completed_pages: 0,
            error_message: None,
            selected: true,
        }
    }
}

pub fn is_supported_image(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| SUPPORTED_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn files_here(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        warn!("Klasor okunamadi: {}", folder.display());
        return Vec::new();
    };
    entries
        .filter_map(|e| e.ok().map(|de| de.path()))
        .filter(|p| is_supported_image(p))
        .collect()
}

fn subdirs_here(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .filter_map(|e| e.ok().map(|de| de.path()))
        .filter(|p| p.is_dir())
        .collect()
}

fn collect_images(directory: &Path) -> Vec<PathBuf> {
    let mut files = files_here(directory);
    if files.is_empty() {
        for kid in subdirs_here(directory) {
            let nested = files_here(&kid);
            if !nested.is_empty() {
                files.extend(nested);
                continue;
            }
            for grandkid in subdirs_here(&kid) {
                files.extend(files_here(&grandkid));
            }
        }
    }
    files.sort_by(|a, b| {
        let na = a.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let nb = b.file_name().and_then(|s| s.to_str()).unwrap_or("");
        natord::compare_ignore_case(na, nb)
    });
    files
}

pub fn scan_root_folder(root_path: &Path) -> Result<Vec<ChapterInfo>, String> {
    if !root_path.exists() {
        return Err(format!("Kok klasor bulunamadi: {}", root_path.display()));
    }
    if !root_path.is_dir() {
        return Err(format!(
            "Belirtilen yol bir klasor degil: {}",
            root_path.display()
        ));
    }

    let mut subdirs = subdirs_here(root_path);
    let mut chapters = Vec::new();

    if !subdirs.is_empty() {
        subdirs.sort_by(|a, b| {
            let na = a.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let nb = b.file_name().and_then(|s| s.to_str()).unwrap_or("");
            natord::compare_ignore_case(na, nb)
        });
        for subdir in subdirs {
            let name = subdir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Bolum")
                .to_string();
            let images = collect_images(&subdir);
            if images.is_empty() {
                warn!("Gorsel bulunamadi, bolum atlaniyor: {}", name);
                continue;
            }
            debug!("Bolum tarandi: {} ({} sayfa)", name, images.len());
            chapters.push(ChapterInfo::new(name, subdir, images));
        }
    } else {
        let images = collect_images(root_path);
        if !images.is_empty() {
            let name = root_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Bolum")
                .to_string();
            debug!(
                "Kok klasor tek bolum olarak tarandi: {} ({} sayfa)",
                name,
                images.len()
            );
            chapters.push(ChapterInfo::new(name, root_path.to_path_buf(), images));
        } else {
            warn!("Kok klasorde hic gorsel bulunamadi: {}", root_path.display());
        }
    }

    let total_pages: usize = chapters.iter().map(|c| c.page_count).sum();
    info!(
        "Tarama tamamlandi: {} bolum, toplam {} sayfa.",
        chapters.len(),
        total_pages
    );
    Ok(chapters)
}

pub fn build_output_path(chapter: &ChapterInfo, root_path: &Path, output_root: &Path) -> PathBuf {
    match chapter.path.strip_prefix(root_path) {
        Ok(rel) if rel.as_os_str().is_empty() => output_root.to_path_buf(),
        Ok(rel) => output_root.join(rel),
        Err(_) => output_root.join(&chapter.name),
    }
}

pub fn filter_already_translated(
    chapter: &ChapterInfo,
    output_root: &Path,
    source_root: Option<&Path>,
) -> ChapterInfo {
    let output_dir = match source_root {
        Some(sr) if !sr.as_os_str().is_empty() => build_output_path(chapter, sr, output_root),
        _ => output_root.join(&chapter.name),
    };

    if !output_dir.is_dir() {
        return chapter.clone();
    }

    let mut existing_bases: HashSet<String> = HashSet::new();
    if let Ok(entries) = fs::read_dir(&output_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !is_supported_image(&p) {
                continue;
            }
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                let low = stem.to_ascii_lowercase();
                if low.ends_with("_original")
                    || low.ends_with("_inpainted")
                    || low.ends_with("_preview")
                {
                    continue;
                }
                existing_bases.insert(low);
            }
        }
    }

    let remaining: Vec<PathBuf> = chapter
        .image_paths
        .iter()
        .filter(|img| {
            img.file_stem()
                .and_then(|s| s.to_str())
                .map(|s| !existing_bases.contains(&s.to_ascii_lowercase()))
                .unwrap_or(true)
        })
        .cloned()
        .collect();

    let skipped = chapter.page_count.saturating_sub(remaining.len());
    if skipped > 0 {
        info!(
            "[{}] {} sayfa zaten cevrilmis, atlaniyor. Kalan: {} sayfa.",
            chapter.name,
            skipped,
            remaining.len()
        );
    }

    let mut out = chapter.clone();
    out.page_count = remaining.len();
    out.image_paths = remaining;
    if out.image_paths.is_empty() {
        out.status = ChapterStatus::Skipped;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn scans_natural_order_and_filters_resume() {
        let dir = tempdir().unwrap();
        let ch2 = dir.path().join("Chapter 2");
        let ch10 = dir.path().join("Chapter 10");
        fs::create_dir_all(&ch2).unwrap();
        fs::create_dir_all(&ch10).unwrap();
        fs::write(ch2.join("10.jpg"), b"x").unwrap();
        fs::write(ch2.join("2.jpg"), b"x").unwrap();
        fs::write(ch10.join("01.png"), b"x").unwrap();

        let chapters = scan_root_folder(dir.path()).unwrap();
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].name, "Chapter 2");
        assert_eq!(chapters[1].name, "Chapter 10");
        assert!(chapters[0].image_paths[0].ends_with("2.jpg"));
        assert!(chapters[0].image_paths[1].ends_with("10.jpg"));

        let out_dir = tempdir().unwrap();
        let out_ch2 = out_dir.path().join("Chapter 2");
        fs::create_dir_all(&out_ch2).unwrap();
        fs::write(out_ch2.join("2.png"), b"done").unwrap();
        fs::write(out_ch2.join("10_original.jpg"), b"bak").unwrap();

        let filtered = filter_already_translated(&chapters[0], out_dir.path(), Some(dir.path()));
        assert_eq!(filtered.page_count, 1);
        assert!(filtered.image_paths[0].ends_with("10.jpg"));
    }
}
