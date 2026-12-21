// language: Rust, file: src/ui/app.rs, target: Windows, Cargo
use crate::core::api_client::{ToriiApiClient, TranslateParams};
use crate::core::catalog_sync::{CATALOG_URL, CatalogResult, sync_catalog};
use crate::core::engine::{EngineControl, EngineEvent, LogLevel, run_batch};
use crate::core::file_scanner::{
    ChapterInfo, ChapterStatus, filter_already_translated, scan_root_folder,
};
use crate::core::history::HistoryManager;
use crate::core::image_io::write_base64_image;
use crate::core::settings::AppSettings;
use crate::core::tray::{TrayCommand, TrayHandle};
use crate::core::updater::{
    CURRENT_VERSION, SelfUpdateProgress, UpdateInfo, check_latest_release,
    download_and_apply_update,
};
use crate::ui::settings_modal::{SettingsAction, SettingsModalState};
use crate::ui::theme::{Palette, apply_theme, install_fonts, palette_for};
use crate::ui::tools_modals::{
    AccountAction, AccountModalState, HistoryModalState, SingleToolAction, SingleToolsModalState,
    fmt_duration,
};
use chrono::Local;
use egui::{Align, Color32, Layout, ProgressBar, RichText, ScrollArea, TextEdit, Ui};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
struct LogEntry {
    timestamp: String,
    level: LogLevel,
    message: String,
}

#[derive(Debug, Clone)]
struct ToastMessage {
    text: String,
    kind: LogLevel,
    created: Instant,
    action_open_dir: Option<PathBuf>,
    action_open_url: Option<String>,
    action_install_update: bool,
    sticky: bool,
}

enum BgResult {
    Credits(Result<f64, String>, bool),
    CatalogSynced(CatalogResult, Box<AppSettings>),
    UpdateChecked(Result<UpdateInfo, String>, bool),
    UsageFetched(Result<String, String>),
    KeysFetched(Result<String, String>),
    ShareFinished(Result<String, String>),
    SingleTranslateDone(Result<PathBuf, String>, Option<f64>),
    SingleTextTranslateDone(Result<String, String>, Option<f64>),
    SingleOcrDone(Result<String, String>, Option<f64>),
    SingleColorizeDone(Result<PathBuf, String>, Option<f64>),
    SingleInpaintDone(Result<PathBuf, String>, Option<f64>),
    SingleTypesetDone(Result<PathBuf, String>, Option<f64>),
}

pub struct ToriiBatchApp {
    rt: tokio::runtime::Handle,
    settings: AppSettings,
    history: HistoryManager,

    // Folder & chapters
    source_folder: Option<PathBuf>,
    output_folder: Option<PathBuf>,
    chapters: Vec<ChapterInfo>,
    chapter_filter: String,
    job_queue: VecDeque<(PathBuf, PathBuf)>,

    // Engine state
    control: EngineControl,
    engine_rx: Option<Receiver<EngineEvent>>,
    bg_tx: Sender<BgResult>,
    bg_rx: Receiver<BgResult>,
    tray: TrayHandle,
    tray_rx: Receiver<TrayCommand>,

    // Self-updater state
    available_update: Option<UpdateInfo>,
    update_rx: Option<Receiver<SelfUpdateProgress>>,
    update_progress: Option<(u64, Option<u64>)>,
    update_installing: bool,
    pending_restart_close: bool,

    // Live counters
    total_pages: usize,
    done_pages: usize,
    successful_pages: usize,
    failed_pages: usize,
    done_chapters: usize,
    total_chapters: usize,
    eta_secs: Option<f64>,
    credits: Option<f64>,
    failed_page_paths: HashMap<String, Vec<PathBuf>>,
    status_line: String,

    // Session tracking
    session_started_at: f64,
    session_start_credits: Option<f64>,
    session_credits_used: f64,

    // Logs & toast
    logs: Vec<LogEntry>,
    log_filter: String,
    toast: Option<ToastMessage>,

    // Modals
    settings_modal: SettingsModalState,
    history_modal: HistoryModalState,
    account_modal: AccountModalState,
    single_tools_modal: SingleToolsModalState,
    ui_initialized: bool,
}

impl ToriiBatchApp {
    pub fn new(rt: tokio::runtime::Handle) -> Self {
        let settings = AppSettings::load();
        let history = HistoryManager::open_default();
        let (bg_tx, bg_rx) = mpsc::channel();
        let (tray, tray_rx) = TrayHandle::start();
        let settings_modal = SettingsModalState::new(&settings);

        let mut app = Self {
            rt,
            settings: settings.clone(),
            history,
            source_folder: None,
            output_folder: None,
            chapters: Vec::new(),
            chapter_filter: String::new(),
            job_queue: VecDeque::new(),
            control: EngineControl::new(),
            engine_rx: None,
            bg_tx,
            bg_rx,
            tray,
            tray_rx,
            available_update: None,
            update_rx: None,
            update_progress: None,
            update_installing: false,
            pending_restart_close: false,
            total_pages: 0,
            done_pages: 0,
            successful_pages: 0,
            failed_pages: 0,
            done_chapters: 0,
            total_chapters: 0,
            eta_secs: None,
            credits: None,
            failed_page_paths: HashMap::new(),
            status_line: "Hazır".to_string(),
            session_started_at: 0.0,
            session_start_credits: None,
            session_credits_used: 0.0,
            logs: Vec::new(),
            log_filter: String::new(),
            toast: None,
            settings_modal,
            history_modal: HistoryModalState::default(),
            account_modal: AccountModalState::default(),
            single_tools_modal: SingleToolsModalState::default(),
            ui_initialized: false,
        };

        if !settings.source_folder.is_empty() {
            let p = PathBuf::from(&settings.source_folder);
            if p.is_dir() {
                app.set_source_folder(p, false);
            }
        }
        if !settings.output_folder.is_empty() {
            app.output_folder = Some(PathBuf::from(&settings.output_folder));
        }

        if !settings.api_key.trim().is_empty() {
            app.trigger_refresh_credits(false, settings.clone());
        } else {
            app.push_log(
                LogLevel::Warn,
                "API anahtarı ayarlanmamış. Sağ üstten Ayarlar → API ve Kimlik bölümünden ekleyin.",
            );
        }
        if settings.auto_sync_catalog {
            app.trigger_catalog_sync();
        }
        if settings.check_updates {
            app.trigger_update_check(false);
        }

        app
    }

    fn push_log(&mut self, level: LogLevel, msg: impl Into<String>) {
        self.logs.push(LogEntry {
            timestamp: Local::now().format("%H:%M:%S").to_string(),
            level,
            message: msg.into(),
        });
        if self.logs.len() > 2000 {
            self.logs.drain(0..500);
        }
    }

    fn show_toast(&mut self, text: impl Into<String>, kind: LogLevel, open_dir: Option<PathBuf>) {
        self.toast = Some(ToastMessage {
            text: text.into(),
            kind,
            created: Instant::now(),
            action_open_dir: open_dir,
            action_open_url: None,
            action_install_update: false,
            sticky: false,
        });
    }

    fn show_update_toast(&mut self, info: &UpdateInfo) {
        self.toast = Some(ToastMessage {
            text: format!(
                "Yeni sürüm mevcut: {} (mevcut: v{})",
                info.latest_version, CURRENT_VERSION
            ),
            kind: LogLevel::Info,
            created: Instant::now(),
            action_open_dir: None,
            action_open_url: Some(info.html_url.clone()),
            action_install_update: info.download_url.is_some(),
            sticky: true,
        });
    }

    fn start_self_update(&mut self) {
        if self.update_rx.is_some() {
            return;
        }
        if self.control.is_running() {
            self.show_toast(
                "Önce devam eden çeviri işlemini bitirin veya iptal edin.",
                LogLevel::Warn,
                None,
            );
            return;
        }
        let Some(ref info) = self.available_update else {
            return;
        };
        let Some(url) = info.download_url.clone() else {
            let _ = open::that(&info.html_url);
            return;
        };

        let expected_size = info.asset_size;
        let version = info.latest_version.clone();
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);
        self.update_progress = Some((0, expected_size));
        self.update_installing = false;
        self.settings_modal.update_busy = true;
        self.settings_modal.update_status = Some(format!("{version} indiriliyor..."));
        self.status_line = format!("Güncelleme indiriliyor ({version})...");
        self.push_log(LogLevel::Info, format!("Otomatik güncelleme başladı: {version}"));
        self.toast = None;

