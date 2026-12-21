// language: Rust, file: src/ui/tools_modals.rs, target: Windows, Cargo
use crate::core::api_client::{COLORIZE_MODELS, MAX_COLORIZE_PROMPT_CHARS, USAGE_SCOPES};
use crate::core::history::{HistoryManager, HistoryTotals, SessionRecord};
use crate::ui::icon::load_app_icon;
use crate::ui::theme::Palette;
use chrono::{DateTime, Local};
use egui::{Align, ComboBox, Layout, RichText, ScrollArea, TextEdit, Ui};
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// History Native Window
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct HistoryModalState {
    pub open: bool,
    pub totals: HistoryTotals,
    pub sessions: Vec<SessionRecord>,
    pub confirm_clear: bool,
}

impl HistoryModalState {
    pub fn open_and_reload(&mut self, history: &HistoryManager) {
        self.totals = history.get_totals();
        self.sessions = history.get_sessions(200);
        self.confirm_clear = false;
        self.open = true;
    }

    pub fn show(&mut self, ctx: &egui::Context, history: &HistoryManager, p: Palette) {
        if !self.open {
            return;
        }
        let mut vb = egui::ViewportBuilder::default()
            .with_title("Çeviri Geçmişi — ToriiBatch")
            .with_inner_size([920.0, 560.0])
            .with_min_inner_size([640.0, 400.0]);
        if let Some(icon) = load_app_icon() {
            vb = vb.with_icon(icon);
        }
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("toriibatch_history_viewport"),
            vb,
            |vctx, _class| {
                if vctx.input(|i| i.viewport().close_requested()) {
                    self.open = false;
                    return;
                }

                egui::TopBottomPanel::bottom("history_vp_footer")
                    .frame(
                        egui::Frame::NONE
                            .fill(p.bg_surface)
                            .inner_margin(egui::Margin::symmetric(18, 12))
                            .stroke(egui::Stroke::new(1.0_f32, p.border)),
                    )
                    .show(vctx, |ui| {
                        ui.horizontal(|ui| {
                            if self.confirm_clear {
                                ui.label(
                                    RichText::new("Tüm geçmiş silinecek, emin misiniz?")
                                        .color(p.warning),
                                );
                                if ui.button("Evet, Sil").clicked() {
                                    history.clear();
                                    self.open_and_reload(history);
                                }
                                if ui.button("Vazgeç").clicked() {
                                    self.confirm_clear = false;
                                }
                            } else if ui.button("Geçmişi Temizle").clicked() {
                                self.confirm_clear = true;
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new("Kapat")
                                            .min_size(egui::vec2(88.0, 32.0)),
                                    )
                                    .clicked()
                                {
                                    self.open = false;
                                }
                            });
                        });
                    });

                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::NONE
                            .fill(p.bg_base)
                            .inner_margin(egui::Margin::same(18)),
                    )
                    .show(vctx, |ui| {
                        ui.columns(4, |cols| {
                            summary_card(
                                &mut cols[0],
                                "Toplam Oturum",
                                &self.totals.session_count.to_string(),
                                p,
                            );
                            summary_card(
                                &mut cols[1],
                                "Toplam Sayfa",
                                &self.totals.total_pages.to_string(),
                                p,
                            );
                            summary_card(
                                &mut cols[2],
                                "Toplam Kredi",
                                &format!("{:.2}", self.totals.credits_spent),
                                p,
                            );
                            summary_card(
                                &mut cols[3],
                                "Toplam Süre",
                                &fmt_duration(self.totals.total_duration_sec),
                                p,
                            );
                        });

                        ui.add_space(12.0);
                        egui::Frame::NONE
                            .fill(p.bg_surface)
                            .stroke(egui::Stroke::new(1.0_f32, p.border))
                            .corner_radius(8)
                            .inner_margin(egui::Margin::same(12))
                            .show(ui, |ui| {
                                ScrollArea::both()
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        egui::Grid::new("history_table_grid")
                                            .striped(true)
                                            .min_col_width(78.0)
                                            .spacing([14.0, 8.0])
                                            .show(ui, |ui| {
                                                for h in [
                                                    "Tarih",
                                                    "Süre",
                                                    "Bölüm",
                                                    "Sayfa",
                                                    "Başarılı",
                                                    "Hatalı",
                                                    "Kredi",
                                                    "Model",
                                                    "Kaynak",
                                                ] {
                                                    ui.label(
                                                        RichText::new(h)
                                                            .strong()
                                                            .color(p.text_secondary),
                                                    );
                                                }
                                                ui.end_row();

                                                for s in &self.sessions {
                                                    ui.label(fmt_ts(s.started_at));
                                                    ui.label(fmt_duration(s.duration_sec));
                                                    ui.label(s.total_chapters.to_string());
                                                    ui.label(s.total_pages.to_string());
                                                    ui.label(
                                                        RichText::new(
                                                            s.successful_pages.to_string(),
                                                        )
                                                        .color(p.success),
                                                    );
                                                    let fail_col = if s.failed_pages > 0 {
                                                        p.error
                                                    } else {
                                                        p.text_secondary
                                                    };
                                                    ui.label(
                                                        RichText::new(s.failed_pages.to_string())
                                                            .color(fail_col),
                                                    );
                                                    ui.label(format!("{:.2}", s.credits_spent));
                                                    ui.label(&s.translator);
                                                    let src = s
                                                        .source_folder
                                                        .rsplit(['\\', '/'])
                                                        .next()
                                                        .unwrap_or(&s.source_folder);
                                                    ui.label(src);
                                                    ui.end_row();
                                                }
                                            });
                                    });
                            });
                    });
            },
        );
    }
}

