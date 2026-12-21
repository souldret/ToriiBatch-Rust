// language: Rust, file: src/core/catalog_sync.rs, target: Windows, Cargo
use crate::core::settings::{
    AppSettings, default_font_options, default_translator_options, migrate_translator_code,
};
use chrono::Local;
use regex::Regex;
use std::time::Duration;
use tracing::{info, warn};

pub const CATALOG_URL: &str = "https://toriitranslate.com/api";

const FONT_CODE_TO_NAME: &[(&str, &str)] = &[
    ("noto", "NotoSans"),
    ("wildwords", "WildWords"),
    ("cdxstarstreak", "CDXStarstreak"),
    ("badcomic", "BadComic"),
    ("mashanzheng", "MaShanZheng"),
    ("komika", "KomikaJam"),
    ("bangers", "Bangers"),
    ("edo", "Edo"),
    ("ridi", "RIDIBatang"),
    ("bushidoo", "Bushidoo"),
    ("hayah", "Hayah"),
    ("itim", "Itim"),
    ("mogul", "MogulIrina"),
    ("heroika", "Heroika"),
    ("shonen", "Shonen"),
    ("kalam", "Kalam"),
    ("hindsiliguri", "HindSiliguri"),
    ("shantellsans", "ShantellSans"),
    ("shantellsansinformal", "ShantellSansInformal"),
    ("vazirmatn", "Vazirmatn"),
    ("pretendard", "Pretendard"),
    ("zenmarugothic", "ZenMaruGothic"),
    ("chillround", "ChillRound"),
    ("cairo", "Cairo"),
    ("pangolin", "Pangolin"),
    ("mansalva", "Mansalva"),
    ("patrickhand", "PatrickHand"),
    ("poetsenone", "PoetsenOne"),
    ("balsamiqsans", "BalsamiqSans"),
    ("lilitaone", "LilitaOne"),
    ("estedad", "Estedad"),
    ("marhey", "Marhey"),
    ("gveretlevin", "GveretLevin"),
    ("kodchasan", "Kodchasan"),
    ("poorstory", "PoorStory"),
    ("nanumpenscript", "NanumPenScript"),
    ("zcoolkuaile", "ZCOOLKuaiLe"),
    ("chilanka", "Chilanka"),
    ("agbalumo", "Agbalumo"),
    ("atma", "Atma"),
    ("koulen", "Koulen"),
    ("yatraone", "YatraOne"),
    ("akayakanadaka", "AkayaKanadaka"),
    ("mogra", "Mogra"),
    ("anekodia", "AnekOdia"),
    ("langar", "Langar"),
    ("kavivanar", "Kavivanar"),
    ("akayatelivigala", "AkayaTelivigala"),
    ("yaldevi", "Yaldevi"),
    ("anekmalayalam", "AnekMalayalam"),
    ("notoserifmyanmar", "NotoSerifMyanmar"),
    ("phetsarath", "Phetsarath"),
    ("kantumruypro", "KantumruyPro"),
    ("eeyek", "Eeyek"),
    ("gurugomke", "GuruGomke"),
    ("montserratarmenian", "MontserratArmenian"),
    ("firago", "FiraGO"),
    ("fredoka", "Fredoka"),
    ("abyssinicasil", "AbyssinicaSIL"),
    ("scheherazadenew", "ScheherazadeNew"),
    ("iansui", "Iansui"),
    ("alklife", "ALKLife"),
    ("bpgninomtavruli", "BPGNinoMtavruli"),
    ("baron", "Baron"),
];

#[derive(Debug, Clone, Default)]
pub struct CatalogResult {
    pub success: bool,
    pub models: Vec<String>,
    pub fonts: Vec<String>,
    pub languages: Vec<String>,
    pub added_models: Vec<String>,
    pub added_fonts: Vec<String>,
    pub removed_models: Vec<String>,
    pub error: String,
}