        self.rt.spawn(async move {
            download_and_apply_update(url, expected_size, tx).await;
        });
    }

    fn trigger_update_check(&self, manual: bool) {
        let tx = self.bg_tx.clone();
        self.rt.spawn(async move {
            let res = check_latest_release().await;
            let _ = tx.send(BgResult::UpdateChecked(res, manual));
        });
    }

    fn selected_page_count(&self) -> usize {
        self.chapters
            .iter()
            .filter(|c| c.selected)
            .map(|c| c.page_count)
            .sum()
    }

    fn estimated_batch_credits(&self, page_count: usize) -> f64 {
        page_count as f64 * self.settings.estimated_cost_per_page()
    }

    fn default_output_for(folder: &std::path::Path) -> PathBuf {
        let name = folder
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("output");
        folder.with_file_name(format!("{name}_translated"))
    }

    fn set_source_folder(&mut self, folder: PathBuf, save_settings: bool) {
        let default_out = Self::default_output_for(&folder);
        self.source_folder = Some(folder.clone());
        self.output_folder = Some(default_out.clone());

        self.settings.source_folder = folder.to_string_lossy().to_string();
        self.settings.output_folder = default_out.to_string_lossy().to_string();
        if save_settings {
            let _ = self.settings.save();
        }
        self.rescan_chapters();
    }

    fn rescan_chapters(&mut self) {
        let Some(ref src) = self.source_folder else {
            return;
        };
        match scan_root_folder(src) {
            Ok(list) => {
                let total_p: usize = list.iter().map(|c| c.page_count).sum();
                let count = list.len();
                self.chapters = list;
                self.total_pages = total_p;
                self.done_pages = 0;
                self.successful_pages = 0;
                self.failed_pages = 0;
                self.done_chapters = 0;
                self.total_chapters = count;
                self.failed_page_paths.clear();
                self.push_log(
                    LogLevel::Info,
                    format!("Tarama tamamlandı: {count} bölüm, {total_p} sayfa."),
                );
            }
            Err(e) => {
                self.push_log(LogLevel::Error, format!("Klasör taranamadı: {e}"));
                self.show_toast(e, LogLevel::Error, None);
            }
        }
    }

    fn start_translation(&mut self, retry_only_failed: bool) {
        if self.control.is_running() {
            return;
        }
        if self.settings.api_key.trim().is_empty() {
            self.show_toast(
                "Önce Ayarlar'dan Torii API anahtarınızı girin.",
                LogLevel::Warn,
                None,
            );
            self.settings_modal.open_with(&self.settings);
            return;
        }
        let Some(src_root) = self.source_folder.clone() else {
            self.show_toast("Önce kaynak klasör seçin.", LogLevel::Warn, None);
            return;
        };
        let out_root = self
            .output_folder
            .clone()
            .unwrap_or_else(|| Self::default_output_for(&src_root));
        self.output_folder = Some(out_root.clone());

        let mut to_run: Vec<ChapterInfo> = Vec::new();
        if retry_only_failed {
            for ch in &mut self.chapters {
                if let Some(paths) = self.failed_page_paths.get(&ch.name)
                    && !paths.is_empty()
                {
                    let mut retry_ch = ch.clone();
                    retry_ch.image_paths = paths.clone();
                    retry_ch.page_count = paths.len();
                    retry_ch.status = ChapterStatus::Pending;
                    ch.status = ChapterStatus::Pending;
                    ch.progress = 0.0;
                    ch.completed_pages = 0;
                    ch.error_message = None;
                    to_run.push(retry_ch);
                }
            }
        } else {
            for ch in &mut self.chapters {
                if !ch.selected {
                    continue;
                }
                ch.status = ChapterStatus::Pending;
                ch.progress = 0.0;
                ch.completed_pages = 0;
                ch.error_message = None;

                let prepared = if self.settings.resume_mode {
                    let f = filter_already_translated(ch, &out_root, Some(&src_root));
                    if f.image_paths.is_empty() {
                        ch.status = ChapterStatus::Skipped;
                        ch.progress = 1.0;
                        continue;
                    }
                    f
                } else {
                    ch.clone()
                };
                to_run.push(prepared);
            }
        }

        if to_run.is_empty() {
            self.show_toast(
                "Çevrilecek yeni sayfa bulunamadı (tümü zaten çevrilmiş veya seçili değil).",
                LogLevel::Info,
                None,
            );
            return;
        }

        self.total_pages = to_run.iter().map(|c| c.page_count).sum();
        let est_cost = self.estimated_batch_credits(self.total_pages);
        if let Some(bal) = self.credits
            && bal + 0.01 < est_cost
        {
            self.push_log(
                LogLevel::Warn,
                format!(
                    "Uyarı: Tahmini kredi (~{:.1}) mevcut bakiyeden ({:.2}) yüksek.",
                    est_cost, bal
                ),
            );
            self.show_toast(
                format!(
                    "Uyarı: Tahmini maliyet ~{:.1} kredi, mevcut bakiye {:.2} kredi.",
                    est_cost, bal
                ),
                LogLevel::Warn,
                None,
            );
        }
        self.total_chapters = to_run.len();
        self.done_pages = 0;
        self.successful_pages = 0;
        self.failed_pages = 0;
        self.done_chapters = 0;
        self.eta_secs = None;
        self.failed_page_paths.clear();
        self.status_line = "Çevriliyor...".to_string();
        self.session_started_at = now_unix();
        self.session_start_credits = self.credits;
        self.session_credits_used = 0.0;

        self.control.reset_for_run();
        let (tx, rx) = mpsc::channel();
        self.engine_rx = Some(rx);

        let settings = self.settings.clone();
        let ctrl = self.control.clone();
        self.rt.spawn(async move {
            run_batch(to_run, settings, src_root, out_root, ctrl, tx).await;
        });
    }

    fn trigger_refresh_credits(&self, from_settings: bool, settings: AppSettings) {
        let tx = self.bg_tx.clone();
        self.rt.spawn(async move {
            let client = ToriiApiClient::from_settings(&settings);
            let res = client.get_credits().await;
            let _ = tx.send(BgResult::Credits(res, from_settings));
        });
    }

    fn trigger_catalog_sync(&self) {
        let tx = self.bg_tx.clone();
        let mut s = self.settings.clone();
        self.rt.spawn(async move {
            let res = sync_catalog(&mut s, CATALOG_URL).await;
            let _ = tx.send(BgResult::CatalogSynced(res, Box::new(s)));
        });
    }

    fn poll_events(&mut self) {
        let mut engine_finished = false;
        let mut pending_events = Vec::new();
        if let Some(ref rx) = self.engine_rx {
            while let Ok(ev) = rx.try_recv() {
                pending_events.push(ev);
            }
        }

        for ev in pending_events {
            match ev {
                EngineEvent::ChapterStarted { chapter_name } => {
                    self.status_line = format!("İşleniyor: {chapter_name}");
                    if let Some(ch) = self.chapters.iter_mut().find(|c| c.name == chapter_name) {
                        ch.status = ChapterStatus::InProgress;
                    }
                }
                EngineEvent::ChapterProgress {
                    chapter_name,
                    done,
                    total,
                } => {
                    if let Some(ch) = self.chapters.iter_mut().find(|c| c.name == chapter_name) {
                        ch.completed_pages = done;
                        ch.progress = if total > 0 {
                            done as f32 / total as f32
                        } else {
                            1.0
                        };
                    }
                    if self.done_pages < self.total_pages {
                        self.done_pages += 1;
                    }
                }
                EngineEvent::ChapterFinished {
                    chapter_name,
                    success,
                } => {
                    self.done_chapters += 1;
                    if let Some(ch) = self.chapters.iter_mut().find(|c| c.name == chapter_name) {
                        ch.status = if success {
                            ChapterStatus::Done
                        } else {
                            ChapterStatus::Error
                        };
                        if success {
                            ch.progress = 1.0;
                        }
                    }
                }
                EngineEvent::ImageTranslated { credits_used, .. } => {
                    self.successful_pages += 1;
                    if let Some(cu) = credits_used {
                        self.session_credits_used += cu;
                    }
                }
                EngineEvent::Log { level, message } => {
                    self.push_log(level, message);
                }
                EngineEvent::CreditsUpdated(cr) => {
                    self.credits = Some(cr);
                }
                EngineEvent::ErrorOccurred {
                    chapter_name,
                    error,
                    source_path,
                } => {
                    self.failed_pages += 1;
                    if !source_path.as_os_str().is_empty() {
                        self.failed_page_paths
                            .entry(chapter_name.clone())
                            .or_default()
                            .push(source_path);
                    }
                    if let Some(ch) = self.chapters.iter_mut().find(|c| c.name == chapter_name) {
                        ch.error_message = Some(error);
                    }
                }
                EngineEvent::EtaUpdated(secs) => {
                    self.eta_secs = Some(secs);
                }
                EngineEvent::FatalError(err) => {
                    self.status_line = "Kritik hata nedeniyle durduruldu".into();
                    self.show_toast(format!("Kritik Hata: {err}"), LogLevel::Error, None);
                }
                EngineEvent::AllFinished {
                    successful,
                    failed,
                    cancelled,
                } => {
                    engine_finished = true;
                    self.eta_secs = None;
                    let ended_at = now_unix();
                    let credits_spent = if self.session_credits_used > 0.0 {
                        self.session_credits_used
                    } else {
                        match (self.session_start_credits, self.credits) {
                            (Some(start), Some(end)) => (start - end).max(0.0),
                            _ => 0.0,
                        }
                    };
                    if successful + failed > 0 {
                        self.history.add_session(
                            self.session_started_at,
                            ended_at,
                            &self
                                .source_folder
                                .as_ref()
                                .map(|p| p.to_string_lossy().to_string())
                                .unwrap_or_default(),
                            &self
                                .output_folder
                                .as_ref()
                                .map(|p| p.to_string_lossy().to_string())
                                .unwrap_or_default(),
                            (successful + failed) as i64,
                            successful as i64,
                            failed as i64,
                            self.total_chapters as i64,
                            credits_spent,
                            &self.settings.translator,
                        );
                    }

                    if cancelled {
                        self.status_line = "İptal edildi".into();
                    } else {
                        self.status_line =
                            format!("Tamamlandı: {successful} başarılı, {failed} hatalı");
                        let kind = if failed == 0 {
                            LogLevel::Info
                        } else {
                            LogLevel::Warn
                        };
                        let summary =
                            format!("Çeviri tamamlandı: {successful} başarılı, {failed} hatalı.");
                        self.show_toast(summary.clone(), kind, self.output_folder.clone());
                        self.tray.notify("ToriiBatch — İş Tamamlandı", &summary, true);

                        if let Some((next_src, next_out)) = self.job_queue.pop_front() {
                            self.push_log(
                                LogLevel::Info,
                                format!(
                                    "Kuyruktan sonraki iş başlatılıyor: {}",
                                    next_src.display()
                                ),
                            );
                            self.source_folder = Some(next_src);
                            self.output_folder = Some(next_out);
                            self.rescan_chapters();
                            self.start_translation(false);
                            engine_finished = false;
                        }
                    }
                }
            }
        }

        if engine_finished {
            self.engine_rx = None;
        }

        while let Ok(res) = self.bg_rx.try_recv() {
            match res {
                BgResult::Credits(Ok(cr), from_settings) => {
                    self.credits = Some(cr);
                    if from_settings {
                        self.settings_modal.credits_status =
                            Some(format!("Bakiye: {:.2} kredi", cr));
                    }
                }
                BgResult::Credits(Err(e), from_settings) => {
                    if from_settings {
                        self.settings_modal.credits_status = Some(format!("Hata: {e}"));
                    } else {
                        self.push_log(LogLevel::Warn, format!("Kredi okunamadı: {e}"));
                    }
                }
                BgResult::CatalogSynced(cat, updated) => {
                    if cat.success {
                        self.settings.translator_options = updated.translator_options.clone();
                        self.settings.font_options = updated.font_options.clone();
                        self.settings.language_options = updated.language_options.clone();
                        self.settings.catalog_last_sync = updated.catalog_last_sync.clone();
                        self.settings.model_credit_costs = updated.model_credit_costs.clone();
                        self.settings_modal.draft.translator_options = updated.translator_options;
                        self.settings_modal.draft.font_options = updated.font_options;
                        self.settings_modal.draft.language_options = updated.language_options;
                        self.settings_modal.draft.catalog_last_sync = updated.catalog_last_sync;
                        self.settings_modal.draft.model_credit_costs = updated.model_credit_costs;
                        let msg = format!(
                            "Katalog güncellendi: {} model, {} font ({} yeni model, {} yeni font).",
                            cat.models.len(),
                            cat.fonts.len(),
                            cat.added_models.len(),
                            cat.added_fonts.len()
                        );
                        self.settings_modal.sync_status = Some(msg.clone());
                        if !cat.added_models.is_empty() || !cat.added_fonts.is_empty() {
                            self.push_log(LogLevel::Info, msg);
                        }
                    } else {
                        self.settings_modal.sync_status = Some(format!("Hata: {}", cat.error));
                    }
                }
                BgResult::UpdateChecked(res, manual) => match res {
                    Ok(info) => {
                        if info.is_newer {
                            let msg = format!(
                                "Yeni sürüm mevcut: {} (mevcut: v{})",
                                info.latest_version, CURRENT_VERSION
                            );
                            self.available_update = Some(info.clone());
                            self.settings_modal.available_update = Some(info.clone());
                            self.settings_modal.update_status = Some(msg.clone());
                            self.push_log(LogLevel::Info, msg);
                            self.show_update_toast(&info);
                        } else {
                            self.available_update = None;
                            self.settings_modal.available_update = None;
                            if manual {
                                self.settings_modal.update_status = Some(format!(
                                    "Güncel sürüm kullanılıyor (v{CURRENT_VERSION})."
                                ));
                            }
                        }
                    }
                    Err(e) => {
                        if manual {
                            self.settings_modal.update_status = Some(format!("Hata: {e}"));
                        }
                    }
                },
                BgResult::UsageFetched(res) => {
                    self.account_modal.busy = false;
                    self.account_modal.usage_output = match res {
                        Ok(s) => s,
                        Err(e) => format!("Hata: {e}"),
                    };
                }
                BgResult::KeysFetched(res) => {
                    self.account_modal.busy = false;
                    self.account_modal.keys_output = match res {
                        Ok(s) => s,
                        Err(e) => format!("Hata: {e}"),
                    };
                }
                BgResult::ShareFinished(res) => {
                    self.account_modal.busy = false;
                    self.account_modal.share_output = match res {
                        Ok(s) => {
                            self.trigger_refresh_credits(false, self.settings.clone());
                            s
                        }
                        Err(e) => format!("Hata: {e}"),
                    };
                }
                BgResult::SingleTranslateDone(res, cr) => {
                    self.single_tools_modal.busy = false;
                    if let Some(c) = cr {
                        self.credits = Some(c);
                    }
                    match res {
                        Ok(path) => {
                            self.single_tools_modal.status_text =
                                format!("Kaydedildi: {}", path.display());
                            self.single_tools_modal.last_saved_output = Some(path);
                        }
                        Err(e) => self.single_tools_modal.status_text = format!("Hata: {e}"),
                    }
                }
                BgResult::SingleTextTranslateDone(res, cr) => {
                    self.single_tools_modal.busy = false;
                    if let Some(c) = cr {
                        self.credits = Some(c);
                    }
                    match res {
                        Ok(text) => {
                            self.single_tools_modal.status_text = "Metin çevirisi tamamlandı.".into();
                            self.single_tools_modal.text_output = text;
                        }
                        Err(e) => self.single_tools_modal.status_text = format!("Hata: {e}"),
                    }
                }
                BgResult::SingleOcrDone(res, cr) => {
                    self.single_tools_modal.busy = false;
                    if let Some(c) = cr {
                        self.credits = Some(c);
                    }
                    match res {
                        Ok(text) => {
                            self.single_tools_modal.status_text = "OCR tamamlandı.".into();
                            self.single_tools_modal.ocr_output = text;
                        }
                        Err(e) => self.single_tools_modal.status_text = format!("Hata: {e}"),
                    }
                }
                BgResult::SingleColorizeDone(res, cr) => {
                    self.single_tools_modal.busy = false;
                    if let Some(c) = cr {
                        self.credits = Some(c);
                    }
                    match res {
                        Ok(path) => {
                            self.single_tools_modal.status_text =
                                format!("Renklendirilmiş görsel kaydedildi: {}", path.display());
                            self.single_tools_modal.last_saved_output = Some(path);
                        }
                        Err(e) => self.single_tools_modal.status_text = format!("Hata: {e}"),
                    }
                }
                BgResult::SingleInpaintDone(res, cr) => {
                    self.single_tools_modal.busy = false;
                    if let Some(c) = cr {
                        self.credits = Some(c);
                    }
                    match res {
                        Ok(path) => {
                            self.single_tools_modal.status_text =
                                format!("Inpaint kaydedildi: {}", path.display());
                            self.single_tools_modal.last_saved_output = Some(path);
                        }
                        Err(e) => self.single_tools_modal.status_text = format!("Hata: {e}"),
                    }
                }
                BgResult::SingleTypesetDone(res, cr) => {
                    self.single_tools_modal.busy = false;
                    if let Some(c) = cr {
                        self.credits = Some(c);
                    }
                    match res {
                        Ok(path) => {
                            self.single_tools_modal.status_text =
                                format!("Typeset kaydedildi: {}", path.display());
                            self.single_tools_modal.last_saved_output = Some(path);
                        }
                        Err(e) => self.single_tools_modal.status_text = format!("Hata: {e}"),
                    }
                }
            }
        }

        // Poll self-update progress
        let mut update_finished = false;
        let mut update_events = Vec::new();
        if let Some(ref rx) = self.update_rx {
            while let Ok(ev) = rx.try_recv() {
                update_events.push(ev);
            }
        }
        for ev in update_events {
            match ev {
                SelfUpdateProgress::Downloading { downloaded, total } => {
                    self.update_progress = Some((downloaded, total));
                    let dl_mb = downloaded as f64 / 1_048_576.0;
                    let text = match total {
                        Some(t) if t > 0 => {
                            let pct = (downloaded as f64 / t as f64) * 100.0;
                            format!(
                                "Güncelleme indiriliyor: {:.1}/{:.1} MB ({:.0}%)",
                                dl_mb,
                                t as f64 / 1_048_576.0,
                                pct
                            )
                        }
                        _ => format!("Güncelleme indiriliyor: {:.1} MB", dl_mb),
                    };
                    self.status_line = text.clone();
                    self.settings_modal.update_status = Some(text);
                }
                SelfUpdateProgress::Installing => {
                    self.update_installing = true;
                    let text = "Güncelleme doğrulanıyor ve kuruluyor...".to_string();
                    self.status_line = text.clone();
                    self.settings_modal.update_status = Some(text);
                }
                SelfUpdateProgress::DoneRestarting => {
                    update_finished = true;
                    self.pending_restart_close = true;
                    self.push_log(
                        LogLevel::Info,
                        "Güncelleme tamamlandı; yeni sürüm başlatıldı, bu pencere kapanıyor.",
                    );
                }
                SelfUpdateProgress::Failed(err) => {
                    update_finished = true;
                    self.update_progress = None;
                    self.update_installing = false;
                    self.settings_modal.update_busy = false;
                    self.settings_modal.update_status = Some(format!("Güncelleme hatası: {err}"));
                    self.status_line = "Güncelleme başarısız".into();
                    self.push_log(LogLevel::Error, format!("Otomatik güncelleme hatası: {err}"));
                    self.show_toast(format!("Güncelleme hatası: {err}"), LogLevel::Error, None);
                }
            }
        }
        if update_finished {
            self.update_rx = None;
        }

        if let Some(ref t) = self.toast
            && !t.sticky
            && t.created.elapsed() > Duration::from_secs(7)
        {
            self.toast = None;
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        if self.control.is_running() {
            return;
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(first) = dropped.into_iter().next() {
            let folder = if first.is_dir() {
                first
            } else {
                first.parent().map(|p| p.to_path_buf()).unwrap_or(first)
            };
            if folder.is_dir() {
                self.set_source_folder(folder, true);
            }
        }
    }

    fn draw_top_bar(&mut self, ctx: &egui::Context, p: Palette) {
        egui::TopBottomPanel::top("top_header")
            .frame(
                egui::Frame::NONE
                    .fill(p.bg_surface)
                    .inner_margin(egui::Margin::symmetric(16, 10))
                    .stroke(egui::Stroke::new(1.0_f32, p.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // Brand badge
                    egui::Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(
                            p.accent.r(),
                            p.accent.g(),
                            p.accent.b(),
                            30,
                        ))
                        .corner_radius(6)
                        .inner_margin(egui::Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("TB")
                                    .strong()
                                    .size(13.0)
                                    .color(p.accent),
                            );
                        });
                    ui.label(
                        RichText::new("ToriiBatch")
                            .size(18.0)
                            .strong()
                            .color(p.text_primary),
                    );
                    ui.label(RichText::new("Rust").small().color(p.text_secondary));

                    ui.add_space(16.0);

                    let running = self.control.is_running();
                    ui.menu_button("Dosya", |ui| {
                        if ui
                            .add_enabled(!running, egui::Button::new("Kaynak Klasör Seç..."))
                            .clicked()
                        {
                            ui.close_menu();
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                self.set_source_folder(dir, true);
                            }
                        }
                        if ui
                            .add_enabled(!running, egui::Button::new("Çıktı Klasörü Seç..."))
                            .clicked()
                        {
                            ui.close_menu();
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                self.output_folder = Some(dir.clone());
                                self.settings.output_folder = dir.to_string_lossy().to_string();
                                let _ = self.settings.save();
                            }
                        }
                        ui.separator();
                        if ui.button("Sistem Tepsisine Küçült").clicked() {
                            ui.close_menu();
                            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                            self.tray.notify(
                                "ToriiBatch",
                                "Uygulama sistem tepsisinde çalışmaya devam ediyor.",
                                false,
                            );
                        }
                        if ui.button("Çıkış").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });

                    ui.menu_button("Araçlar", |ui| {
                        if ui
                            .button("Tek Sayfa Araçları (Önizleme / OCR / Colorize / Inpaint / Typeset)")
                            .clicked()
                        {
                            self.single_tools_modal.colorize_model =
                                self.settings.colorize_model.clone();
                            self.single_tools_modal.open = true;
                            ui.close_menu();
                        }
                        if ui.button("Hesap, Kullanım ve Kredi Paylaşımı").clicked() {
                            self.account_modal.open = true;
                            ui.close_menu();
                        }
                        if ui.button("Çeviri Geçmişi").clicked() {
                            self.history_modal.open_and_reload(&self.history);
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("Kataloğu Şimdi Senkronize Et").clicked() {
                            self.trigger_catalog_sync();
                            self.show_toast("Katalog güncelleniyor...", LogLevel::Info, None);
                            ui.close_menu();
                        }
                        if ui.button("toriitranslate.com/api Aç").clicked() {
                            let _ = open::that("https://toriitranslate.com/api");
                            ui.close_menu();
                        }
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Ayarlar").clicked() {
                            self.settings_modal.open_with(&self.settings);
                        }

                        let theme_lbl = if self.settings.theme == "light" {
                            "Koyu Tema"
                        } else {
                            "Açık Tema"
                        };
                        if ui.button(theme_lbl).clicked() {
                            self.settings.theme = if self.settings.theme == "light" {
                                "dark".into()
                            } else {
                                "light".into()
                            };
                            let _ = self.settings.save();
                            apply_theme(ctx, &self.settings.theme);
                        }

                        let cr_text = match self.credits {
                            Some(c) => format!("Kredi: {c:.2}"),
                            None => "Kredi: —".to_string(),
                        };
                        if ui
                            .button(RichText::new(cr_text).color(p.accent).strong())
                            .on_hover_text("Kredi bakiyesini yenile")
                            .clicked()
                        {
                            self.trigger_refresh_credits(false, self.settings.clone());
                        }
                    });
                });
            });
    }

    fn draw_footer(&mut self, ctx: &egui::Context, p: Palette) {
        egui::TopBottomPanel::bottom("bottom_footer")
            .frame(
                egui::Frame::NONE
                    .fill(p.bg_surface)
                    .inner_margin(egui::Margin::symmetric(16, 10))
                    .stroke(egui::Stroke::new(1.0_f32, p.border)),
            )
            .show(ctx, |ui| {
                if let Some((dl, total)) = self.update_progress {
                    egui::Frame::NONE
                        .fill(p.bg_elevated)
                        .stroke(egui::Stroke::new(1.0_f32, p.accent))
                        .corner_radius(7)
                        .inner_margin(egui::Margin::symmetric(12, 7))
                        .show(ui, |ui| {
                            let frac = match total {
                                Some(t) if t > 0 => (dl as f32 / t as f32).clamp(0.0, 1.0),
                                _ => 0.0,
                            };
                            let label = if self.update_installing {
                                "Güncelleme doğrulanıyor ve kuruluyor...".to_string()
                            } else if let Some(t) = total
                                && t > 0
                            {
                                format!(
                                    "Güncelleme indiriliyor: {:.1} / {:.1} MB ({:.0}%)",
                                    dl as f64 / 1_048_576.0,
                                    t as f64 / 1_048_576.0,
                                    frac * 100.0
                                )
                            } else {
                                format!("Güncelleme indiriliyor: {:.1} MB", dl as f64 / 1_048_576.0)
                            };
                            ui.label(RichText::new(label).color(p.text_primary));
                            ui.add(
                                ProgressBar::new(frac)
                                    .fill(p.accent)
                                    .desired_height(8.0),
                            );
                        });
                    ui.add_space(6.0);
                }

                if let Some(toast) = self.toast.clone() {
                    let accent = match toast.kind {
                        LogLevel::Info => p.success,
                        LogLevel::Warn => p.warning,
                        LogLevel::Error => p.error,
                    };
                    egui::Frame::NONE
                        .fill(p.bg_elevated)
                        .stroke(egui::Stroke::new(1.0_f32, accent))
                        .corner_radius(7)
                        .inner_margin(egui::Margin::symmetric(12, 7))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&toast.text).color(p.text_primary));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("✕").clicked() {
                                        self.toast = None;
                                    }
                                    if let Some(dir) = toast.action_open_dir
                                        && ui.small_button("Klasörü Aç").clicked()
                                    {
                                        let _ = open::that(&dir);
                                    }
                                    if let Some(url) = toast.action_open_url
                                        && ui.small_button("Release Sayfası").clicked()
                                    {
                                        let _ = open::that(&url);
                                    }
                                    if toast.action_install_update {
                                        let btn = egui::Button::new(
                                            RichText::new("Şimdi Güncelle")
                                                .color(p.accent_text)
                                                .strong(),
                                        )
                                        .fill(p.accent)
                                        .small();
                                        if ui.add(btn).clicked() {
                                            self.start_self_update();
                                        }
                                    }
                                });
                            });
                        });
                    ui.add_space(6.0);
                }

                let running = self.control.is_running();
                let paused = self.control.is_paused();

                ui.horizontal(|ui| {
                    ui.label(RichText::new(&self.status_line).color(p.text_secondary));
                    if !self.job_queue.is_empty() {
                        ui.label(
                            RichText::new(format!("  •  Kuyruk: {} iş", self.job_queue.len()))
                                .color(p.accent),
                        );
                    }
                    let sel_pages = self.selected_page_count();
                    if sel_pages > 0 && !running {
                        let per_page = self.settings.estimated_cost_per_page();
                        let est = self.estimated_batch_credits(sel_pages);
                        let insufficient = self.credits.is_some_and(|bal| bal + 0.01 < est);
                        let col = if insufficient { p.warning } else { p.text_secondary };
                        let tag = if insufficient {
                            format!("  •  Tahmini: ~{est:.1} kredi (Yetersiz bakiye!)")
                        } else {
                            format!("  •  Tahmini: ~{est:.1} kredi ({per_page:.1}/syf)")
                        };
                        ui.label(RichText::new(tag).color(col));
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let cancel_btn = egui::Button::new(
                            RichText::new("İptal Et").color(if running {
                                p.error
                            } else {
                                p.text_secondary
                            }),
                        )
                        .min_size([92.0, 34.0].into());
                        if ui.add_enabled(running, cancel_btn).clicked() {
                            self.control.request_cancel();
                            self.status_line = "İptal ediliyor...".into();
                        }

                        let pause_lbl = if paused { "Devam Et" } else { "Duraklat" };
                        if ui
                            .add_enabled(
                                running,
                                egui::Button::new(pause_lbl).min_size([96.0, 34.0].into()),
                            )
                            .clicked()
                        {
                            if paused {
                                self.control.request_resume();
                                self.status_line = "Çevriliyor...".into();
                            } else {
                                self.control.request_pause();
                                self.status_line = "Duraklatıldı".into();
                            }
                        }

                        let start_btn = egui::Button::new(
                            RichText::new("Çeviriyi Başlat")
                                .color(if running {
                                    p.text_secondary
                                } else {
                                    p.accent_text
                                })
                                .strong(),
                        )
                        .fill(if running { p.bg_elevated } else { p.accent })
                        .min_size([140.0, 34.0].into());
                        if ui.add_enabled(!running, start_btn).clicked() {
                            self.start_translation(false);
                        }

                        if !running && !self.failed_page_paths.is_empty() {
                            let failed_cnt: usize =
                                self.failed_page_paths.values().map(|v| v.len()).sum();
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!(
                                            "Hatalıları Yeniden Dene ({failed_cnt})"
                                        ))
                                        .color(p.warning),
                                    )
                                    .min_size([180.0, 34.0].into()),
                                )
                                .clicked()
                            {
                                self.start_translation(true);
                            }
                        }
                    });
                });
            });
    }

    fn draw_left_panel(&mut self, ctx: &egui::Context, p: Palette) {
        let is_hovering_file =
            !self.control.is_running() && ctx.input(|i| !i.raw.hovered_files.is_empty());

        egui::SidePanel::left("left_chapters_panel")
            .resizable(true)
            .default_width(360.0)
            .min_width(290.0)
            .frame(
                egui::Frame::NONE
                    .fill(p.bg_surface)
                    .inner_margin(egui::Margin::same(14))
                    .stroke(egui::Stroke::new(1.0_f32, p.border)),
            )
            .show(ctx, |ui| {
                ui.label(RichText::new("Kaynak Klasör").strong().color(p.text_secondary));
                ui.add_space(4.0);

                let drop_stroke = if is_hovering_file {
                    egui::Stroke::new(2.0_f32, p.accent)
                } else {
                    egui::Stroke::new(1.0_f32, p.border)
                };
                let drop_frame = egui::Frame::NONE
                    .fill(p.bg_elevated)
                    .stroke(drop_stroke)
                    .corner_radius(8)
                    .inner_margin(egui::Margin::same(12));
                drop_frame.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        if is_hovering_file {
                            ui.label(
                                RichText::new("Klasörü buraya bırakın")
                                    .strong()
                                    .color(p.accent),
                            );
                        } else if let Some(ref src) = self.source_folder {
                            let name = src
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("Klasör");
                            ui.label(RichText::new(name).strong().color(p.success));
                            let full = src.to_string_lossy().to_string();
                            ui.add(
                                egui::Label::new(RichText::new(&full).small().color(p.accent))
                                    .truncate(),
                            )
                            .on_hover_text(full);
                        } else {
                            ui.label(
                                RichText::new("Manga/webtoon klasörünü buraya sürükleyin")
                                    .color(p.text_primary),
                            );
                            ui.label(
                                RichText::new("veya aşağıdan klasör seçin")
                                    .small()
                                    .color(p.text_secondary),
                            );
                        }
                        ui.add_space(8.0);
                        let running = self.control.is_running();
                        ui.columns(2, |cols| {
                            let w0 = cols[0].available_width();
                            if cols[0]
                                .add_enabled(
                                    !running,
                                    egui::Button::new("Klasör Seç...").min_size([w0, 28.0].into()),
                                )
                                .clicked()
                                && let Some(dir) = rfd::FileDialog::new().pick_folder()
                            {
                                self.set_source_folder(dir, true);
                            }
                            let w1 = cols[1].available_width();
                            if cols[1]
                                .add(egui::Button::new("Kuyruğa Ekle").min_size([w1, 28.0].into()))
                                .on_hover_text(
                                    "Mevcut işi bozmadan başka bir manga klasörünü sıraya ekler",
                                )
                                .clicked()
                                && let Some(dir) = rfd::FileDialog::new().pick_folder()
                            {
                                let out = Self::default_output_for(&dir);
                                self.job_queue.push_back((dir.clone(), out));
                                self.push_log(
                                    LogLevel::Info,
                                    format!("Kuyruğa eklendi: {}", dir.display()),
                                );
                            }
                        });
                    });
                });

                ui.add_space(10.0);
                ui.label(RichText::new("Çıktı Klasörü").strong().color(p.text_secondary));
                let out_str = self
                    .output_folder
                    .as_ref()
                    .map(|o| o.to_string_lossy().to_string())
                    .unwrap_or_else(|| "—".into());
                ui.add(
                    egui::Label::new(RichText::new(&out_str).small().color(p.accent)).truncate(),
                )
                .on_hover_text(&out_str);

                ui.horizontal(|ui| {
                    let running = self.control.is_running();
                    if ui
                        .add_enabled(!running, egui::Button::new("Değiştir").small())
                        .clicked()
                        && let Some(dir) = rfd::FileDialog::new().pick_folder()
                    {
                        self.output_folder = Some(dir.clone());
                        self.settings.output_folder = dir.to_string_lossy().to_string();
                        let _ = self.settings.save();
                    }
                    if let Some(ref out) = self.output_folder
                        && out.exists()
                        && ui.small_button("Klasörü Aç").clicked()
                    {
                        let _ = open::that(out);
                    }
                });

                ui.add_space(10.0);
                ui.separator();

                let selected_cnt = self.chapters.iter().filter(|c| c.selected).count();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Bölümler ({}/{})",
                            selected_cnt,
                            self.chapters.len()
                        ))
                        .strong()
                        .color(p.text_primary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let running = self.control.is_running();
                        if ui
                            .add_enabled(!running, egui::Button::new("Tümünü Kaldır").small())
                            .clicked()
                        {
                            for ch in &mut self.chapters {
                                ch.selected = false;
                            }
                        }
                        if ui
                            .add_enabled(!running, egui::Button::new("Tümünü Seç").small())
                            .clicked()
                        {
                            for ch in &mut self.chapters {
                                ch.selected = true;
                            }
                        }
                    });
                });

                ui.add(
                    TextEdit::singleline(&mut self.chapter_filter)
                        .desired_width(f32::INFINITY)
                        .hint_text("Bölüm ara..."),
                );

                ui.add_space(4.0);

                let filter_low = self.chapter_filter.trim().to_ascii_lowercase();
                let list_h = (ui.available_height() - 44.0).max(80.0);
                let running = self.control.is_running();
                ScrollArea::vertical()
                    .max_height(list_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.chapters.is_empty() {
                            ui.add_space(28.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new("Henüz bölüm taranmadı.")
                                        .color(p.text_secondary),
                                );
                            });
                        } else {
                            for ch in &mut self.chapters {
                                if !filter_low.is_empty()
                                    && !ch.name.to_ascii_lowercase().contains(&filter_low)
                                {
                                    continue;
                                }
                                let status_col = match ch.status {
                                    ChapterStatus::Pending => p.text_secondary,
                                    ChapterStatus::InProgress => p.accent,
                                    ChapterStatus::Done => p.success,
                                    ChapterStatus::Error => p.error,
                                    ChapterStatus::Skipped => p.info,
                                };
                                egui::Frame::NONE
                                    .fill(p.bg_elevated)
                                    .stroke(egui::Stroke::new(1.0_f32, p.border))
                                    .corner_radius(7)
                                    .inner_margin(egui::Margin::symmetric(9, 7))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.add_enabled(
                                                !running,
                                                egui::Checkbox::without_text(&mut ch.selected),
                                            );
                                            let max_name_w = (ui.available_width() - 132.0).max(60.0);
                                            ui.allocate_ui_with_layout(
                                                egui::vec2(max_name_w, 20.0),
                                                Layout::left_to_right(Align::Center),
                                                |ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(&ch.name)
                                                                .strong()
                                                                .color(p.text_primary),
                                                        )
                                                        .truncate(),
                                                    )
                                                    .on_hover_text(&ch.name);
                                                },
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{} syf",
                                                            ch.page_count
                                                        ))
                                                        .small()
                                                        .color(p.text_secondary),
                                                    );
                                                    egui::Frame::NONE
                                                        .fill(Color32::from_rgba_unmultiplied(
                                                            status_col.r(),
                                                            status_col.g(),
                                                            status_col.b(),
                                                            28,
                                                        ))
                                                        .corner_radius(4)
                                                        .inner_margin(egui::Margin::symmetric(6, 1))
                                                        .show(ui, |ui| {
                                                            ui.label(
                                                                RichText::new(ch.status.label_tr())
                                                                    .small()
                                                                    .color(status_col),
                                                            );
                                                        });
                                                },
                                            );
                                        });
                                        if ch.progress > 0.0
                                            && ch.status == ChapterStatus::InProgress
                                        {
                                            ui.add_space(3.0);
                                            ui.add(
                                                ProgressBar::new(ch.progress)
                                                    .desired_height(4.0)
                                                    .fill(p.accent),
                                            );
                                        }
                                    });
                                ui.add_space(4.0);
                            }
                        }
                    });

                ui.add_space(6.0);
                if ui
                    .add_enabled(
                        !running,
                        egui::Button::new("Taramayı Yenile")
                            .min_size([ui.available_width(), 32.0].into()),
                    )
                    .clicked()
                {
                    self.rescan_chapters();
                }
            });
    }

    fn draw_right_panel(&mut self, ctx: &egui::Context, p: Palette) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(p.bg_base)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                let display_total_pages = if self.control.is_running() || self.done_pages > 0 {
                    self.total_pages
                } else {
                    self.chapters
                        .iter()
                        .filter(|c| c.selected)
                        .map(|c| c.page_count)
                        .sum()
                };
                ui.columns(3, |cols| {
                    stat_card(
                        &mut cols[0],
                        "Toplam Sayfa",
                        &display_total_pages.to_string(),
                        p.text_primary,
                        p,
                    );
                    stat_card(
                        &mut cols[1],
                        "Tamamlandı",
                        &self.successful_pages.to_string(),
                        p.success,
                        p,
                    );
                    stat_card(
                        &mut cols[2],
                        "Hatalı",
                        &self.failed_pages.to_string(),
                        if self.failed_pages > 0 {
                            p.error
                        } else {
                            p.text_secondary
                        },
                        p,
                    );
                });

                ui.add_space(12.0);

                let progress = if self.total_pages > 0 {
                    (self.done_pages as f32 / self.total_pages as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let eta_suffix = match self.eta_secs {
                    Some(sec) if sec > 0.5 => format!("  —  Tahmini Kalan: {}", fmt_duration(sec)),
                    _ => String::new(),
                };
                ui.label(
                    RichText::new(format!(
                        "Genel İlerleme: {}/{} sayfa — Bölüm {}/{}{}",
                        self.done_pages,
                        self.total_pages,
                        self.done_chapters,
                        self.total_chapters,
                        eta_suffix
                    ))
                    .color(p.text_secondary),
                );
                ui.add(
                    ProgressBar::new(progress)
                        .show_percentage()
                        .fill(p.accent)
                        .desired_height(16.0),
                );

                ui.add_space(12.0);

                ui.horizontal(|ui| {
                    ui.label(RichText::new("Canlı Log").strong().color(p.text_primary));
                    ui.add(
                        TextEdit::singleline(&mut self.log_filter)
                            .desired_width(190.0)
                            .hint_text("Log filtrele..."),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Temizle").clicked() {
                            self.logs.clear();
                        }
                        if ui.small_button("Dışa Aktar").clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .set_file_name("toriibatch_log.txt")
                                .save_file()
                        {
                            let mut out = String::new();
                            for entry in &self.logs {
                                let lvl = match entry.level {
                                    LogLevel::Info => "INFO",
                                    LogLevel::Warn => "WARN",
                                    LogLevel::Error => "ERROR",
                                };
                                out.push_str(&format!(
                                    "{} [{}] {}\n",
                                    entry.timestamp, lvl, entry.message
                                ));
                            }
                            if std::fs::write(&path, out).is_ok() {
                                self.show_toast(
                                    format!("Log dışa aktarıldı: {}", path.display()),
                                    LogLevel::Info,
                                    None,
                                );
                            }
                        }
                    });
                });

                let log_h = (ui.available_height() - 56.0).max(80.0);
                let log_filter_low = self.log_filter.trim().to_ascii_lowercase();
                egui::Frame::NONE
                    .fill(p.bg_surface)
                    .stroke(egui::Stroke::new(1.0_f32, p.border))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ScrollArea::vertical()
                            .max_height(log_h)
                            .stick_to_bottom(true)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for entry in &self.logs {
                                    if !log_filter_low.is_empty()
                                        && !entry
                                            .message
                                            .to_ascii_lowercase()
                                            .contains(&log_filter_low)
                                    {
                                        continue;
                                    }
                                    let (lvl_txt, lvl_col) = match entry.level {
                                        LogLevel::Info => ("INFO ", p.accent),
                                        LogLevel::Warn => ("UYARI", p.warning),
                                        LogLevel::Error => ("HATA ", p.error),
                                    };
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(&entry.timestamp)
                                                .monospace()
                                                .small()
                                                .color(p.text_secondary),
                                        );
                                        ui.label(
                                            RichText::new(lvl_txt)
                                                .monospace()
                                                .small()
                                                .strong()
                                                .color(lvl_col),
                                        );
                                        ui.label(
                                            RichText::new(&entry.message)
                                                .monospace()
                                                .small()
                                                .color(p.text_primary),
                                        );
                                    });
                                }
                            });
                    });

                ui.add_space(10.0);

                egui::Frame::NONE
                    .fill(p.bg_surface)
                    .stroke(egui::Stroke::new(1.0_f32, p.border))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            kv_badge(ui, "Dil:", &self.settings.target_lang, p);
                            kv_badge(ui, "Model:", &self.settings.translator, p);
                            kv_badge(ui, "Font:", &self.settings.font, p);
                            kv_badge(
                                ui,
                                "Format:",
                                &self.settings.output_image_format.to_uppercase(),
                                p,
                            );
                            if self.settings.byok_provider != "none" {
                                kv_badge(ui, "BYOK:", &self.settings.byok_provider, p);
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("Ayarları Düzenle").clicked() {
                                    self.settings_modal.open_with(&self.settings);
                                }
                            });
                        });
                    });
            });
    }

    fn handle_modals(&mut self, ctx: &egui::Context, p: Palette) {
        if let Some(act) = self.settings_modal.show(ctx, p) {
            match act {
                SettingsAction::Save(mut new_s) => {
                    new_s.reconcile_catalog();
                    let theme_changed = new_s.theme != self.settings.theme;
                    self.settings = *new_s;
                    self.single_tools_modal.colorize_model = self.settings.colorize_model.clone();

                    // Sync output_folder from Settings
                    let out_trimmed = self.settings.output_folder.trim();
                    if !out_trimmed.is_empty() {
                        self.output_folder = Some(PathBuf::from(out_trimmed));
                    } else if let Some(ref src) = self.source_folder {
                        self.output_folder = Some(Self::default_output_for(src));
                    }

                    if let Err(e) = self.settings.save() {
                        self.show_toast(
                            format!("Ayarlar kaydedilemedi: {e}"),
                            LogLevel::Error,
                            None,
                        );
                    } else {
                        self.show_toast("Ayarlar kaydedildi.", LogLevel::Info, None);
                    }
                    if theme_changed {
                        apply_theme(ctx, &self.settings.theme);
                    }
                    if !self.settings.api_key.trim().is_empty() {
                        self.trigger_refresh_credits(false, self.settings.clone());
                    }
                }
                SettingsAction::ResetDefaults => match AppSettings::reset_to_defaults() {
                    Ok(def) => {
                        self.settings = def.clone();
                        self.settings_modal.open_with(&def);
                        apply_theme(ctx, &self.settings.theme);
                        self.show_toast(
                            "Ayarlar varsayılanlara sıfırlandı.",
                            LogLevel::Info,
                            None,
                        );
                    }
                    Err(e) => {
                        self.show_toast(format!("Sıfırlama hatası: {e}"), LogLevel::Error, None);
                    }
                },
                SettingsAction::CheckCredits(draft) => {
                    self.trigger_refresh_credits(true, *draft);
                }
                SettingsAction::SyncCatalogNow => {
                    self.trigger_catalog_sync();
                }
                SettingsAction::CheckUpdatesNow => {
                    self.trigger_update_check(true);
                }
                SettingsAction::InstallUpdateNow => {
                    self.start_self_update();
                }
            }
        }

        self.history_modal.show(ctx, &self.history, p);

        if let Some(act) = self.account_modal.show(ctx, p) {
            let client = ToriiApiClient::from_settings(&self.settings);
            let tx = self.bg_tx.clone();
            match act {
                AccountAction::FetchUsage {
                    days,
                    scope,
                    key_id,
                    by_key,
                } => {
                    self.rt.spawn(async move {
                        let res = client
                            .get_usage(days, &scope, key_id.as_deref(), by_key)
                            .await;
                        let out = if res.success {
                            Ok(serde_json::to_string_pretty(&res.data).unwrap_or_default())
                        } else {
                            Err(res.error.unwrap_or_else(|| "Kullanım alınamadı.".into()))
                        };
                        let _ = tx.send(BgResult::UsageFetched(out));
                    });
                }
                AccountAction::FetchKeys => {
                    self.rt.spawn(async move {
                        let res = client.get_keys().await;
                        let out = if res.success {
                            Ok(serde_json::to_string_pretty(&res.data).unwrap_or_default())
                        } else {
                            Err(res.error.unwrap_or_else(|| "Anahtarlar alınamadı.".into()))
                        };
                        let _ = tx.send(BgResult::KeysFetched(out));
                    });
                }
                AccountAction::ShareCredits { email, amount } => {
                    self.rt.spawn(async move {
                        let res = client.share_credits(&email, amount).await;
                        let out = if res.success {
                            Ok(format!(
                                "Başarılı: {email} hesabına {amount} kredi aktarıldı."
                            ))
                        } else {
                            Err(res.error.unwrap_or_else(|| "Aktarım başarısız.".into()))
                        };
                        let _ = tx.send(BgResult::ShareFinished(out));
                    });
                }
            }
        }

        let out_ext = self.settings.output_image_format.clone();
        if let Some(act) = self.single_tools_modal.show(ctx, &out_ext, p) {
            let client = ToriiApiClient::from_settings(&self.settings);
            let tx = self.bg_tx.clone();
            match act {
                SingleToolAction::TranslatePreview { image, output } => {
                    let s = self.settings.clone();
                    self.rt.spawn(async move {
                        let params = TranslateParams {
                            target_lang: s.target_lang,
                            translator: s.translator,
                            font: s.font,
                            text_align: s.text_align,
                            stroke_disabled: s.stroke_disabled,
                            min_font_size: s.min_font_size,
                            bubbles_only: s.bubbles_only,
                            custom_prompt: s.custom_prompt,
                            glossary: s.glossary,
                            context: Some("None".into()),
                            use_context: false,
                            reasoning_effort: Some(s.reasoning_effort),
                            source_langs_whitelist: s.source_langs_whitelist,
                        };
                        let res = client.translate_image(&image, &params).await;
                        let cr = res.credits_remaining;
                        let outcome = if res.success {
                            match res.image_b64 {
                                Some(b64) => write_base64_image(&b64, &output).map(|()| output),
                                None => Err("API yanıtında görsel yok.".into()),
                            }
                        } else {
                            Err(res.error.unwrap_or_else(|| "Çeviri başarısız.".into()))
                        };
                        let _ = tx.send(BgResult::SingleTranslateDone(outcome, cr));
                    });
                }
                SingleToolAction::TranslateText { texts } => {
                    let s = self.settings.clone();
                    self.rt.spawn(async move {
                        let params = TranslateParams {
                            target_lang: s.target_lang,
                            translator: s.translator,
                            font: s.font,
                            text_align: s.text_align,
                            stroke_disabled: s.stroke_disabled,
                            min_font_size: s.min_font_size,
                            bubbles_only: s.bubbles_only,
                            custom_prompt: s.custom_prompt,
                            glossary: s.glossary,
                            context: Some("None".into()),
                            use_context: false,
                            reasoning_effort: Some(s.reasoning_effort),
                            source_langs_whitelist: s.source_langs_whitelist,
                        };
                        let res = client.translate_texts(&texts, &params).await;
                        let cr = res.credits_remaining;
                        let outcome = if res.success {
                            if let Some(arr) = res.text.as_array() {
                                let lines: Vec<String> = arr
                                    .iter()
                                    .map(|v| {
                                        v.as_str()
                                            .map(|s| s.to_string())
                                            .unwrap_or_else(|| v.to_string())
                                    })
                                    .collect();
                                Ok(lines.join("\n"))
                            } else {
                                Ok(serde_json::to_string_pretty(&res.text).unwrap_or_default())
                            }
                        } else {
                            Err(res.error.unwrap_or_else(|| "Metin çevirisi başarısız.".into()))
                        };
                        let _ = tx.send(BgResult::SingleTextTranslateDone(outcome, cr));
                    });
                }
                SingleToolAction::Ocr { image } => {
                    self.rt.spawn(async move {
                        let res = client.ocr_image(&image).await;
                        let cr = res.credits_remaining;
                        let outcome = if res.success {
                            Ok(serde_json::to_string_pretty(&res.text).unwrap_or_default())
                        } else {
                            Err(res.error.unwrap_or_else(|| "OCR başarısız.".into()))
                        };
                        let _ = tx.send(BgResult::SingleOcrDone(outcome, cr));
                    });
                }
                SingleToolAction::Colorize {
                    image,
                    output,
                    model,
                    prompt,
                    byok_key,
                } => {
                    self.rt.spawn(async move {
                        let res = client
                            .colorize_image(
                                &image,
                                &model,
                                if prompt.trim().is_empty() {
                                    None
                                } else {
                                    Some(prompt.as_str())
                                },
                                if byok_key.trim().is_empty() {
                                    None
                                } else {
                                    Some(byok_key.as_str())
                                },
                            )
                            .await;
                        let cr = res.credits_remaining;
                        let outcome = if res.success {
                            match res.image_b64 {
                                Some(b64) => write_base64_image(&b64, &output).map(|()| output),
                                None => Err("API yanıtında görsel yok.".into()),
                            }
                        } else {
                            Err(res.error.unwrap_or_else(|| "Colorize başarısız.".into()))
                        };
                        let _ = tx.send(BgResult::SingleColorizeDone(outcome, cr));
                    });
                }
                SingleToolAction::Inpaint {
                    image,
                    mask,
                    output,
                } => {
                    self.rt.spawn(async move {
                        let res = client.inpaint_image(&image, &mask).await;
                        let cr = res.credits_remaining;
                        let outcome = if res.success {
                            match res.image_b64 {
                                Some(b64) => write_base64_image(&b64, &output).map(|()| output),
                                None => Err("API yanıtında görsel yok.".into()),
                            }
                        } else {
                            Err(res.error.unwrap_or_else(|| "Inpaint başarısız.".into()))
                        };
                        let _ = tx.send(BgResult::SingleInpaintDone(outcome, cr));
                    });
                }
                SingleToolAction::Typeset {
                    image,
                    boxes_json,
                    output,
                } => {
                    let s = self.settings.clone();
                    self.rt.spawn(async move {
                        let parsed: Result<Vec<serde_json::Value>, _> =
                            serde_json::from_str(&boxes_json);
                        let (outcome, cr) = match parsed {
                            Ok(boxes) => {
                                let res = client
                                    .typeset_image(
                                        &image,
                                        &boxes,
                                        &s.font,
                                        s.min_font_size,
                                        s.stroke_disabled,
                                    )
                                    .await;
                                let cr = res.credits_remaining;
                                let out = if res.success {
                                    match res.image_b64 {
                                        Some(b64) => {
                                            write_base64_image(&b64, &output).map(|()| output)
                                        }
                                        None => Err("API yanıtında görsel yok.".into()),
                                    }
                                } else {
                                    Err(res.error.unwrap_or_else(|| "Typeset başarısız.".into()))
                                };
                                (out, cr)
                            }
                            Err(e) => (Err(format!("JSON hatası: {e}")), None),
                        };
                        let _ = tx.send(BgResult::SingleTypesetDone(outcome, cr));
                    });
                }
            }
        }
    }
}