// ---------------------------------------------------------------------------
// Account / Usage / Keys / Credit Share Native Window
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountTab {
    Usage,
    Keys,
    Share,
}

#[derive(Debug, Clone)]
pub enum AccountAction {
    FetchUsage {
        days: u32,
        scope: String,
        key_id: Option<String>,
        by_key: bool,
    },
    FetchKeys,
    ShareCredits { email: String, amount: i64 },
}

pub struct AccountModalState {
    pub open: bool,
    pub tab: AccountTab,
    pub usage_days: u32,
    pub usage_scope: String,
    pub usage_key_id: String,
    pub usage_by_key: bool,
    pub usage_output: String,
    pub keys_output: String,
    pub share_email: String,
    pub share_amount: String,
    pub share_output: String,
    pub busy: bool,
}

impl Default for AccountModalState {
    fn default() -> Self {
        Self {
            open: false,
            tab: AccountTab::Usage,
            usage_days: 30,
            usage_scope: "key".to_string(),
            usage_key_id: String::new(),
            usage_by_key: false,
            usage_output: String::new(),
            keys_output: String::new(),
            share_email: String::new(),
            share_amount: "10".to_string(),
            share_output: String::new(),
            busy: false,
        }
    }
}

impl AccountModalState {
    pub fn show(&mut self, ctx: &egui::Context, p: Palette) -> Option<AccountAction> {
        if !self.open {
            return None;
        }
        let mut action = None;

        let mut vb = egui::ViewportBuilder::default()
            .with_title("Hesap, Kullanım ve Kredi Paylaşımı — ToriiBatch")
            .with_inner_size([720.0, 500.0])
            .with_min_inner_size([540.0, 380.0]);
        if let Some(icon) = load_app_icon() {
            vb = vb.with_icon(icon);
        }
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("toriibatch_account_viewport"),
            vb,
            |vctx, _class| {
                if vctx.input(|i| i.viewport().close_requested()) {
                    self.open = false;
                    return;
                }

                egui::TopBottomPanel::top("account_vp_tabs")
                    .frame(
                        egui::Frame::NONE
                            .fill(p.bg_surface)
                            .inner_margin(egui::Margin::symmetric(16, 10))
                            .stroke(egui::Stroke::new(1.0_f32, p.border)),
                    )
                    .show(vctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.selectable_value(
                                &mut self.tab,
                                AccountTab::Usage,
                                "Kullanım (/api/usage)",
                            );
                            ui.selectable_value(
                                &mut self.tab,
                                AccountTab::Keys,
                                "Anahtarlar (/api/keys)",
                            );
                            ui.selectable_value(
                                &mut self.tab,
                                AccountTab::Share,
                                "Kredi Paylaş (/api/credits/share)",
                            );
                        });
                    });

                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::NONE
                            .fill(p.bg_base)
                            .inner_margin(egui::Margin::same(18)),
                    )
                    .show(vctx, |ui| match self.tab {
                        AccountTab::Usage => {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Gün:");
                                ui.add(egui::DragValue::new(&mut self.usage_days).range(1..=730));
                                ui.label("Kapsam:");
                                ComboBox::from_id_salt("usage_scope_combo")
                                    .selected_text(&self.usage_scope)
                                    .show_ui(ui, |ui| {
                                        for sc in USAGE_SCOPES {
                                            ui.selectable_value(
                                                &mut self.usage_scope,
                                                (*sc).to_string(),
                                                *sc,
                                            );
                                        }
                                    });
                                if self.usage_scope == "key" {
                                    ui.label("Key ID:");
                                    ui.add(
                                        TextEdit::singleline(&mut self.usage_key_id)
                                            .desired_width(140.0)
                                            .hint_text("opsiyonel (16 hex)"),
                                    );
                                } else if self.usage_scope == "api" {
                                    ui.checkbox(&mut self.usage_by_key, "Anahtara göre böl (by_key)");
                                }
                                if ui
                                    .add_enabled(!self.busy, egui::Button::new("Kullanımı Getir"))
                                    .clicked()
                                {
                                    self.busy = true;
                                    self.usage_output = "Sorgulanıyor...".into();
                                    let kid = self.usage_key_id.trim().to_string();
                                    action = Some(AccountAction::FetchUsage {
                                        days: self.usage_days,
                                        scope: self.usage_scope.clone(),
                                        key_id: if kid.is_empty() { None } else { Some(kid) },
                                        by_key: self.usage_by_key,
                                    });
                                }
                            });
                            ui.add_space(10.0);
                            let avail = ui.available_size();
                            ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.add_sized(
                                        [avail.x, (avail.y - 6.0).max(160.0)],
                                        TextEdit::multiline(&mut self.usage_output).code_editor(),
                                    );
                                });
                        }
                        AccountTab::Keys => {
                            if ui
                                .add_enabled(
                                    !self.busy,
                                    egui::Button::new("API Anahtarlarını Listele"),
                                )
                                .clicked()
                            {
                                self.busy = true;
                                self.keys_output = "Sorgulanıyor...".into();
                                action = Some(AccountAction::FetchKeys);
                            }
                            ui.add_space(10.0);
                            let avail = ui.available_size();
                            ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.add_sized(
                                        [avail.x, (avail.y - 6.0).max(160.0)],
                                        TextEdit::multiline(&mut self.keys_output).code_editor(),
                                    );
                                });
                        }
                        AccountTab::Share => {
                            ui.label(
                                RichText::new(
                                    "Başka bir Torii hesabına tam sayı kredi aktarımı yapın.",
                                )
                                .color(p.text_secondary),
                            );
                            ui.add_space(10.0);
                            egui::Grid::new("share_grid")
                                .num_columns(2)
                                .spacing([14.0, 10.0])
                                .show(ui, |ui| {
                                    ui.label("Hedef E-posta:");
                                    ui.add(
                                        TextEdit::singleline(&mut self.share_email)
                                            .desired_width(320.0)
                                            .hint_text("kullanici@ornek.com"),
                                    );
                                    ui.end_row();

                                    ui.label("Kredi Miktarı:");
                                    ui.add(
                                        TextEdit::singleline(&mut self.share_amount)
                                            .desired_width(140.0),
                                    );
                                    ui.end_row();
                                });
                            ui.add_space(12.0);
                            if ui
                                .add_enabled(!self.busy, egui::Button::new("Kredi Gönder"))
                                .clicked()
                            {
                                match self.share_amount.trim().parse::<i64>() {
                                    Ok(amt) if amt > 0 => {
                                        self.busy = true;
                                        self.share_output = "Gönderiliyor...".into();
                                        action = Some(AccountAction::ShareCredits {
                                            email: self.share_email.trim().to_string(),
                                            amount: amt,
                                        });
                                    }
                                    _ => {
                                        self.share_output =
                                            "Hata: Kredi miktarı 0'dan büyük bir tam sayı olmalı."
                                                .into();
                                    }
                                }
                            }
                            if !self.share_output.is_empty() {
                                ui.add_space(10.0);
                                ui.label(RichText::new(&self.share_output).color(p.accent));
                            }
                        }
                    });
            },
        );

        action
    }
}

