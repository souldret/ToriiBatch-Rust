// language: Rust, file: src/ui/settings_modal.rs, target: Windows, Cargo
use crate::core::api_client::{
    BYOK_PROVIDERS, MAX_CUSTOM_PROMPT_CHARS, MAX_GLOSSARY_CHARS, REASONING_EFFORTS, TEXT_ALIGNS,
    normalize_lang_list_str,
};
use crate::core::settings::AppSettings;
use crate::core::updater::UpdateInfo;
use crate::ui::icon::load_app_icon;
use crate::ui::theme::Palette;
use egui::{Align, Color32, ComboBox, Layout, RichText, ScrollArea, TextEdit, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Api,
    Translation,
    Output,
    General,
}

#[derive(Debug, Clone)]
pub enum SettingsAction {
    Save(Box<AppSettings>),
    ResetDefaults,
    CheckCredits(Box<AppSettings>),
    SyncCatalogNow,
    CheckUpdatesNow,
    InstallUpdateNow,
}

pub struct SettingsModalState {
    pub open: bool,
    pub tab: SettingsTab,
    pub draft: AppSettings,
    pub show_api_key: bool,
    pub show_byok_key: bool,
    pub whitelist_text: String,
    pub min_font_text: String,
    pub new_model_input: String,
    pub new_lang_input: String,
    pub new_font_input: String,
    pub credits_status: Option<String>,
    pub sync_status: Option<String>,
    pub update_status: Option<String>,
    pub available_update: Option<UpdateInfo>,
    pub update_busy: bool,
}

impl SettingsModalState {
    pub fn new(settings: &AppSettings) -> Self {
        Self {
            open: false,
            tab: SettingsTab::Api,
            draft: settings.clone(),
            show_api_key: false,
            show_byok_key: false,
            whitelist_text: settings.source_langs_whitelist.join(", "),
            min_font_text: settings
                .min_font_size
                .map(|v| v.to_string())
                .unwrap_or_default(),
            new_model_input: String::new(),
            new_lang_input: String::new(),
            new_font_input: String::new(),
            credits_status: None,
            sync_status: None,
            update_status: None,
            available_update: None,
            update_busy: false,
        }
    }

    pub fn open_with(&mut self, settings: &AppSettings) {
        self.draft = settings.clone();
        self.whitelist_text = settings.source_langs_whitelist.join(", ");
        self.min_font_text = settings
            .min_font_size
            .map(|v| v.to_string())
            .unwrap_or_default();
        self.credits_status = None;
        self.sync_status = None;
        self.update_status = None;
        self.open = true;
    }