impl eframe::App for ToriiBatchApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.ui_initialized {
            install_fonts(ctx);
            apply_theme(ctx, &self.settings.theme);
            self.ui_initialized = true;
        }

        self.poll_events();
        if self.pending_restart_close {
            self.pending_restart_close = false;
            self.tray.shutdown();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        while let Ok(cmd) = self.tray_rx.try_recv() {
            match cmd {
                TrayCommand::ShowWindow => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayCommand::Quit => {
                    if self.control.is_running() {
                        self.control.request_cancel();
                    }
                    self.tray.shutdown();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        self.handle_dropped_files(ctx);

        let p = palette_for(&self.settings.theme);
        self.draw_top_bar(ctx, p);
        self.draw_footer(ctx, p);
        self.draw_left_panel(ctx, p);
        self.draw_right_panel(ctx, p);
        self.handle_modals(ctx, p);

        // Poll tray & updater events even when idle
        ctx.request_repaint_after(Duration::from_millis(if self.control.is_running()
            || self.update_rx.is_some()
            || self.account_modal.busy
            || self.single_tools_modal.busy
            || self.toast.is_some()
        {
            100
        } else {
            350
        }));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.control.is_running() {
            self.control.request_cancel();
        }
        self.tray.shutdown();
    }
}

fn stat_card(ui: &mut Ui, label: &str, value: &str, val_color: Color32, p: Palette) {
    egui::Frame::NONE
        .fill(p.bg_surface)
        .stroke(egui::Stroke::new(1.0_f32, p.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(value).size(24.0).strong().color(val_color));
                ui.label(RichText::new(label).small().color(p.text_secondary));
            });
        });
}

fn kv_badge(ui: &mut Ui, key: &str, val: &str, p: Palette) {
    ui.label(RichText::new(key).small().color(p.text_secondary));
    ui.label(RichText::new(val).small().strong().color(p.accent));
    ui.add_space(6.0);
}

fn now_unix() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}
