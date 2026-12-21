// language: Rust, file: src/core/engine.rs, target: Windows, Cargo
use crate::core::api_client::{ToriiApiClient, TranslateParams};
use crate::core::file_scanner::{ChapterInfo, build_output_path};
use crate::core::image_io::write_base64_image;
use crate::core::settings::AppSettings;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, Semaphore};
use tracing::warn;

const MAX_CONSECUTIVE_ERRORS: usize = 3;

#[derive(Debug, Clone)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum EngineEvent {
    ChapterStarted {
        chapter_name: String,
    },
    ChapterProgress {
        chapter_name: String,
        done: usize,
        total: usize,
    },
    ChapterFinished {
        chapter_name: String,
        success: bool,
    },
    ImageTranslated {
        chapter_name: String,
        source: PathBuf,
        output: PathBuf,
        credits_used: Option<f64>,
    },
    Log {
        level: LogLevel,
        message: String,
    },
    CreditsUpdated(f64),
    ErrorOccurred {
        chapter_name: String,
        error: String,
        source_path: PathBuf,
    },
    EtaUpdated(f64),
    FatalError(String),
    AllFinished {
        successful: usize,
        failed: usize,
        cancelled: bool,
    },
}

#[derive(Clone)]
pub struct EngineControl {
    cancel_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
    running_flag: Arc<AtomicBool>,
}

impl Default for EngineControl {
    fn default() -> Self {
        Self::new()
    }
}

impl EngineControl {
    pub fn new() -> Self {
        Self {
            cancel_flag: Arc::new(AtomicBool::new(false)),
            pause_flag: Arc::new(AtomicBool::new(false)),
            running_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn request_cancel(&self) {
        self.cancel_flag.store(true, Ordering::SeqCst);
        self.pause_flag.store(false, Ordering::SeqCst);
    }

    pub fn request_pause(&self) {
        self.pause_flag.store(true, Ordering::SeqCst);
    }

    pub fn request_resume(&self) {
        self.pause_flag.store(false, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel_flag.load(Ordering::SeqCst)
    }

    pub fn is_paused(&self) -> bool {
        self.pause_flag.load(Ordering::SeqCst)
    }

    pub fn is_running(&self) -> bool {
        self.running_flag.load(Ordering::SeqCst)
    }

    pub fn reset_for_run(&self) {
        self.cancel_flag.store(false, Ordering::SeqCst);
        self.pause_flag.store(false, Ordering::SeqCst);
        self.running_flag.store(true, Ordering::SeqCst);
    }

    pub fn mark_finished(&self) {
        self.running_flag.store(false, Ordering::SeqCst);
        self.pause_flag.store(false, Ordering::SeqCst);
    }
}

struct SharedCounters {
    page_times: Vec<f64>,
    pages_left: usize,
    successful: usize,
    failed: usize,
    auth_failed: bool,
}

pub fn is_fatal_api_error(err: &str) -> bool {
    let low = err.to_ascii_lowercase();
    const MARKERS: &[&str] = &[
        "http 401",
        "http 402",
        "http 403",
        "yetkisiz",
        "yetersiz kredi",
        "api anahtari gecersiz",
        "api anahtarı geçersiz",
        "byok saglayic",
        "byok sağlayıc",
        "byok icin",
        "byok için",
        "byok base",
        "bilinmeyen byok",
    ];
    MARKERS.iter().any(|m| low.contains(m))
}

fn emit(tx: &Sender<EngineEvent>, ev: EngineEvent) {
    let _ = tx.send(ev);
}

fn cleanup_tmp_files(dir: &Path) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("tmp") {
                let _ = fs::remove_file(p);
            }
        }
    }
}

