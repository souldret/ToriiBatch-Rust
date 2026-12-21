// language: Rust, file: src/core/settings.rs, target: Windows, Cargo
use crate::core::history::app_data_dir;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use tracing::{debug, error, info, warn};

pub const DEFAULT_TRANSLATOR: &str = "gemini-3.1-flash-lite";
pub const DEFAULT_COLORIZE_MODEL: &str = "muse";

pub const REMOVED_TRANSLATORS: &[(&str, &str)] = &[
    ("gpt-5.6-luna", "gpt-6-luna"),
    ("gpt-5.4", "gpt-6.1-sol"),
    ("gpt-6-sol", "gpt-6.1-sol"),
    ("claude-sonnet-4.6", "claude-sonnet-5.5"),
    ("claude-sonnet-5", "claude-sonnet-5.5"),
    ("gemini-3.6-flash", "gemini-3.8-flash"),
    ("deepseek", "deepseek-v4.1-flash"),
    ("deepseek-v4-flash", "deepseek-v4.1-flash"),
];

pub fn migrate_translator_code(code: &str) -> String {
    let trimmed = code.trim();
    for (old, new) in REMOVED_TRANSLATORS {
        if trimmed == *old {
            return (*new).to_string();
        }
    }
    trimmed.to_string()
}

pub fn default_translator_options() -> Vec<String> {
    [
        "gpt-6-luna",
        "claude-haiku-5.5",
        "deepseek-v4.1-flash",
        "gemini-3.1-flash-lite",
        "grok-4.20",
        "kimi-k2.5",
        "gemini-3-flash",
        "gemini-3.8-flash",
        "gpt-6.1-terra",
        "claude-sonnet-5.5",
        "gpt-6.1-sol",
        "gemini-4-carbon",
        "claude-opus-5.5",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect()
}

pub fn default_language_options() -> Vec<String> {
    [
        "tr", "en", "ja", "ko", "zh-cn", "zh-tw", "de", "fr", "es", "ru", "ar", "pt", "id", "vi",
        "it", "pl", "nl", "th", "hi", "fil",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect()
}

pub fn default_font_options() -> Vec<String> {
    [
        "NotoSans",
        "WildWords",
        "CDXStarstreak",
        "BadComic",
        "MaShanZheng",
        "KomikaJam",
        "Bangers",
        "Edo",
        "RIDIBatang",
        "Bushidoo",
        "Hayah",
        "Itim",
        "MogulIrina",
        "Heroika",
        "Shonen",
        "Kalam",
        "HindSiliguri",
        "ShantellSans",
        "ShantellSansInformal",
        "Vazirmatn",
        "Pretendard",
        "ZenMaruGothic",
        "ChillRound",
        "Cairo",
        "Pangolin",
        "Mansalva",
        "PatrickHand",
        "PoetsenOne",
        "BalsamiqSans",
        "LilitaOne",
        "Estedad",
        "Marhey",
        "GveretLevin",
        "Kodchasan",
        "PoorStory",
        "NanumPenScript",
        "ZCOOLKuaiLe",
        "Chilanka",
        "Agbalumo",
        "Atma",
        "Koulen",
        "YatraOne",
        "AkayaKanadaka",
        "Mogra",
        "AnekOdia",
        "Langar",
        "Kavivanar",
        "AkayaTelivigala",
        "Yaldevi",
        "AnekMalayalam",
        "NotoSerifMyanmar",
        "Phetsarath",
        "KantumruyPro",
        "Eeyek",
        "GuruGomke",
        "MontserratArmenian",
        "FiraGO",
        "Fredoka",
        "AbyssinicaSIL",
        "ScheherazadeNew",
        "Iansui",
        "ALKLife",
        "BPGNinoMtavruli",
        "Baron",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect()
}

pub fn default_colorize_model_options() -> Vec<String> {
    ["local", "muse", "gpt", "grok", "gemini"]
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

pub fn default_model_credit_cost(model: &str) -> f64 {
    match model.trim().to_ascii_lowercase().as_str() {
        "gemini-3.1-flash-lite"
        | "deepseek-v4.1-flash"
        | "gpt-6-luna"
        | "claude-haiku-5.5"
        | "kimi-k2.5"
        | "grok-4.20" => 1.0,
        "gemini-3-flash" | "gemini-3.8-flash" => 1.5,
        "gpt-6.1-terra" | "claude-sonnet-5.5" => 2.0,
        "gpt-6.1-sol" | "gemini-4-carbon" => 3.0,
        "claude-opus-5.5" => 5.0,
        _ => 1.0,
    }
}

pub fn default_model_credit_costs() -> HashMap<String, f64> {
    default_translator_options()
        .into_iter()
        .map(|m| {
            let cost = default_model_credit_cost(&m);
            (m, cost)
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub api_key: String,
    pub byok_provider: String,
    pub byok_key: String,
    pub byok_local_url: String,
    pub byok_fallback: bool,
    pub target_lang: String,
    pub translator: String,
    pub reasoning_effort: String,
    pub font: String,
    pub text_align: String,
    pub stroke_disabled: bool,
    pub min_font_size: Option<u32>,
    pub bubbles_only: bool,
    pub source_langs_whitelist: Vec<String>,
    pub custom_prompt: String,
    pub glossary: String,
    pub use_context_chain: bool,
    pub source_folder: String,
    pub output_folder: String,
    pub keep_original_backup: bool,
    pub keep_inpainted_copy: bool,
    pub resume_mode: bool,
    pub output_image_format: String,
    pub max_concurrent_requests: usize,
    pub theme: String,
    pub check_updates: bool,
    pub auto_sync_catalog: bool,
    pub catalog_last_sync: String,
    pub translator_options: Vec<String>,
    pub language_options: Vec<String>,
    pub font_options: Vec<String>,
    pub colorize_model: String,
    pub colorize_model_options: Vec<String>,
    pub model_credit_costs: HashMap<String, f64>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            byok_provider: "none".to_string(),
            byok_key: String::new(),
            byok_local_url: String::new(),
            byok_fallback: false,
            target_lang: "tr".to_string(),
            translator: DEFAULT_TRANSLATOR.to_string(),
            reasoning_effort: "none".to_string(),
            font: "NotoSans".to_string(),
            text_align: "auto".to_string(),
            stroke_disabled: false,
            min_font_size: None,
            bubbles_only: false,
            source_langs_whitelist: Vec::new(),
            custom_prompt: String::new(),
            glossary: String::new(),
            use_context_chain: true,
            source_folder: String::new(),
            output_folder: String::new(),
            keep_original_backup: true,
            keep_inpainted_copy: false,
            resume_mode: true,
            output_image_format: "png".to_string(),
            max_concurrent_requests: 1,
            theme: "dark".to_string(),
            check_updates: true,
            auto_sync_catalog: true,
            catalog_last_sync: String::new(),
            translator_options: default_translator_options(),
            language_options: default_language_options(),
            font_options: default_font_options(),
            colorize_model: DEFAULT_COLORIZE_MODEL.to_string(),
            colorize_model_options: default_colorize_model_options(),
            model_credit_costs: default_model_credit_costs(),
        }
    }
}

impl AppSettings {
    /// Returns estimated credit cost per translated page (BYOK is flat 1.0 credit/page).
    pub fn estimated_cost_per_page(&self) -> f64 {
        let prov = self.byok_provider.trim().to_ascii_lowercase();
        if !prov.is_empty() && prov != "none" {
            return 1.0;
        }
        self.model_credit_costs
            .get(&self.translator)
            .copied()
            .unwrap_or_else(|| default_model_credit_cost(&self.translator))
    }
    pub fn config_path() -> PathBuf {
        app_data_dir().join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        let mut settings = if path.is_file() {
            match fs::read_to_string(&path) {
                Ok(raw) => match serde_json::from_str::<AppSettings>(&raw) {
                    Ok(parsed) => {
                        debug!("Ayarlar yuklendi: {}", path.display());
                        parsed
                    }
                    Err(e) => {
                        error!("Config JSON okunamadi, varsayilanlar kullaniliyor: {}", e);
                        Self::default()
                    }
                },
                Err(e) => {
                    error!("Config dosyasi okunamadi: {}", e);
                    Self::default()
                }
            }
        } else {
            info!("Kullanici config bulunamadi, varsayilanlar olusturuluyor.");
            Self::default()
        };

        settings.reconcile_catalog();

        // Load secrets from Windows Credential Manager if present
        if let Some(secret) = load_secret("api_key")
            && !secret.is_empty()
        {
            settings.api_key = secret;
        }
        if let Some(secret) = load_secret("byok_key")
            && !secret.is_empty()
        {
            settings.byok_key = secret;
        }

        // Discard un-decryptable Fernet tokens from Python config if keyring didn't have them
        if settings.api_key.starts_with("gAAAAA") {
            settings.api_key.clear();
        }
        if settings.byok_key.starts_with("gAAAAA") {
            settings.byok_key.clear();
        }

        settings
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Config klasoru olusturulamadi: {e}"))?;
        }

        let mut to_write = self.clone();
        if store_secret("api_key", &self.api_key) {
            to_write.api_key.clear();
        }
        if store_secret("byok_key", &self.byok_key) {
            to_write.byok_key.clear();
        }

        let json = serde_json::to_string_pretty(&to_write)
            .map_err(|e| format!("Ayarlar serilestirilemedi: {e}"))?;
        fs::write(&path, json).map_err(|e| format!("Config yazilamadi: {e}"))?;
        info!("Ayarlar kaydedildi: {}", path.display());
        Ok(())
    }

    pub fn reset_to_defaults() -> Result<Self, String> {
        let defaults = Self::default();
        let _ = store_secret("api_key", "");
        let _ = store_secret("byok_key", "");
        defaults.save()?;
        Ok(defaults)
    }

    pub fn reconcile_catalog(&mut self) {
        let default_models = default_translator_options();
        let default_langs = default_language_options();
        let default_fonts = default_font_options();
        let default_color = default_colorize_model_options();

        self.translator_options =
            reconcile_list(&self.translator_options, &default_models, true);
        self.language_options = reconcile_list(&self.language_options, &default_langs, false);
        self.font_options = reconcile_list(&self.font_options, &default_fonts, false);

        let migrated = migrate_translator_code(&self.translator);
        let byok_local = self.byok_provider.eq_ignore_ascii_case("local");
        if migrated.is_empty() {
            self.translator = DEFAULT_TRANSLATOR.to_string();
        } else {
            if !self.translator_options.contains(&migrated) && !byok_local {
                self.translator_options.insert(0, migrated.clone());
            }
            self.translator = migrated;
        }

        let effort = self.reasoning_effort.trim().to_ascii_lowercase();
        self.reasoning_effort = match effort.as_str() {
            "none" | "low" | "medium" | "high" => effort,
            _ => "none".to_string(),
        };

        if let Some(mfs) = self.min_font_size
            && !(6..=100).contains(&mfs)
        {
            self.min_font_size = None;
        }

        if !self.font_options.contains(&self.font) {
            self.font = "NotoSans".to_string();
        }
        if !self.language_options.contains(&self.target_lang) {
            self.target_lang = "tr".to_string();
        }

        self.colorize_model_options = default_color;
        let cm = self.colorize_model.trim().to_ascii_lowercase();
        if self.colorize_model_options.contains(&cm) {
            self.colorize_model = cm;
        } else {
            self.colorize_model = DEFAULT_COLORIZE_MODEL.to_string();
        }

        self.max_concurrent_requests = self.max_concurrent_requests.clamp(1, 4);

        for (model, cost) in default_model_credit_costs() {
            self.model_credit_costs.entry(model).or_insert(cost);
        }
    }
}

fn reconcile_list(current: &[String], defaults: &[String], migrate_models: bool) -> Vec<String> {
    if current.is_empty() {
        return defaults.to_vec();
    }
    let contains_ci = |list: &[String], needle: &str| -> bool {
        list.iter().any(|x| x.eq_ignore_ascii_case(needle))
    };
    let mut cleaned: Vec<String> = Vec::new();
    for item in current {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mapped = if migrate_models {
            migrate_translator_code(trimmed)
        } else {
            trimmed.to_string()
        };
        if !contains_ci(&cleaned, &mapped) {
            cleaned.push(mapped);
        }
    }
    let has_extras = cleaned.iter().any(|x| !contains_ci(defaults, x));
    if has_extras {
        for d in defaults {
            if !contains_ci(&cleaned, d) {
                cleaned.push(d.clone());
            }
        }
        cleaned
    } else {
        defaults.to_vec()
    }
}

fn secret_target(kind: &str) -> &'static str {
    match kind {
        "api_key" => "ToriiBatch/api_key",
        _ => "ToriiBatch/byok_key",
    }
}

pub fn store_secret(kind: &str, value: &str) -> bool {
    let target = secret_target(kind);
    let Ok(entry) = keyring::Entry::new_with_target(target, target, "ToriiBatch") else {
        return false;
    };
    if value.trim().is_empty() {
        let _ = entry.delete_credential();
        return true;
    }
    match entry.set_password(value) {
        Ok(()) => true,
        Err(e) => {
            warn!("Credential Manager yazilamadi ({}): {}", kind, e);
            false
        }
    }
}

pub fn load_secret(kind: &str) -> Option<String> {
    let target = secret_target(kind);
    let entry = keyring::Entry::new_with_target(target, target, "ToriiBatch").ok()?;
    entry.get_password().ok().filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconcile_migrates_old_models_and_keeps_custom() {
        let mut s = AppSettings {
            translator: "gpt-5.4".into(),
            translator_options: vec![
                "gemini-3.1-flash-lite".into(),
                "gpt-5.6-luna".into(),
                "gpt-5.4".into(),
                "claude-sonnet-4.6".into(),
                "deepseek".into(),
                "my-custom-model".into(),
            ],
            font: "GoneFont".into(),
            min_font_size: Some(3),
            reasoning_effort: "invalid".into(),
            ..AppSettings::default()
        };
        s.reconcile_catalog();
        assert_eq!(s.translator, "gpt-6.1-sol");
        assert!(s.translator_options.contains(&"my-custom-model".into()));
        assert!(s.translator_options.contains(&"gpt-6-luna".into()));
        assert!(!s.translator_options.contains(&"gpt-5.4".into()));
        assert_eq!(s.font, "NotoSans");
        assert_eq!(s.min_font_size, None);
        assert_eq!(s.reasoning_effort, "none");
    }
}