    pub fn show(&mut self, ctx: &egui::Context, p: Palette) -> Option<SettingsAction> {
        if !self.open {
            return None;
        }
        let mut action: Option<SettingsAction> = None;

        let mut vb = egui::ViewportBuilder::default()
            .with_title("Ayarlar — ToriiBatch")
            .with_inner_size([860.0, 620.0])
            .with_min_inner_size([660.0, 480.0]);
        if let Some(icon) = load_app_icon() {
            vb = vb.with_icon(icon);
        }

        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("toriibatch_settings_viewport"),
            vb,
            |vctx, _class| {
                if vctx.input(|i| i.viewport().close_requested()) {
                    self.open = false;
                    return;
                }

                // Bottom action bar — always pinned to window bottom
                egui::TopBottomPanel::bottom("settings_vp_footer")
                    .frame(
                        egui::Frame::NONE
                            .fill(p.bg_surface)
                            .inner_margin(egui::Margin::symmetric(18, 12))
                            .stroke(egui::Stroke::new(1.0_f32, p.border)),
                    )
                    .show(vctx, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new("Varsayılanlara Dön")
                                        .min_size(egui::vec2(146.0, 34.0)),
                                )
                                .clicked()
                            {
                                action = Some(SettingsAction::ResetDefaults);
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let save_btn = egui::Button::new(
                                    RichText::new("Değişiklikleri Kaydet")
                                        .color(p.accent_text)
                                        .strong(),
                                )
                                .fill(p.accent)
                                .min_size(egui::vec2(164.0, 34.0));
                                if ui.add(save_btn).clicked() {
                                    self.commit_text_fields();
                                    action =
                                        Some(SettingsAction::Save(Box::new(self.draft.clone())));
                                    self.open = false;
                                }
                                if ui
                                    .add(
                                        egui::Button::new("İptal")
                                            .min_size(egui::vec2(88.0, 34.0)),
                                    )
                                    .clicked()
                                {
                                    self.open = false;
                                }
                            });
                        });
                    });

                // Left navigation rail — native SidePanel
                egui::SidePanel::left("settings_vp_nav")
                    .resizable(false)
                    .exact_width(196.0)
                    .frame(
                        egui::Frame::NONE
                            .fill(p.bg_surface)
                            .inner_margin(egui::Margin::same(14))
                            .stroke(egui::Stroke::new(1.0_f32, p.border)),
                    )
                    .show(vctx, |ui| {
                        ui.label(
                            RichText::new("Ayarlar")
                                .size(20.0)
                                .strong()
                                .color(p.text_primary),
                        );
                        ui.label(
                            RichText::new("Çeviri, API ve çıktı ayarları")
                                .small()
                                .color(p.text_secondary),
                        );
                        ui.add_space(14.0);
                        tab_btn(ui, &mut self.tab, SettingsTab::Api, "API ve Kimlik", p);
                        ui.add_space(4.0);
                        tab_btn(ui, &mut self.tab, SettingsTab::Translation, "Çeviri", p);
                        ui.add_space(4.0);
                        tab_btn(ui, &mut self.tab, SettingsTab::Output, "Çıktı", p);
                        ui.add_space(4.0);
                        tab_btn(
                            ui,
                            &mut self.tab,
                            SettingsTab::General,
                            "Genel ve Katalog",
                            p,
                        );
                    });

                // Center scrollable content — stretches smoothly to any OS window size
                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::NONE
                            .fill(p.bg_base)
                            .inner_margin(egui::Margin::same(20)),
                    )
                    .show(vctx, |ui| {
                        ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                match self.tab {
                                    SettingsTab::Api => {
                                        if let Some(a) = self.draw_api_tab(ui, p) {
                                            action = Some(a);
                                        }
                                    }
                                    SettingsTab::Translation => self.draw_translation_tab(ui, p),
                                    SettingsTab::Output => self.draw_output_tab(ui, p),
                                    SettingsTab::General => {
                                        if let Some(a) = self.draw_general_tab(ui, p) {
                                            action = Some(a);
                                        }
                                    }
                                }
                                ui.add_space(12.0);
                            });
                    });
            },
        );

        action
    }

    fn commit_text_fields(&mut self) {
        self.draft.source_langs_whitelist = normalize_lang_list_str(&self.whitelist_text);
        self.draft.min_font_size = self
            .min_font_text
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|&v| (6..=100).contains(&v));
        if self.draft.custom_prompt.chars().count() > MAX_CUSTOM_PROMPT_CHARS {
            self.draft.custom_prompt = self
                .draft
                .custom_prompt
                .chars()
                .take(MAX_CUSTOM_PROMPT_CHARS)
                .collect();
        }
        if self.draft.glossary.chars().count() > MAX_GLOSSARY_CHARS {
            self.draft.glossary = self
                .draft
                .glossary
                .chars()
                .take(MAX_GLOSSARY_CHARS)
                .collect();
        }
    }

    fn draw_api_tab(&mut self, ui: &mut Ui, p: Palette) -> Option<SettingsAction> {
        let mut action = None;
        ui.heading("API ve Kimlik");
        ui.label(
            RichText::new("Torii Translate erişimini ve harici BYOK sağlayıcılarını yapılandırın.")
                .color(p.text_secondary),
        );
        ui.add_space(12.0);

        section_card(ui, p, |ui| {
            ui.label(RichText::new("Torii Translate API Anahtarı").strong());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 80.0).max(180.0);
                ui.add(
                    TextEdit::singleline(&mut self.draft.api_key)
                        .password(!self.show_api_key)
                        .desired_width(w)
                        .hint_text("tt_... veya sk_torii_..."),
                );
                let lbl = if self.show_api_key { "Gizle" } else { "Göster" };
                if ui
                    .add(egui::Button::new(lbl).min_size([70.0, 28.0].into()))
                    .clicked()
                {
                    self.show_api_key = !self.show_api_key;
                }
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Anahtarı toriitranslate.com/api adresinden edinin. Windows Credential Manager ile güvenle saklanır.",
                )
                .small()
                .color(p.text_secondary),
            );
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new("Kredi Bakiyesini Kontrol Et")
                            .min_size([190.0, 30.0].into()),
                    )
                    .clicked()
                {
                    self.credits_status = Some("Sorgulanıyor...".into());
                    action = Some(SettingsAction::CheckCredits(Box::new(self.draft.clone())));
                }
                if let Some(ref st) = self.credits_status {
                    ui.label(RichText::new(st).color(p.accent).strong());
                }
            });
        });

        ui.add_space(12.0);

        section_card(ui, p, |ui| {
            ui.label(RichText::new("BYOK — Kendi API Anahtarını Kullan").strong());
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Sağlayıcı:");
                ComboBox::from_id_salt("byok_provider_combo")
                    .selected_text(if self.draft.byok_provider == "none" {
                        "Yok (none)"
                    } else {
                        &self.draft.byok_provider
                    })
                    .width(220.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.draft.byok_provider,
                            "none".into(),
                            "Yok (none)",
                        );
                        for prov in BYOK_PROVIDERS {
                            ui.selectable_value(
                                &mut self.draft.byok_provider,
                                (*prov).to_string(),
                                *prov,
                            );
                        }
                    });
            });

            if self.draft.byok_provider != "none" {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("BYOK Anahtar:");
                    let w = (ui.available_width() - 80.0).max(160.0);
                    ui.add(
                        TextEdit::singleline(&mut self.draft.byok_key)
                            .password(!self.show_byok_key)
                            .desired_width(w)
                            .hint_text("Sağlayıcı API anahtarı (local için opsiyonel)"),
                    );
                    if ui
                        .add(
                            egui::Button::new(if self.show_byok_key { "Gizle" } else { "Göster" })
                                .min_size([70.0, 28.0].into()),
                        )
                        .clicked()
                    {
                        self.show_byok_key = !self.show_byok_key;
                    }
                });

                if self.draft.byok_provider == "local" {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("Local Base URL:");
                        let w = ui.available_width().max(180.0);
                        ui.add(
                            TextEdit::singleline(&mut self.draft.byok_local_url)
                                .desired_width(w)
                                .hint_text("http://localhost:11434/v1"),
                        );
                    });
                }

                ui.add_space(4.0);
                ui.checkbox(
                    &mut self.draft.byok_fallback,
                    "BYOK başarısız olursa Torii modeline geri dön (x-byok-fallback)",
                );
            }

            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "BYOK aktifken görsel çevirisi 1 krediye sabitlenir; model ücreti kendi anahtarınızdan kesilir.",
                )
                .small()
                .color(p.text_secondary),
            );
        });

        action
    }

    fn draw_translation_tab(&mut self, ui: &mut Ui, p: Palette) {
        ui.heading("Çeviri Ayarları");
        ui.label(
            RichText::new("Hedef dil, model, tipografi ve bağlam davranışını ayarlayın.")
                .color(p.text_secondary),
        );
        ui.add_space(12.0);

        section_card(ui, p, |ui| {
            let field_w = (ui.available_width() - 210.0).clamp(200.0, 380.0);
            egui::Grid::new("translation_grid")
                .num_columns(2)
                .spacing([18.0, 10.0])
                .show(ui, |ui| {
                    ui.label("Hedef Dil:");
                    ComboBox::from_id_salt("target_lang_combo")
                        .selected_text(&self.draft.target_lang)
                        .width(field_w)
                        .show_ui(ui, |ui| {
                            for lang in &self.draft.language_options {
                                ui.selectable_value(&mut self.draft.target_lang, lang.clone(), lang);
                            }
                        });
                    ui.end_row();

                    ui.label("Çeviri Modeli:");
                    ComboBox::from_id_salt("translator_combo")
                        .selected_text(&self.draft.translator)
                        .width(field_w)
                        .show_ui(ui, |ui| {
                            for m in &self.draft.translator_options {
                                ui.selectable_value(&mut self.draft.translator, m.clone(), m);
                            }
                        });
                    ui.end_row();

                    ui.label("Düşünme Çabası:");
                    ComboBox::from_id_salt("reasoning_combo")
                        .selected_text(&self.draft.reasoning_effort)
                        .width(field_w)
                        .show_ui(ui, |ui| {
                            for r in REASONING_EFFORTS {
                                ui.selectable_value(
                                    &mut self.draft.reasoning_effort,
                                    (*r).to_string(),
                                    *r,
                                );
                            }
                        });
                    ui.end_row();

                    ui.label("Font:");
                    ComboBox::from_id_salt("font_combo")
                        .selected_text(&self.draft.font)
                        .width(field_w)
                        .show_ui(ui, |ui| {
                            for f in &self.draft.font_options {
                                ui.selectable_value(&mut self.draft.font, f.clone(), f);
                            }
                        });
                    ui.end_row();

                    ui.label("Metin Hizalama:");
                    ComboBox::from_id_salt("align_combo")
                        .selected_text(&self.draft.text_align)
                        .width(field_w)
                        .show_ui(ui, |ui| {
                            for a in TEXT_ALIGNS {
                                ui.selectable_value(&mut self.draft.text_align, (*a).to_string(), *a);
                            }
                        });
                    ui.end_row();

                    ui.label("Min. Font Boyutu (6-100):");
                    ui.add(
                        TextEdit::singleline(&mut self.min_font_text)
                            .desired_width(120.0)
                            .hint_text("Otomatik"),
                    );
                    ui.end_row();

                    ui.label("Kaynak Dil Filtresi:");
                    ui.add(
                        TextEdit::singleline(&mut self.whitelist_text)
                            .desired_width(field_w)
                            .hint_text("örn: ja, ko (boş = hepsi)"),
                    );
                    ui.end_row();
                });

            ui.add_space(10.0);
            ui.checkbox(
                &mut self.draft.use_context_chain,
                "Otomatik Bağlam Zinciri (Context Chain — bölüm içi tutarlılık)",
            );
            ui.checkbox(
                &mut self.draft.bubbles_only,
                "Yalnızca konuşma balonlarını çevir (bubbles_only)",
            );
            ui.checkbox(
                &mut self.draft.stroke_disabled,
                "Metin dış çizgisini kapat (stroke_disabled)",
            );
        });

        ui.add_space(12.0);

        section_card(ui, p, |ui| {
            let char_len = self.draft.custom_prompt.chars().count();
            ui.horizontal(|ui| {
                ui.label(RichText::new("Özel Çeviri Talimatı (custom_prompt)").strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{char_len}/{MAX_CUSTOM_PROMPT_CHARS}"))
                            .small()
                            .color(if char_len > MAX_CUSTOM_PROMPT_CHARS {
                                p.error
                            } else {
                                p.text_secondary
                            }),
                    );
                });
            });
            ui.add_space(4.0);
            ui.add(
                TextEdit::multiline(&mut self.draft.custom_prompt)
                    .desired_rows(4)
                    .desired_width(f32::INFINITY)
                    .hint_text("Örn: Karakter isimlerini koru, doğal Türkçe konuşma dili kullan..."),
            );
        });

        ui.add_space(12.0);

        section_card(ui, p, |ui| {
            let glos_len = self.draft.glossary.chars().count();
            ui.horizontal(|ui| {
                ui.label(RichText::new("Sözlük / Terimler (glossary)").strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{glos_len}/{MAX_GLOSSARY_CHARS}"))
                            .small()
                            .color(if glos_len > MAX_GLOSSARY_CHARS {
                                p.error
                            } else {
                                p.text_secondary
                            }),
                    );
                });
            });
            ui.label(
                RichText::new(
                    "JSON dizisi ([{\"key\": \"Ren\", \"value\": \"Erkek karakter...\"}]) veya düz metin satırları girebilirsiniz.",
                )
                .small()
                .color(p.text_secondary),
            );
            ui.add_space(4.0);
            ui.add(
                TextEdit::multiline(&mut self.draft.glossary)
                    .code_editor()
                    .desired_rows(4)
                    .desired_width(f32::INFINITY)
                    .hint_text("[{\"key\": \"霊石\", \"value\": \"Ruh taşı. Her yerde aynı çevir.\"}]"),
            );
        });
    }

    fn draw_output_tab(&mut self, ui: &mut Ui, p: Palette) {
        ui.heading("Çıktı ve İşlem Ayarları");
        ui.label(
            RichText::new("Dosya biçimi, yedekleme, devam etme ve eş zamanlılık seçenekleri.")
                .color(p.text_secondary),
        );
        ui.add_space(12.0);

        section_card(ui, p, |ui| {
            ui.label(RichText::new("Varsayılan Çıktı Klasörü").strong());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 80.0).max(180.0);
                ui.add(
                    TextEdit::singleline(&mut self.draft.output_folder)
                        .desired_width(w)
                        .hint_text("Otomatik (<kaynak>_translated)"),
                );
                if ui
                    .add(egui::Button::new("Seç...").min_size([70.0, 28.0].into()))
                    .clicked()
                    && let Some(dir) = rfd::FileDialog::new().pick_folder()
                {
                    self.draft.output_folder = dir.to_string_lossy().to_string();
                }
            });

            ui.add_space(10.0);
            egui::Grid::new("output_grid")
                .num_columns(2)
                .spacing([18.0, 10.0])
                .show(ui, |ui| {
                    ui.label("Çıktı Görsel Formatı:");
                    ComboBox::from_id_salt("out_fmt_combo")
                        .selected_text(self.draft.output_image_format.to_uppercase())
                        .width(160.0)
                        .show_ui(ui, |ui| {
                            for fmt in ["png", "jpg", "webp"] {
                                ui.selectable_value(
                                    &mut self.draft.output_image_format,
                                    fmt.to_string(),
                                    fmt.to_uppercase(),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label("Varsayılan Colorize Modeli:");
                    ComboBox::from_id_salt("default_colorize_combo")
                        .selected_text(&self.draft.colorize_model)
                        .width(160.0)
                        .show_ui(ui, |ui| {
                            for m in &self.draft.colorize_model_options {
                                ui.selectable_value(&mut self.draft.colorize_model, m.clone(), m);
                            }
                        });
                    ui.end_row();
                });

            ui.add_space(10.0);
            ui.checkbox(
                &mut self.draft.resume_mode,
                "Kaldığı yerden devam et (zaten çevrilmiş sayfaları atla)",
            );
            ui.checkbox(
                &mut self.draft.keep_original_backup,
                "Orijinal sayfanın yedeğini kaydet (_original)",
            );
            ui.checkbox(
                &mut self.draft.keep_inpainted_copy,
                "Temizlenmiş (inpainted) kopyayı ayrıca kaydet (_inpainted)",
            );

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label("Eş zamanlı bölüm sayısı:");
                ui.add(egui::Slider::new(&mut self.draft.max_concurrent_requests, 1..=4));
            });
            ui.label(
                RichText::new(
                    "Not: Torii API saniyede 1 istek sınırına sahiptir. Genellikle 1 önerilir.",
                )
                .small()
                .color(p.text_secondary),
            );
        });
    }

    fn draw_general_tab(&mut self, ui: &mut Ui, p: Palette) -> Option<SettingsAction> {
        let mut action = None;
        ui.heading("Genel ve Katalog");
        ui.label(
            RichText::new("Tema, otomatik katalog güncellemesi ve özel listeler.")
                .color(p.text_secondary),
        );
        ui.add_space(12.0);

        section_card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.label("Tema:");
                ComboBox::from_id_salt("theme_combo")
                    .selected_text(if self.draft.theme == "light" {
                        "Açık"
                    } else {
                        "Koyu"
                    })
                    .width(160.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.draft.theme, "dark".into(), "Koyu");
                        ui.selectable_value(&mut self.draft.theme, "light".into(), "Açık");
                    });
            });

            ui.add_space(6.0);
            ui.checkbox(
                &mut self.draft.auto_sync_catalog,
                "Açılışta toriitranslate.com/api üzerinden model ve font kataloğunu otomatik güncelle",
            );
            ui.checkbox(
                &mut self.draft.check_updates,
                "Açılışta GitHub Releases üzerinden yeni sürüm kontrolü yap",
            );

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Modelleri Şimdi Güncelle").clicked() {
                    self.sync_status = Some("Senkronize ediliyor...".into());
                    action = Some(SettingsAction::SyncCatalogNow);
                }
                if ui
                    .add_enabled(!self.update_busy, egui::Button::new("Güncellemeleri Kontrol Et"))
                    .clicked()
                {
                    self.update_status = Some("Kontrol ediliyor...".into());
                    action = Some(SettingsAction::CheckUpdatesNow);
                }
                if let Some(ref upd) = self.available_update
                    && upd.is_newer
                    && upd.download_url.is_some()
                {
                    let btn = egui::Button::new(
                        RichText::new(format!("Şimdi Güncelle ({})", upd.latest_version))
                            .color(p.accent_text)
                            .strong(),
                    )
                    .fill(p.accent);
                    if ui.add_enabled(!self.update_busy, btn).clicked() {
                        action = Some(SettingsAction::InstallUpdateNow);
                    }
                }
                if !self.draft.catalog_last_sync.is_empty() {
                    ui.label(
                        RichText::new(format!("Son eşitleme: {}", self.draft.catalog_last_sync))
                            .small()
                            .color(p.text_secondary),
                    );
                }
            });
            if let Some(ref st) = self.sync_status {
                ui.label(RichText::new(st).small().color(p.accent));
            }
            if let Some(ref ust) = self.update_status {
                ui.label(RichText::new(ust).small().color(p.info));
            }
        });

        ui.add_space(12.0);

        section_card(ui, p, |ui| {
            ui.label(RichText::new("Özel Model / Dil / Font Yönetimi").strong());
            ui.add_space(6.0);

            let input_w = (ui.available_width() - 210.0).max(160.0);
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.new_model_input)
                        .desired_width(input_w)
                        .hint_text("Özel model kodu (örn: openrouter/...)"),
                );
                if ui.button("Ekle").clicked() {
                    let v = self.new_model_input.trim().to_string();
                    if !v.is_empty() && !self.draft.translator_options.contains(&v) {
                        self.draft.translator_options.push(v);
                        self.new_model_input.clear();
                    }
                }
                if ui.button("Seçili Modeli Sil").clicked()
                    && self.draft.translator_options.len() > 1
                {
                    let cur = self.draft.translator.clone();
                    self.draft.translator_options.retain(|m| m != &cur);
                    if let Some(first) = self.draft.translator_options.first() {
                        self.draft.translator = first.clone();
                    }
                }
            });

            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.new_lang_input)
                        .desired_width(input_w)
                        .hint_text("Dil kodu (örn: uk, sv)"),
                );
                if ui.button("Ekle").clicked() {
                    let v = self.new_lang_input.trim().to_ascii_lowercase();
                    if !v.is_empty() && !self.draft.language_options.contains(&v) {
                        self.draft.language_options.push(v);
                        self.new_lang_input.clear();
                    }
                }
                if ui.button("Seçili Dili Sil").clicked() && self.draft.language_options.len() > 1 {
                    let cur = self.draft.target_lang.clone();
                    self.draft.language_options.retain(|l| l != &cur);
                    if let Some(first) = self.draft.language_options.first() {
                        self.draft.target_lang = first.clone();
                    }
                }
            });

            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.new_font_input)
                        .desired_width(input_w)
                        .hint_text("Font kodu"),
                );
                if ui.button("Ekle").clicked() {
                    let v = self.new_font_input.trim().to_string();
                    if !v.is_empty() && !self.draft.font_options.contains(&v) {
                        self.draft.font_options.push(v);
                        self.new_font_input.clear();
                    }
                }
                if ui.button("Seçili Fontu Sil").clicked() && self.draft.font_options.len() > 1 {
                    let cur = self.draft.font.clone();
                    self.draft.font_options.retain(|f| f != &cur);
                    if let Some(first) = self.draft.font_options.first() {
                        self.draft.font = first.clone();
                    }
                }
            });
        });

        action
    }
}

fn section_card(ui: &mut Ui, p: Palette, add_contents: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .fill(p.bg_surface)
        .stroke(egui::Stroke::new(1.0_f32, p.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
}

fn tab_btn(ui: &mut Ui, current: &mut SettingsTab, target: SettingsTab, label: &str, p: Palette) {
    let selected = *current == target;
    let fill = if selected {
        Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 36)
    } else {
        Color32::TRANSPARENT
    };
    let text_col = if selected { p.accent } else { p.text_primary };
    let btn = egui::Button::new(RichText::new(label).color(text_col))
        .fill(fill)
        .stroke(if selected {
            egui::Stroke::new(1.0_f32, p.accent)
        } else {
            egui::Stroke::NONE
        })
        .min_size(egui::vec2(ui.available_width(), 38.0));
    if ui.add(btn).clicked() {
        *current = target;
    }
}