fn font_code_to_name(code: &str) -> String {
    let low = code.trim().to_ascii_lowercase();
    for (k, v) in FONT_CODE_TO_NAME {
        if *k == low {
            return (*v).to_string();
        }
    }
    let mut chars = code.trim().chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn extract_options(html: &str, select_id: &str) -> Vec<String> {
    let pattern = format!(
        r#"(?is)<select\b[^>]*\bid=["']{}["'][^>]*>(.*?)</select>"#,
        regex::escape(select_id)
    );
    let Ok(select_re) = Regex::new(&pattern) else {
        return Vec::new();
    };
    let Some(caps) = select_re.captures(html) else {
        return Vec::new();
    };
    let inner = caps.get(1).map(|m| m.as_str()).unwrap_or("");
    let opt_re = Regex::new(r#"(?i)<option\b[^>]*\bvalue=["']([^"']+)["']"#).unwrap();
    let mut values = Vec::new();
    for c in opt_re.captures_iter(inner) {
        let val = c[1].trim().to_string();
        if !val.is_empty() && !values.contains(&val) {
            values.push(val);
        }
    }
    values
}

pub fn parse_model_costs(html: &str) -> std::collections::HashMap<String, f64> {
    let mut costs = std::collections::HashMap::new();
    let pattern = r#"(?is)<select\b[^>]*\bid=["']translator_select["'][^>]*>(.*?)</select>"#;
    let Ok(select_re) = Regex::new(pattern) else {
        return costs;
    };
    let Some(caps) = select_re.captures(html) else {
        return costs;
    };
    let inner = caps.get(1).map(|m| m.as_str()).unwrap_or("");
    let opt_re =
        Regex::new(r#"(?is)<option\b[^>]*\bvalue=["']([^"']+)["'][^>]*>(.*?)</option>"#).unwrap();
    let num_re = Regex::new(r"(?i)(\d+(?:\.\d+)?)\s*(?:credits?|cr\b)").unwrap();
    for c in opt_re.captures_iter(inner) {
        let code = migrate_translator_code(&c[1]);
        let label = &c[2];
        if let Some(nc) = num_re.captures(label)
            && let Ok(val) = nc[1].parse::<f64>()
            && val > 0.0
        {
            costs.insert(code, val);
        }
    }
    costs
}

pub fn parse_languages(html: &str) -> Vec<String> {
    extract_options(html, "target_lang_select")
        .into_iter()
        .map(|s| s.to_ascii_lowercase())
        .collect()
}

pub fn parse_catalog(html: &str) -> (Vec<String>, Vec<String>) {
    let model_codes = extract_options(html, "translator_select");
    let font_codes = extract_options(html, "font_select");

    let mut models = Vec::new();
    for code in model_codes {
        let mapped = migrate_translator_code(&code);
        if !mapped.is_empty() && !models.contains(&mapped) {
            models.push(mapped);
        }
    }

    let mut fonts = Vec::new();
    for code in font_codes {
        let name = font_code_to_name(&code);
        if !name.is_empty() && !fonts.contains(&name) {
            fonts.push(name);
        }
    }

    (models, fonts)
}

fn merge_catalog(
    current: &[String],
    remote: &[String],
    defaults: &[String],
) -> (Vec<String>, Vec<String>, Vec<String>) {
    if remote.is_empty() {
        return (current.to_vec(), Vec::new(), Vec::new());
    }

    let remote_migrated: Vec<String> = remote.iter().map(|s| migrate_translator_code(s)).collect();
    let contains_ci = |list: &[String], needle: &str| -> bool {
        list.iter().any(|x| x.eq_ignore_ascii_case(needle))
    };
    let custom: Vec<String> = current
        .iter()
        .filter(|item| {
            !item.is_empty()
                && !contains_ci(defaults, item)
                && !contains_ci(&remote_migrated, item)
        })
        .cloned()
        .collect();

    let mut merged = remote_migrated.clone();
    merged.extend(custom);

    let added: Vec<String> = remote_migrated
        .iter()
        .filter(|item| !contains_ci(current, item))
        .cloned()
        .collect();
    let removed: Vec<String> = current
        .iter()
        .filter(|item| contains_ci(defaults, item) && !contains_ci(&remote_migrated, item))
        .cloned()
        .collect();

    (merged, added, removed)
}

pub async fn fetch_catalog_html(url: &str) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("ToriiBatch-Rust/1.1 (catalog sync)")
        .build()
        .map_err(|e| format!("HTTP istemci olusturulamadi: {e}"))?;

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Katalog indirilemedi: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Katalog HTTP {}", resp.status().as_u16()));
    }
    resp.text()
        .await
        .map_err(|e| format!("Katalog okunamadi: {e}"))
}

pub async fn sync_catalog(settings: &mut AppSettings, url: &str) -> CatalogResult {
    let mut res = CatalogResult::default();
    let html = match fetch_catalog_html(url).await {
        Ok(h) => h,
        Err(e) => {
            warn!("Torii katalogu alinamadi, mevcut liste korunuyor: {}", e);
            res.error = e;
            return res;
        }
    };
    let (remote_models, remote_fonts) = parse_catalog(&html);
    let remote_langs = parse_languages(&html);
    let parsed_costs = parse_model_costs(&html);
    for (k, v) in parsed_costs {
        settings.model_credit_costs.insert(k, v);
    }

    if remote_models.len() < 3 {
        res.error = "API katalogu beklenenden kisa".to_string();
        warn!(
            "Torii katalogu ayristirilamadi ({} model), mevcut liste korunuyor.",
            remote_models.len()
        );
        return res;
    }

    let default_models = default_translator_options();
    let default_fonts = default_font_options();

    let (models, added_models, removed_models) =
        merge_catalog(&settings.translator_options, &remote_models, &default_models);
    let (fonts, added_fonts, _) =
        merge_catalog(&settings.font_options, &remote_fonts, &default_fonts);

    // Keep pinned popular languages first, append any newly supported Torii languages
    let mut langs = settings.language_options.clone();
    for lang in remote_langs {
        if !lang.is_empty() && !langs.contains(&lang) {
            langs.push(lang);
        }
    }

    let orig_selected = settings.translator.trim().to_string();
    let selected = migrate_translator_code(&orig_selected);
    if !selected.is_empty()
        && !models.contains(&selected)
        && !remote_models.contains(&selected)
        && (default_models.contains(&orig_selected)
            || default_models.contains(&selected)
            || removed_models.contains(&orig_selected)
            || removed_models.contains(&selected))
        && let Some(first) = models.first().or_else(|| remote_models.first())
    {
        settings.translator = first.clone();
    }

    settings.translator_options = models.clone();
    settings.font_options = fonts.clone();
    settings.language_options = langs.clone();
    settings.catalog_last_sync = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let _ = settings.save();

    info!(
        "Torii katalogu guncellendi: {} model, {} font, {} dil ({} yeni model, {} yeni font).",
        models.len(),
        fonts.len(),
        langs.len(),
        added_models.len(),
        added_fonts.len()
    );

    res.success = true;
    res.models = models;
    res.fonts = fonts;
    res.languages = langs;
    res.added_models = added_models;
    res.added_fonts = added_fonts;
    res.removed_models = removed_models;
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_select_options() {
        let html = r#"
            <select id="translator_select">
                <option value="gpt-6-luna">GPT-6 Luna</option>
                <option value="gemini-3.1-flash-lite">Gemini 3.1 Flash Lite</option>
                <option value="claude-sonnet-5.5">Claude Sonnet 5.5</option>
            </select>
            <select id="font_select">
                <option value="noto">Noto</option>
                <option value="wildwords">WildWords</option>
                <option value="newcoolfont">NewCoolFont</option>
            </select>
        "#;
        let (models, fonts) = parse_catalog(html);
        assert_eq!(models, vec!["gpt-6-luna", "gemini-3.1-flash-lite", "claude-sonnet-5.5"]);
        assert_eq!(fonts, vec!["NotoSans", "WildWords", "Newcoolfont"]);
    }
}