// ---------------------------------------------------------------------------
// Single Page Tools Native Window (Preview, OCR, Colorize, Inpaint, Typeset)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SingleToolTab {
    TranslatePreview,
    TextTranslate,
    Ocr,
    Colorize,
    Inpaint,
    Typeset,
}

#[derive(Debug, Clone)]
pub enum SingleToolAction {
    TranslatePreview {
        image: PathBuf,
        output: PathBuf,
    },
    TranslateText {
        texts: Vec<String>,
    },
    Ocr {
        image: PathBuf,
    },
    Colorize {
        image: PathBuf,
        output: PathBuf,
        model: String,
        prompt: String,
        byok_key: String,
    },
    Inpaint {
        image: PathBuf,
        mask: PathBuf,
        output: PathBuf,
    },
    Typeset {
        image: PathBuf,
        boxes_json: String,
        output: PathBuf,
    },
}

pub struct SingleToolsModalState {
    pub open: bool,
    pub tab: SingleToolTab,
    pub image_path: String,
    pub mask_path: String,
    pub typeset_json: String,
    pub text_input: String,
    pub text_output: String,
    pub colorize_model: String,
    pub colorize_prompt: String,
    pub colorize_byok_key: String,
    pub status_text: String,
    pub ocr_output: String,
    pub last_saved_output: Option<PathBuf>,
    pub busy: bool,
}