pub async fn run_batch(
    chapters: Vec<ChapterInfo>,
    settings: AppSettings,
    source_root: PathBuf,
    output_root: PathBuf,
    control: EngineControl,
    tx: Sender<EngineEvent>,
) {
    if chapters.is_empty() {
        emit(
            &tx,
            EngineEvent::Log {
                level: LogLevel::Warn,
                message: "Çevrilecek bölüm bulunamadı.".into(),
            },
        );
        control.mark_finished();
        emit(
            &tx,
            EngineEvent::AllFinished {
                successful: 0,
                failed: 0,
                cancelled: false,
            },
        );
        return;
    }

    let total_pages: usize = chapters.iter().map(|c| c.page_count).sum();
    emit(
        &tx,
        EngineEvent::Log {
            level: LogLevel::Info,
            message: format!(
                "Çeviri başlıyor: {} bölüm, {} sayfa.",
                chapters.len(),
                total_pages
            ),
        },
    );

    let client = Arc::new(ToriiApiClient::from_settings(&settings));
    let counters = Arc::new(Mutex::new(SharedCounters {
        page_times: Vec::new(),
        pages_left: total_pages,
        successful: 0,
        failed: 0,
        auth_failed: false,
    }));
    let settings = Arc::new(settings);
    let source_root = Arc::new(source_root);
    let output_root = Arc::new(output_root);

    let concurrent = settings.max_concurrent_requests.max(1);
    if concurrent <= 1 {
        for ch in chapters {
            if control.is_cancelled() || counters.lock().await.auth_failed {
                emit(
                    &tx,
                    EngineEvent::Log {
                        level: LogLevel::Warn,
                        message: "Iptal edildi, islem durduruluyor.".into(),
                    },
                );
                break;
            }
            process_chapter(
                ch,
                Arc::clone(&client),
                Arc::clone(&settings),
                Arc::clone(&source_root),
                Arc::clone(&output_root),
                control.clone(),
                Arc::clone(&counters),
                tx.clone(),
            )
            .await;
        }
    } else {
        let sem = Arc::new(Semaphore::new(concurrent));
        let mut handles = Vec::new();
        for ch in chapters {
            let permit = sem.clone().acquire_owned().await.unwrap();
            let client = Arc::clone(&client);
            let settings = Arc::clone(&settings);
            let source_root = Arc::clone(&source_root);
            let output_root = Arc::clone(&output_root);
            let control = control.clone();
            let counters = Arc::clone(&counters);
            let tx = tx.clone();

            handles.push(tokio::spawn(async move {
                let _permit = permit;
                if control.is_cancelled() || counters.lock().await.auth_failed {
                    return;
                }
                process_chapter(
                    ch,
                    client,
                    settings,
                    source_root,
                    output_root,
                    control,
                    counters,
                    tx,
                )
                .await;
            }));
        }
        for h in handles {
            let _ = h.await;
        }
    }

    let guard = counters.lock().await;
    let successful = guard.successful;
    let failed = guard.failed;
    let cancelled = control.is_cancelled();
    drop(guard);

    control.mark_finished();
    emit(
        &tx,
        EngineEvent::Log {
            level: LogLevel::Info,
            message: format!(
                "Tum isler tamamlandi ({} basarili, {} hatali).",
                successful, failed
            ),
        },
    );
    emit(
        &tx,
        EngineEvent::AllFinished {
            successful,
            failed,
            cancelled,
        },
    );
}

#[allow(clippy::too_many_arguments)]
async fn process_chapter(
    chapter: ChapterInfo,
    client: Arc<ToriiApiClient>,
    settings: Arc<AppSettings>,
    source_root: Arc<PathBuf>,
    output_root: Arc<PathBuf>,
    control: EngineControl,
    counters: Arc<Mutex<SharedCounters>>,
    tx: Sender<EngineEvent>,
) {
    let output_dir = build_output_path(&chapter, &source_root, &output_root);
    if let Err(e) = fs::create_dir_all(&output_dir) {
        {
            let mut g = counters.lock().await;
            g.failed += chapter.page_count;
            g.pages_left = g.pages_left.saturating_sub(chapter.page_count);
        }
        emit(
            &tx,
            EngineEvent::ErrorOccurred {
                chapter_name: chapter.name.clone(),
                error: format!("Çıktı klasörü oluşturulamadı: {e}"),
                source_path: PathBuf::new(),
            },
        );
        emit(
            &tx,
            EngineEvent::ChapterFinished {
                chapter_name: chapter.name,
                success: false,
            },
        );
        return;
    }

    let total = chapter.page_count;
    let mut completed = 0usize;
    let mut failed = 0usize;
    let mut consecutive_errors = 0usize;
    let mut context = "None".to_string();

    let output_ext = if settings.output_image_format.trim().is_empty() {
        "png".to_string()
    } else {
        settings.output_image_format.trim().to_ascii_lowercase()
    };

    emit(
        &tx,
        EngineEvent::ChapterStarted {
            chapter_name: chapter.name.clone(),
        },
    );
    emit(
        &tx,
        EngineEvent::Log {
            level: LogLevel::Info,
            message: format!("[{}] Başladı — {} sayfa.", chapter.name, total),
        },
    );

    for (idx, source_path) in chapter.image_paths.iter().enumerate() {
        if control.is_cancelled() {
            emit(
                &tx,
                EngineEvent::Log {
                    level: LogLevel::Warn,
                    message: format!("[{}] İptal: kalan sayfalar atlandı.", chapter.name),
                },
            );
            cleanup_tmp_files(&output_dir);
            break;
        }

        while control.is_paused() && !control.is_cancelled() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        if control.is_cancelled() {
            cleanup_tmp_files(&output_dir);
            break;
        }

        let stem = source_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("page");
        let output_path = output_dir.join(format!("{stem}.{output_ext}"));
        let file_name = source_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("page");

        emit(
            &tx,
            EngineEvent::Log {
                level: LogLevel::Info,
                message: format!(
                    "[{}] Sayfa {}/{}: {} çevriliyor...",
                    chapter.name,
                    idx + 1,
                    total,
                    file_name
                ),
            },
        );

        let t0 = Instant::now();
        let params = TranslateParams {
            target_lang: settings.target_lang.clone(),
            translator: settings.translator.clone(),
            font: settings.font.clone(),
            text_align: settings.text_align.clone(),
            stroke_disabled: settings.stroke_disabled,
            min_font_size: settings.min_font_size,
            bubbles_only: settings.bubbles_only,
            custom_prompt: settings.custom_prompt.clone(),
            glossary: settings.glossary.clone(),
            context: Some(context.clone()),
            use_context: settings.use_context_chain,
            reasoning_effort: Some(settings.reasoning_effort.clone()),
            source_langs_whitelist: settings.source_langs_whitelist.clone(),
        };

        let resp = client.translate_image(source_path, &params).await;
        let elapsed = t0.elapsed().as_secs_f64();

        if !resp.success {
            let err_msg = resp
                .error
                .unwrap_or_else(|| "API isteği başarısız".to_string());
            failed += 1;
            consecutive_errors += 1;
            emit(
                &tx,
                EngineEvent::Log {
                    level: LogLevel::Error,
                    message: format!(
                        "[{}] Sayfa {} başarısız: {}",
                        chapter.name,
                        idx + 1,
                        err_msg
                    ),
                },
            );
            emit(
                &tx,
                EngineEvent::ErrorOccurred {
                    chapter_name: chapter.name.clone(),
                    error: err_msg.clone(),
                    source_path: source_path.clone(),
                },
            );
            {
                let mut g = counters.lock().await;
                g.failed += 1;
                update_eta_locked(&mut g, elapsed, &tx);
                if is_fatal_api_error(&err_msg) {
                    g.auth_failed = true;
                    control.request_cancel();
                    emit(&tx, EngineEvent::FatalError(err_msg));
                    break;
                }
            }
            if consecutive_errors == MAX_CONSECUTIVE_ERRORS {
                emit(
                    &tx,
                    EngineEvent::Log {
                        level: LogLevel::Warn,
                        message: format!(
                            "[{}] {} ardisik hata; kalan sayfalar denenmeye devam ediyor.",
                            chapter.name, MAX_CONSECUTIVE_ERRORS
                        ),
                    },
                );
            }
            emit(
                &tx,
                EngineEvent::ChapterProgress {
                    chapter_name: chapter.name.clone(),
                    done: completed + failed,
                    total,
                },
            );
            continue;
        }

        // Write translated image off the async executor
        let img_b64 = resp.image_b64.unwrap_or_default();
        let out_clone = output_path.clone();
        let save_res = tokio::task::spawn_blocking(move || write_base64_image(&img_b64, &out_clone))
            .await
            .unwrap_or_else(|e| Err(format!("Thread hatasi: {e}")));

        if let Err(e) = save_res {
            failed += 1;
            consecutive_errors += 1;
            emit(
                &tx,
                EngineEvent::Log {
                    level: LogLevel::Error,
                    message: format!("[{}] Disk yazma hatasi: {}", chapter.name, e),
                },
            );
            emit(
                &tx,
                EngineEvent::ErrorOccurred {
                    chapter_name: chapter.name.clone(),
                    error: e,
                    source_path: source_path.clone(),
                },
            );
            let mut g = counters.lock().await;
            g.failed += 1;
            update_eta_locked(&mut g, elapsed, &tx);
            emit(
                &tx,
                EngineEvent::ChapterProgress {
                    chapter_name: chapter.name.clone(),
                    done: completed + failed,
                    total,
                },
            );
            continue;
        }

        // Optional original backup
        if settings.keep_original_backup {
            let orig_ext = source_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("png");
            let backup_path = output_dir.join(format!("{stem}_original.{orig_ext}"));
            let src_c = source_path.clone();
            let _ = tokio::task::spawn_blocking(move || {
                if let Err(e) = fs::copy(&src_c, &backup_path) {
                    warn!("Orijinal yedek kopyalanamadi ({}): {}", src_c.display(), e);
                }
            })
            .await;
        }

        // Optional inpainted copy
        if settings.keep_inpainted_copy
            && let Some(inp_b64) = resp.inpainted_b64
            && !inp_b64.is_empty()
        {
            let inp_path = output_dir.join(format!("{stem}_inpainted.{output_ext}"));
            let _ = tokio::task::spawn_blocking(move || {
                if let Err(e) = write_base64_image(&inp_b64, &inp_path) {
                    warn!("Inpainted kopya kaydedilemedi: {}", e);
                }
            })
            .await;
        }

        completed += 1;
        consecutive_errors = 0;
        if settings.use_context_chain && !resp.context.is_empty() && resp.context != "None" {
            context = resp.context;
        }

        let credits_used = resp
            .metadata
            .as_ref()
            .and_then(|m| m.get("credits_used"))
            .and_then(|v| v.as_f64());
        let stack_surcharge = resp
            .metadata
            .as_ref()
            .and_then(|m| m.get("stack_surcharge"))
            .and_then(|v| v.as_f64())
            .filter(|&v| v > 0.0);

        emit(
            &tx,
            EngineEvent::ImageTranslated {
                chapter_name: chapter.name.clone(),
                source: source_path.clone(),
                output: output_path,
                credits_used,
            },
        );
        if let Some(cr) = resp.credits_remaining {
            emit(&tx, EngineEvent::CreditsUpdated(cr));
        }
        let cost_note = match (credits_used, stack_surcharge) {
            (Some(c), Some(s)) => {
                format!(", {c:.2} kredi, +{s:.2} birleşik sayfa ek ücreti")
            }
            (Some(c), None) => format!(", {c:.2} kredi"),
            _ => String::new(),
        };
        emit(
            &tx,
            EngineEvent::Log {
                level: if stack_surcharge.is_some() {
                    LogLevel::Warn
                } else {
                    LogLevel::Info
                },
                message: format!(
                    "[{}] Sayfa {} tamamlandı ({:.1}s{}).",
                    chapter.name,
                    idx + 1,
                    elapsed,
                    cost_note
                ),
            },
        );
        {
            let mut g = counters.lock().await;
            g.successful += 1;
            update_eta_locked(&mut g, elapsed, &tx);
        }
        emit(
            &tx,
            EngineEvent::ChapterProgress {
                chapter_name: chapter.name.clone(),
                done: completed + failed,
                total,
            },
        );
    }

    let finished_all = (completed + failed) == total && !control.is_cancelled();
    let success = finished_all && failed == 0;
    emit(
        &tx,
        EngineEvent::ChapterFinished {
            chapter_name: chapter.name.clone(),
            success,
        },
    );
    emit(
        &tx,
        EngineEvent::Log {
            level: if success {
                LogLevel::Info
            } else {
                LogLevel::Warn
            },
            message: format!(
                "[{}] Bitti — {} başarılı, {} hatalı.",
                chapter.name, completed, failed
            ),
        },
    );
}

fn update_eta_locked(g: &mut SharedCounters, elapsed: f64, tx: &Sender<EngineEvent>) {
    if elapsed > 0.0 {
        g.page_times.push(elapsed);
        if g.page_times.len() > 20 {
            g.page_times.remove(0);
        }
    }
    g.pages_left = g.pages_left.saturating_sub(1);
    if !g.page_times.is_empty() {
        let avg = g.page_times.iter().sum::<f64>() / g.page_times.len() as f64;
        emit(tx, EngineEvent::EtaUpdated(avg * g.pages_left as f64));
    }
}