impl Default for SingleToolsModalState {
    fn default() -> Self {
        Self {
            open: false,
            tab: SingleToolTab::TranslatePreview,
            image_path: String::new(),
            mask_path: String::new(),
            typeset_json:
                "[{\"x\": 50, \"y\": 50, \"width\": 200, \"height\": 80, \"text\": \"Merhaba!\"}]"
                    .to_string(),
            text_input: String::new(),
            text_output: String::new(),
            colorize_model: "muse".to_string(),
            colorize_prompt: String::new(),
            colorize_byok_key: String::new(),
            status_text: String::new(),
            ocr_output: String::new(),
            last_saved_output: None,
            busy: false,
        }
    }
}

impl SingleToolsModalState {
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        default_output_ext: &str,
        p: Palette,
    ) -> Option<SingleToolAction> {
        if !self.open {
            return None;
        }
        let mut action = None;

        let mut vb = egui::ViewportBuilder::default()
            .with_title("Tek Sayfa Araçları — ToriiBatch")
            .with_inner_size([760.0, 540.0])
            .with_min_inner_size([580.0, 400.0]);
        if let Some(icon) = load_app_icon() {
            vb = vb.with_icon(icon);
        }
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("toriibatch_single_tools_viewport"),
            vb,
            |vctx, _class| {
                if vctx.input(|i| i.viewport().close_requested()) {
                    self.open = false;
                    return;
                }

                egui::TopBottomPanel::top("single_tools_vp_tabs")
                    .frame(
                        egui::Frame::NONE
                            .fill(p.bg_surface)
                            .inner_margin(egui::Margin::symmetric(16, 10))
                            .stroke(egui::Stroke::new(1.0_f32, p.border)),
                    )
                    .show(vctx, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.selectable_value(
                                &mut self.tab,
                                SingleToolTab::TranslatePreview,
                                "Tek Sayfa Çeviri",
                            );
                            ui.selectable_value(
                                &mut self.tab,
                                SingleToolTab::TextTranslate,
                                "Metin Çevirisi",
                            );
                            ui.selectable_value(&mut self.tab, SingleToolTab::Ocr, "OCR");
                            ui.selectable_value(
                                &mut self.tab,
                                SingleToolTab::Colorize,
                                "Renklendirme",
                            );
                            ui.selectable_value(&mut self.tab, SingleToolTab::Inpaint, "Inpaint");
                            ui.selectable_value(&mut self.tab, SingleToolTab::Typeset, "Typeset");
                        });
                    });

                egui::TopBottomPanel::bottom("single_tools_vp_footer")
                    .frame(
                        egui::Frame::NONE
                            .fill(p.bg_surface)
                            .inner_margin(egui::Margin::symmetric(16, 10))
                            .stroke(egui::Stroke::new(1.0_f32, p.border)),
                    )
                    .show(vctx, |ui| {
                        ui.horizontal(|ui| {
                            if !self.status_text.is_empty() {
                                ui.label(RichText::new(&self.status_text).color(p.accent));
                            } else {
                                ui.label(RichText::new("Hazır").color(p.text_secondary));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Kapat").clicked() {
                                    self.open = false;
                                }
                                if let Some(ref out_path) = self.last_saved_output
                                    && ui.button("Kaydedilen Dosyayı Aç").clicked()
                                {
                                    let _ = open::that(out_path);
                                }
                            });
                        });
                    });

                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::NONE
                            .fill(p.bg_base)
                            .inner_margin(egui::Margin::same(18)),
                    )
                    .show(vctx, |ui| {
                        if self.tab != SingleToolTab::TextTranslate {
                            ui.horizontal(|ui| {
                                ui.label("Görsel:");
                                let w = (ui.available_width() - 80.0).max(180.0);
                                ui.add(
                                    TextEdit::singleline(&mut self.image_path)
                                        .desired_width(w)
                                        .hint_text("Görsel dosyası seçin..."),
                                );
                                if ui
                                    .add(egui::Button::new("Seç...").min_size([70.0, 28.0].into()))
                                    .clicked()
                                    && let Some(path) = rfd::FileDialog::new()
                                        .add_filter(
                                            "Görseller",
                                            &["png", "jpg", "jpeg", "webp", "bmp", "avif"],
                                        )
                                        .pick_file()
                                {
                                    self.image_path = path.to_string_lossy().to_string();
                                }
                            });
                            ui.add_space(10.0);
                        }
                        ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| match self.tab {
                                SingleToolTab::TextTranslate => {
                                    ui.label(
                                        RichText::new(
                                            "Her satır ayrı bir metin olarak POST /api/v2/upload (texts) ile çevrilir. Ayarlardaki hedef dil, model, prompt ve sözlük (glossary) kullanılır.",
                                        )
                                        .small()
                                        .color(p.text_secondary),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(RichText::new("Kaynak Metinler (her satır bir girdi)").strong());
                                    ui.add(
                                        TextEdit::multiline(&mut self.text_input)
                                            .desired_rows(6)
                                            .desired_width(f32::INFINITY)
                                            .hint_text("Hello world!\nSee you tomorrow."),
                                    );
                                    ui.add_space(6.0);
                                    if ui
                                        .add_enabled(
                                            !self.busy,
                                            egui::Button::new("Metinleri Çevir")
                                                .min_size([150.0, 32.0].into()),
                                        )
                                        .clicked()
                                    {
                                        let lines: Vec<String> = self
                                            .text_input
                                            .lines()
                                            .map(|l| l.trim().to_string())
                                            .filter(|l| !l.is_empty())
                                            .collect();
                                        if lines.is_empty() {
                                            self.status_text =
                                                "Çevrilecek en az bir satır girin.".into();
                                        } else {
                                            self.busy = true;
                                            self.status_text = "Metinler çevriliyor...".into();
                                            self.text_output.clear();
                                            action =
                                                Some(SingleToolAction::TranslateText { texts: lines });
                                        }
                                    }
                                    ui.add_space(8.0);
                                    ui.label(RichText::new("Çeviri Sonucu").strong());
                                    ui.add(
                                        TextEdit::multiline(&mut self.text_output)
                                            .desired_rows(6)
                                            .desired_width(f32::INFINITY),
                                    );
                                }
                                SingleToolTab::TranslatePreview => {
                                    ui.label(
                                        RichText::new(
                                            "Mevcut çeviri ayarlarıyla tek bir sayfayı çevirip aynı klasöre _preview olarak kaydeder.",
                                        )
                                        .color(p.text_secondary),
                                    );
                                    ui.add_space(10.0);
                                    if ui
                                        .add_enabled(
                                            !self.busy,
                                            egui::Button::new("Sayfayı Çevir (Önizleme)")
                                                .min_size([190.0, 34.0].into()),
                                        )
                                        .clicked()
                                    {
                                        let img = PathBuf::from(self.image_path.trim());
                                        if img.is_file() {
                                            let stem = img
                                                .file_stem()
                                                .and_then(|s| s.to_str())
                                                .unwrap_or("page");
                                            let out = img.with_file_name(format!(
                                                "{stem}_preview.{default_output_ext}"
                                            ));
                                            self.busy = true;
                                            self.status_text = "Çevriliyor...".into();
                                            self.last_saved_output = None;
                                            action = Some(SingleToolAction::TranslatePreview {
                                                image: img,
                                                output: out,
                                            });
                                        } else {
                                            self.status_text =
                                                "Geçerli bir görsel dosyası seçin.".into();
                                        }
                                    }
                                }
                                SingleToolTab::Ocr => {
                                    if ui
                                        .add_enabled(
                                            !self.busy,
                                            egui::Button::new("OCR Çalıştır")
                                                .min_size([130.0, 32.0].into()),
                                        )
                                        .clicked()
                                    {
                                        let img = PathBuf::from(self.image_path.trim());
                                        if img.is_file() {
                                            self.busy = true;
                                            self.status_text = "OCR çalıştırılıyor...".into();
                                            self.ocr_output.clear();
                                            action = Some(SingleToolAction::Ocr { image: img });
                                        } else {
                                            self.status_text =
                                                "Geçerli bir görsel dosyası seçin.".into();
                                        }
                                    }
                                    ui.add_space(8.0);
                                    let avail = ui.available_size();
                                    ui.add_sized(
                                        [avail.x, (avail.y - 8.0).max(160.0)],
                                        TextEdit::multiline(&mut self.ocr_output).code_editor(),
                                    );
                                }
                                SingleToolTab::Colorize => {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("Model:");
                                        ComboBox::from_id_salt("colorize_model_combo")
                                            .selected_text(&self.colorize_model)
                                            .show_ui(ui, |ui| {
                                                for m in COLORIZE_MODELS {
                                                    ui.selectable_value(
                                                        &mut self.colorize_model,
                                                        (*m).to_string(),
                                                        *m,
                                                    );
                                                }
                                            });
                                        ui.label(
                                            RichText::new(
                                                "local(1) / muse(12) / gpt(16) / grok(25) / gemini(46) kredi",
                                            )
                                            .small()
                                            .color(p.text_secondary),
                                        );
                                    });
                                    if self.colorize_model != "local" {
                                        ui.add_space(6.0);
                                        let plen = self.colorize_prompt.chars().count();
                                        ui.label(format!(
                                            "Renklendirme Talimatı ({plen}/{MAX_COLORIZE_PROMPT_CHARS}):"
                                        ));
                                        ui.add(
                                            TextEdit::multiline(&mut self.colorize_prompt)
                                                .desired_rows(4)
                                                .desired_width(f32::INFINITY)
                                                .hint_text("Opsiyonel renk/stil ipucu..."),
                                        );
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            ui.label("Colorize BYOK Anahtarı (opsiyonel):");
                                            ui.add(
                                                TextEdit::singleline(&mut self.colorize_byok_key)
                                                    .password(true)
                                                    .desired_width(ui.available_width().max(180.0)),
                                            );
                                        });
                                    }
                                    ui.add_space(10.0);
                                    if ui
                                        .add_enabled(
                                            !self.busy,
                                            egui::Button::new("Renklendir")
                                                .min_size([130.0, 34.0].into()),
                                        )
                                        .clicked()
                                    {
                                        let img = PathBuf::from(self.image_path.trim());
                                        if img.is_file() {
                                            let stem = img
                                                .file_stem()
                                                .and_then(|s| s.to_str())
                                                .unwrap_or("page");
                                            let out =
                                                img.with_file_name(format!("{stem}_colorized.jpg"));
                                            self.busy = true;
                                            self.status_text = "Renklendiriliyor...".into();
                                            self.last_saved_output = None;
                                            action = Some(SingleToolAction::Colorize {
                                                image: img,
                                                output: out,
                                                model: self.colorize_model.clone(),
                                                prompt: self.colorize_prompt.clone(),
                                                byok_key: self.colorize_byok_key.clone(),
                                            });
                                        } else {
                                            self.status_text =
                                                "Geçerli bir görsel dosyası seçin.".into();
                                        }
                                    }
                                }
                                SingleToolTab::Inpaint => {
                                    ui.horizontal(|ui| {
                                        ui.label("Maske:");
                                        let w = (ui.available_width() - 80.0).max(180.0);
                                        ui.add(
                                            TextEdit::singleline(&mut self.mask_path)
                                                .desired_width(w)
                                                .hint_text(
                                                    "Maske görseli seçin (siyah olmayan bölgeler silinir)...",
                                                ),
                                        );
                                        if ui
                                            .add(
                                                egui::Button::new("Seç...")
                                                    .min_size([70.0, 28.0].into()),
                                            )
                                            .clicked()
                                            && let Some(path) = rfd::FileDialog::new()
                                                .add_filter(
                                                    "Görseller",
                                                    &["png", "jpg", "jpeg", "webp", "bmp"],
                                                )
                                                .pick_file()
                                        {
                                            self.mask_path = path.to_string_lossy().to_string();
                                        }
                                    });
                                    ui.add_space(10.0);
                                    if ui
                                        .add_enabled(
                                            !self.busy,
                                            egui::Button::new("Inpaint Çalıştır")
                                                .min_size([140.0, 34.0].into()),
                                        )
                                        .clicked()
                                    {
                                        let img = PathBuf::from(self.image_path.trim());
                                        let mask = PathBuf::from(self.mask_path.trim());
                                        if img.is_file() && mask.is_file() {
                                            let stem = img
                                                .file_stem()
                                                .and_then(|s| s.to_str())
                                                .unwrap_or("page");
                                            let out =
                                                img.with_file_name(format!("{stem}_inpainted.png"));
                                            self.busy = true;
                                            self.status_text = "Inpaint çalıştırılıyor...".into();
                                            self.last_saved_output = None;
                                            action = Some(SingleToolAction::Inpaint {
                                                image: img,
                                                mask,
                                                output: out,
                                            });
                                        } else {
                                            self.status_text =
                                                "Görsel ve maske dosyalarını seçin.".into();
                                        }
                                    }
                                }
                                SingleToolTab::Typeset => {
                                    ui.horizontal(|ui| {
                                        ui.label("Metin Kutuları (JSON dizi, maks 500 kutu):");
                                        if ui.small_button("JSON Dosyasından Yükle...").clicked()
                                            && let Some(jp) = rfd::FileDialog::new()
                                                .add_filter("JSON", &["json"])
                                                .pick_file()
                                            && let Ok(txt) = std::fs::read_to_string(&jp)
                                        {
                                            self.typeset_json = txt;
                                        }
                                    });
                                    ui.add_space(6.0);
                                    let avail = ui.available_size();
                                    ui.add_sized(
                                        [avail.x, (avail.y - 46.0).max(140.0)],
                                        TextEdit::multiline(&mut self.typeset_json).code_editor(),
                                    );
                                    ui.add_space(8.0);
                                    if ui
                                        .add_enabled(
                                            !self.busy,
                                            egui::Button::new("Typeset Çalıştır")
                                                .min_size([140.0, 34.0].into()),
                                        )
                                        .clicked()
                                    {
                                        let img = PathBuf::from(self.image_path.trim());
                                        if img.is_file() {
                                            let stem = img
                                                .file_stem()
                                                .and_then(|s| s.to_str())
                                                .unwrap_or("page");
                                            let out =
                                                img.with_file_name(format!("{stem}_typeset.png"));
                                            self.busy = true;
                                            self.status_text = "Typeset çalıştırılıyor...".into();
                                            self.last_saved_output = None;
                                            action = Some(SingleToolAction::Typeset {
                                                image: img,
                                                boxes_json: self.typeset_json.clone(),
                                                output: out,
                                            });
                                        } else {
                                            self.status_text =
                                                "Geçerli bir görsel dosyası seçin.".into();
                                        }
                                    }
                                }
                            });
                    });
            },
        );

        action
    }
}

fn summary_card(ui: &mut Ui, title: &str, value: &str, p: Palette) {
    egui::Frame::NONE
        .fill(p.bg_surface)
        .stroke(egui::Stroke::new(1.0_f32, p.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(value).size(20.0).strong().color(p.text_primary));
                ui.label(RichText::new(title).small().color(p.text_secondary));
            });
        });
}

pub fn fmt_duration(sec: f64) -> String {
    let s = sec.max(0.0) as u64;
    if s < 60 {
        format!("{s} sn")
    } else if s < 3600 {
        format!("{} dk {} sn", s / 60, s % 60)
    } else {
        format!("{} sa {} dk", s / 3600, (s % 3600) / 60)
    }
}

fn fmt_ts(ts: f64) -> String {
    let secs = ts as i64;
    DateTime::from_timestamp(secs, 0)
        .map(|dt| {
            dt.with_timezone(&Local)
                .format("%d.%m.%Y %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "—".into())
}
