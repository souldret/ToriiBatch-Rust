// language: Rust, file: src/core/api_client.rs, target: Windows, Cargo
use rand::Rng;
use reqwest::header::HeaderMap;
use reqwest::multipart::{Form, Part};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use tracing::{debug, error, info, warn};

pub const BASE_URL: &str = "https://api.toriitranslate.com";

const MAX_RETRY_RATE: usize = 5;
const MAX_RETRY_NETWORK: usize = 3;
const BACKOFF_BASE_SECS: f64 = 1.0;
const BACKOFF_MULTIPLIER: f64 = 2.0;
const JITTER_MAX_SECS: f64 = 0.5;
const MAX_RETRY_AFTER_SECS: f64 = 60.0;
const MIN_REQUEST_INTERVAL: Duration = Duration::from_secs(1);

pub const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;
pub const MAX_CONTEXT_CHARS: usize = 10_000;
pub const MAX_CUSTOM_PROMPT_CHARS: usize = 2_000;
pub const MAX_GLOSSARY_CHARS: usize = 12_000;
pub const MAX_COLORIZE_PROMPT_CHARS: usize = 2_100;
pub const MIN_FONT_SIZE_MIN: u32 = 6;
pub const MIN_FONT_SIZE_MAX: u32 = 100;
pub const DEFAULT_TRANSLATOR: &str = "gemini-3.1-flash-lite";
pub const DEFAULT_COLORIZE_MODEL: &str = "muse";

pub const COLORIZE_MODELS: &[&str] = &["local", "muse", "gpt", "grok", "gemini"];
pub const REASONING_EFFORTS: &[&str] = &["none", "low", "medium", "high"];
pub const TEXT_ALIGNS: &[&str] = &["auto", "left", "center", "right"];
pub const BYOK_PROVIDERS: &[&str] = &[
    "openai",
    "openrouter",
    "google",
    "anthropic",
    "deepseek",
    "xai",
    "local",
];
pub const USAGE_SCOPES: &[&str] = &["key", "api", "account"];

const FONT_NAME_TO_CODE: &[(&str, &str)] = &[
    ("notosans", "noto"),
    ("wildwords", "wildwords"),
    ("cdxstarstreak", "cdxstarstreak"),
    ("badcomic", "badcomic"),
    ("mashanzheng", "mashanzheng"),
    ("komikajam", "komika"),
    ("bangers", "bangers"),
    ("edo", "edo"),
    ("ridibatang", "ridi"),
    ("bushidoo", "bushidoo"),
    ("hayah", "hayah"),
    ("itim", "itim"),
    ("mogulirina", "mogul"),
    ("heroika", "heroika"),
    ("shonen", "shonen"),
    ("kalam", "kalam"),
    ("hindsiliguri", "hindsiliguri"),
    ("shantellsans", "shantellsans"),
    ("shantellsansinformal", "shantellsansinformal"),
    ("vazirmatn", "vazirmatn"),
    ("pretendard", "pretendard"),
    ("zenmarugothic", "zenmarugothic"),
    ("chillround", "chillround"),
    ("cairo", "cairo"),
    ("pangolin", "pangolin"),
    ("mansalva", "mansalva"),
    ("patrickhand", "patrickhand"),
    ("poetsenone", "poetsenone"),
    ("balsamiqsans", "balsamiqsans"),
    ("lilitaone", "lilitaone"),
    ("estedad", "estedad"),
    ("marhey", "marhey"),
    ("gveretlevin", "gveretlevin"),
    ("kodchasan", "kodchasan"),
    ("poorstory", "poorstory"),
    ("nanumpenscript", "nanumpenscript"),
    ("zcoolkuaile", "zcoolkuaile"),
    ("chilanka", "chilanka"),
    ("agbalumo", "agbalumo"),
    ("atma", "atma"),
    ("koulen", "koulen"),
    ("yatraone", "yatraone"),
    ("akayakanadaka", "akayakanadaka"),
    ("mogra", "mogra"),
    ("anekodia", "anekodia"),
    ("langar", "langar"),
    ("kavivanar", "kavivanar"),
    ("akayatelivigala", "akayatelivigala"),
    ("yaldevi", "yaldevi"),
    ("anekmalayalam", "anekmalayalam"),
    ("notoserifmyanmar", "notoserifmyanmar"),
    ("phetsarath", "phetsarath"),
    ("kantumruypro", "kantumruypro"),
    ("eeyek", "eeyek"),
    ("gurugomke", "gurugomke"),
    ("montserratarmenian", "montserratarmenian"),
    ("firago", "firago"),
    ("fredoka", "fredoka"),
    ("abyssinicasil", "abyssinicasil"),
    ("scheherazadenew", "scheherazadenew"),
    ("iansui", "iansui"),
    ("alklife", "alklife"),
    ("bpgninomtavruli", "bpgninomtavruli"),
    ("baron", "baron"),
];

pub fn content_type_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("avif") => "image/avif",
        _ => "application/octet-stream",
    }
}

pub fn resolve_font_code(font: &str) -> String {
    let key: String = font
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| !matches!(c, ' ' | '_' | '-'))
        .collect();
    for (k, v) in FONT_NAME_TO_CODE {
        if *k == key {
            return (*v).to_string();
        }
    }
    font.trim().to_ascii_lowercase()
}

pub fn normalize_context(context: Option<&str>) -> String {
    let Some(raw) = context else {
        return "None".to_string();
    };
    if raw.trim().is_empty() {
        return "None".to_string();
    }
    let char_count = raw.chars().count();
    if char_count <= MAX_CONTEXT_CHARS {
        raw.to_string()
    } else {
        raw.chars().skip(char_count - MAX_CONTEXT_CHARS).collect()
    }
}

pub fn normalize_lang_list_str(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.replace(';', ",").split(',') {
        let code = part.trim().to_ascii_lowercase();
        if !code.is_empty() && !out.contains(&code) {
            out.push(code);
        }
    }
    out
}

pub fn normalize_lang_list(items: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for item in items {
        for code in normalize_lang_list_str(item) {
            if !out.contains(&code) {
                out.push(code);
            }
        }
    }
    out
}

fn colorize_byok_field(model: &str) -> Option<&'static str> {
    match model {
        "muse" | "gpt" => Some("x-byok-openrouter"),
        "grok" => Some("x-byok-xai"),
        "gemini" => Some("x-byok-google"),
        _ => None,
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct ApiResult {
    pub success: bool,
    pub status: Option<i32>,
    pub image_b64: Option<String>,
    pub inpainted_b64: Option<String>,
    pub context: String,
    pub text: Value,
    pub credits_remaining: Option<f64>,
    pub metadata: Option<Value>,
    pub data: Option<Value>,
    pub error: Option<String>,
}

impl ApiResult {
    pub fn err(msg: impl Into<String>, status: Option<i32>) -> Self {
        Self {
            success: false,
            status,
            image_b64: None,
            inpainted_b64: None,
            context: "None".to_string(),
            text: Value::Array(Vec::new()),
            credits_remaining: None,
            metadata: None,
            data: None,
            error: Some(msg.into()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct TranslateParams {
    pub target_lang: String,
    pub translator: String,
    pub font: String,
    pub text_align: String,
    pub stroke_disabled: bool,
    pub min_font_size: Option<u32>,
    pub bubbles_only: bool,
    pub custom_prompt: String,
    pub glossary: String,
    pub context: Option<String>,
    pub use_context: bool,
    pub reasoning_effort: Option<String>,
    pub source_langs_whitelist: Vec<String>,
}

#[derive(Clone)]
pub struct ToriiApiClient {
    api_key: String,
    byok_provider: Option<String>,
    byok_key: Option<String>,
    byok_local_url: Option<String>,
    byok_fallback: bool,
    http: reqwest::Client,
    last_request: Arc<Mutex<Option<Instant>>>,
}

impl ToriiApiClient {
    pub fn new(
        api_key: impl Into<String>,
        byok_provider: Option<&str>,
        byok_key: Option<&str>,
        byok_local_url: Option<&str>,
        byok_fallback: bool,
    ) -> Self {
        let provider = byok_provider
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty() && s != "none");

        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(300))
            .pool_idle_timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(10)
            .user_agent("ToriiBatch-Rust/1.0")
            .build()
            .expect("reqwest Client build failed");

        Self {
            api_key: api_key.into().trim().to_string(),
            byok_provider: provider,
            byok_key: byok_key.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
            byok_local_url: byok_local_url
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            byok_fallback,
            http,
            last_request: Arc::new(Mutex::new(None)),
        }
    }

    pub fn from_settings(s: &crate::core::settings::AppSettings) -> Self {
        Self::new(
            &s.api_key,
            Some(&s.byok_provider),
            Some(&s.byok_key),
            Some(&s.byok_local_url),
            s.byok_fallback,
        )
    }

    pub fn byok_error(&self) -> Option<String> {
        let provider = self.byok_provider.as_deref()?;
        if !BYOK_PROVIDERS.contains(&provider) {
            return Some(format!("Bilinmeyen BYOK saglayicisi: {provider}"));
        }
        if provider == "local" {
            let Some(url) = self.byok_local_url.as_deref() else {
                return Some(
                    "Yerel (self-hosted) BYOK icin Base URL (x-byok-local-url) zorunludur.".into(),
                );
            };
            let low = url.to_ascii_lowercase();
            if !low.starts_with("http://") && !low.starts_with("https://") {
                return Some(
                    "Yerel BYOK Base URL'si http:// veya https:// ile baslamalidir.".into(),
                );
            }
            return None;
        }
        if self.byok_key.is_none() {
            return Some(format!(
                "BYOK saglayicisi '{provider}' icin API anahtari girilmedi."
            ));
        }
        None
    }

    fn apply_byok(&self, mut form: Form) -> Form {
        if self.byok_provider.is_none() || self.byok_error().is_some() {
            return form;
        }
        if let Some(provider) = &self.byok_provider {
            if let Some(key) = &self.byok_key {
                form = form.text(format!("x-byok-{provider}"), key.clone());
            }
            if provider == "local"
                && let Some(url) = &self.byok_local_url
            {
                form = form.text("x-byok-local-url", url.clone());
            }
            form = form.text(
                "x-byok-fallback",
                if self.byok_fallback { "true" } else { "false" },
            );
        }
        form
    }

    async fn throttle(&self) {
        let mut guard = self.last_request.lock().await;
        if let Some(prev) = *guard {
            let elapsed = prev.elapsed();
            if elapsed < MIN_REQUEST_INTERVAL {
                let wait = MIN_REQUEST_INTERVAL - elapsed;
                debug!("Rate limit throttle: {:.3} sn bekleniyor.", wait.as_secs_f64());
                tokio::time::sleep(wait).await;
            }
        }
        *guard = Some(Instant::now());
    }

    fn jitter_secs() -> f64 {
        let mut rng = rand::rng();
        rng.random_range(0.0..JITTER_MAX_SECS)
    }

    fn retry_after_secs(headers: &HeaderMap) -> Option<f64> {
        let raw = headers.get("retry-after")?.to_str().ok()?;
        let secs: f64 = raw.trim().parse().ok()?;
        if secs < 0.0 {
            return None;
        }
        Some(secs.min(MAX_RETRY_AFTER_SECS))
    }

    fn credits_from_headers(headers: &HeaderMap) -> Option<f64> {
        let raw = headers
            .get("credits")
            .or_else(|| headers.get("x-credits"))?
            .to_str()
            .ok()?
            .trim();
        if raw.is_empty() {
            return None;
        }
        raw.parse::<f64>().ok()
    }

    fn detail_from_body(body: Option<&Value>) -> String {
        let Some(v) = body else {
            return String::new();
        };
        if let Some(obj) = v.as_object() {
            let detail = obj
                .get("detail")
                .or_else(|| obj.get("message"))
                .or_else(|| obj.get("error"))
                .unwrap_or(v);
            if let Some(arr) = detail.as_array() {
                let parts: Vec<String> = arr
                    .iter()
                    .map(|item| {
                        item.as_object()
                            .and_then(|o| o.get("msg"))
                            .and_then(|m| m.as_str())
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| item.to_string())
                    })
                    .collect();
                return parts.join("; ");
            }
            if let Some(inner) = detail.as_object()
                && let Some(msg) = inner
                    .get("message")
                    .or_else(|| inner.get("detail"))
                    .or_else(|| inner.get("error"))
            {
                return msg
                    .as_str()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| msg.to_string());
            }
            if let Some(s) = detail.as_str() {
                return s.to_string();
            }
            return detail.to_string();
        }
        let s = v.to_string();
        s.chars().take(500).collect()
    }

    pub fn finish_request(
        &self,
        status: i32,
        body: Option<Value>,
        headers: &HeaderMap,
    ) -> ApiResult {
        let mut credits_remaining = Self::credits_from_headers(headers);
        let header_failed = headers
            .get("success")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim().eq_ignore_ascii_case("false"))
            .unwrap_or(false);

        if status == 200
            && let Some(ref b) = body
            && !header_failed
        {
            if b.get("success").and_then(|v| v.as_bool()) == Some(false) {
                let msg = Self::detail_from_body(Some(b));
                let mut err = ApiResult::err(
                    if msg.is_empty() {
                        "API istegi basarisiz.".to_string()
                    } else {
                        msg
                    },
                    Some(status),
                );
                err.credits_remaining = credits_remaining;
                return err;
            }

            let image = b.get("image").and_then(|v| v.as_str()).map(|s| s.to_string());
            let inpainted = b
                .get("inpainted")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let context = normalize_context(b.get("context").and_then(|v| v.as_str()));
            let text = if b.is_object() {
                b.get("text").cloned().unwrap_or(Value::Array(Vec::new()))
            } else {
                b.clone()
            };
            let metadata = b.get("metadata").filter(|v| v.is_object()).cloned();

            if credits_remaining.is_none()
                && let Some(obj) = b.as_object()
            {
                let raw = obj.get("credits").or_else(|| obj.get("balance"));
                if let Some(val) = raw {
                    credits_remaining = val
                        .as_f64()
                        .or_else(|| val.as_str().and_then(|s| s.parse::<f64>().ok()));
                }
            }

            return ApiResult {
                success: true,
                status: Some(status),
                image_b64: image,
                inpainted_b64: inpainted,
                context,
                text,
                credits_remaining,
                metadata,
                data: body,
                error: None,
            };
        }

        let detail = Self::detail_from_body(body.as_ref());
        let suffix = if detail.is_empty() {
            String::new()
        } else {
            format!(": {detail}")
        };

        let msg = match status {
            200 => {
                if detail.is_empty() {
                    "API yaniti okunamadi.".to_string()
                } else {
                    format!("API istegi basarisiz{suffix}")
                }
            }
            401 | 403 => format!("API anahtari gecersiz veya yetkisiz (HTTP {status}){suffix}"),
            402 => format!("Yetersiz kredi (HTTP 402){suffix}"),
            413 => format!("Dosya cok buyuk (HTTP 413; sinir 50 MB / 100 MP){suffix}"),
            400 | 422 => format!("Dogrulama hatasi (HTTP {status}){suffix}"),
            429 | 503 => format!(
                "Rate limit veya servis gecici kapali (HTTP {status}), max deneme asildi."
            ),
            -1 => "Ag baglanti hatasi: sunucuya ulasilamadi.".to_string(),
            _ => format!("Beklenmeyen hata (HTTP {status}){suffix}"),
        };

        let mut err = ApiResult::err(msg, Some(status));
        err.credits_remaining = credits_remaining;
        err
    }

    async fn read_body(resp: reqwest::Response) -> Result<Option<Value>, reqwest::Error> {
        let bytes = resp.bytes().await?;
        if bytes.is_empty() {
            return Ok(None);
        }
        let text = String::from_utf8_lossy(&bytes);
        match serde_json::from_str::<Value>(&text) {
            Ok(v) => Ok(Some(v)),
            Err(_) => {
                let snippet: String = text.trim().chars().take(500).collect();
                Ok(Some(json!({ "detail": snippet })))
            }
        }
    }

    async fn send_with_retry<F>(
        &self,
        mut build_request: F,
        is_rate_sensitive: bool,
    ) -> (i32, Option<Value>, HeaderMap)
    where
        F: FnMut(&reqwest::Client) -> reqwest::RequestBuilder,
    {
        let max_rate = if is_rate_sensitive { MAX_RETRY_RATE } else { 2 };
        let mut rate_attempt = 0usize;
        let mut net_attempt = 0usize;

        loop {
            self.throttle().await;
            let req = build_request(&self.http)
                .bearer_auth(&self.api_key);

            match req.send().await {
                Ok(resp) => {
                    let status = resp.status().as_u16() as i32;
                    let headers = resp.headers().clone();

                    if status == 429 || status == 503 {
                        rate_attempt += 1;
                        if rate_attempt >= max_rate {
                            let body = Self::read_body(resp).await.ok().flatten();
                            warn!("Rate limit/503: max deneme aşıldı.");
                            return (status, body, headers);
                        }
                        let base_wait = Self::retry_after_secs(&headers).unwrap_or_else(|| {
                            BACKOFF_BASE_SECS * BACKOFF_MULTIPLIER.powi((rate_attempt - 1) as i32)
                        });
                        let wait = base_wait + Self::jitter_secs();
                        info!(
                            "HTTP {} alındı, {}/{} deneme, {:.2} sn bekleniyor.",
                            status, rate_attempt, max_rate, wait
                        );
                        tokio::time::sleep(Duration::from_secs_f64(wait)).await;
                        continue;
                    }

                    match Self::read_body(resp).await {
                        Ok(body) => {
                            if status != 200 {
                                warn!("HTTP {}: {:?}", status, body);
                            }
                            return (status, body, headers);
                        }
                        Err(e) => {
                            // Mid-stream network disconnect while reading body → retry
                            net_attempt += 1;
                            if net_attempt >= MAX_RETRY_NETWORK {
                                error!("Yanıt gövdesi okunamadı, max deneme aşıldı: {}", e);
                                return (-1, None, HeaderMap::new());
                            }
                            let wait = BACKOFF_BASE_SECS
                                * BACKOFF_MULTIPLIER.powi((net_attempt - 1) as i32)
                                + Self::jitter_secs();
                            warn!(
                                "Yanıt okuma hatası ({}), {}/{} deneme, {:.2} sn sonra yeniden denenecek.",
                                e, net_attempt, MAX_RETRY_NETWORK, wait
                            );
                            tokio::time::sleep(Duration::from_secs_f64(wait)).await;
                        }
                    }
                }
                Err(e) => {
                    net_attempt += 1;
                    if net_attempt >= MAX_RETRY_NETWORK {
                        error!("Network hatasi, max deneme asildi: {}", e);
                        return (-1, None, HeaderMap::new());
                    }
                    let wait = BACKOFF_BASE_SECS
                        * BACKOFF_MULTIPLIER.powi((net_attempt - 1) as i32)
                        + Self::jitter_secs();
                    warn!(
                        "Network hatasi ({}), {}/{} deneme, {:.2} sn sonra yeniden denenecek.",
                        e, net_attempt, MAX_RETRY_NETWORK, wait
                    );
                    tokio::time::sleep(Duration::from_secs_f64(wait)).await;
                }
            }
        }
    }

    fn read_image(path: &Path) -> Result<Vec<u8>, String> {
        if !path.is_file() {
            return Err(format!("Dosya bulunamadi: {}", path.display()));
        }
        let meta = fs::metadata(path).map_err(|e| format!("Dosya okunamadi: {e}"))?;
        let size = meta.len();
        if size == 0 {
            return Err(format!(
                "Dosya bos: {}",
                path.file_name().and_then(|n| n.to_str()).unwrap_or("")
            ));
        }
        if size > MAX_FILE_BYTES {
            return Err(format!(
                "Dosya cok buyuk ({:.1} MB); API siniri 50 MB.",
                size as f64 / (1024.0 * 1024.0)
            ));
        }
        fs::read(path).map_err(|e| format!("Dosya okunamadi: {e}"))
    }

    // ------------------------------------------------------------------
    // Public API endpoints
    // ------------------------------------------------------------------

    pub async fn translate_image(&self, image_path: &Path, params: &TranslateParams) -> ApiResult {
        let image_bytes = match Self::read_image(image_path) {
            Ok(b) => b,
            Err(e) => return ApiResult::err(e, None),
        };
        let target_lang = params.target_lang.trim();
        if target_lang.is_empty() {
            return ApiResult::err("Hedef dil (target_lang) bos olamaz.", None);
        }
        if let Some(byok_err) = self.byok_error() {
            return ApiResult::err(byok_err, None);
        }

        let translator = {
            let t = params.translator.trim();
            if t.is_empty() { DEFAULT_TRANSLATOR } else { t }
        };
        let align = {
            let a = params.text_align.trim().to_ascii_lowercase();
            if TEXT_ALIGNS.contains(&a.as_str()) {
                a
            } else {
                "auto".to_string()
            }
        };
        let effort = params
            .reasoning_effort
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| REASONING_EFFORTS.contains(&s.as_str()) && s != "none");
        let whitelist = normalize_lang_list(&params.source_langs_whitelist);
        let mfs = params
            .min_font_size
            .filter(|&v| (MIN_FONT_SIZE_MIN..=MIN_FONT_SIZE_MAX).contains(&v));
        let prompt: String = params
            .custom_prompt
            .trim()
            .chars()
            .take(MAX_CUSTOM_PROMPT_CHARS)
            .collect();
        let glossary: String = params
            .glossary
            .trim()
            .chars()
            .take(MAX_GLOSSARY_CHARS)
            .collect();
        let ctx = normalize_context(params.context.as_deref());
        let font_code = resolve_font_code(if params.font.trim().is_empty() {
            "NotoSans"
        } else {
            &params.font
        });
        let file_name = image_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("page.png")
            .to_string();
        let mime = content_type_for(image_path);
        let url = format!("{BASE_URL}/api/v2/upload");

        debug!("translate_image: {} -> {} ({})", file_name, target_lang, translator);

        let (status, body, headers) = self
            .send_with_retry(
                |client| {
                    let part = Part::bytes(image_bytes.clone())
                        .file_name(file_name.clone())
                        .mime_str(mime)
                        .expect("valid mime");
                    let mut form = Form::new()
                        .part("file", part)
                        .text("target_lang", target_lang.to_string())
                        .text("translator", translator.to_string())
                        .text("font", font_code.clone())
                        .text("text_align", align.clone())
                        .text(
                            "stroke_disabled",
                            if params.stroke_disabled { "true" } else { "false" },
                        )
                        .text(
                            "bubbles_only",
                            if params.bubbles_only { "true" } else { "false" },
                        );
                    if let Some(ref eff) = effort {
                        form = form.text("reasoning_effort", eff.clone());
                    }
                    if !whitelist.is_empty() {
                        form = form.text(
                            "source_langs_whitelist",
                            serde_json::to_string(&whitelist).unwrap_or_default(),
                        );
                    }
                    if params.use_context {
                        form = form.text("context", ctx.clone());
                    }
                    if let Some(v) = mfs {
                        form = form.text("min_font_size", v.to_string());
                    }
                    if !prompt.is_empty() {
                        form = form.text("custom_prompt", prompt.clone());
                    }
                    if !glossary.is_empty() {
                        form = form.text("glossary", glossary.clone());
                    }
                    form = self.apply_byok(form);
                    client.post(&url).multipart(form)
                },
                true,
            )
            .await;

        let mut res = self.finish_request(status, body, &headers);
        if res.success && res.image_b64.is_none() {
            res = ApiResult::err("API yanitinda cevrilmis gorsel yok.", Some(status));
        }
        if res.success
            && let Some(meta) = &res.metadata
            && let Some(fb) = meta.get("fallback_model").and_then(|v| v.as_str())
        {
            let reason = meta
                .get("fallback_reason")
                .and_then(|v| v.as_str())
                .unwrap_or("?");
            info!("BYOK basarisiz oldu, Torii modeli kullanildi: {} ({})", fb, reason);
        }
        res
    }

    /// Translates raw text strings via POST /api/v2/upload (`texts` JSON array).
    pub async fn translate_texts(
        &self,
        texts: &[String],
        params: &TranslateParams,
    ) -> ApiResult {
        if texts.is_empty() {
            return ApiResult::err("Çevrilecek en az bir metin gerekli.", None);
        }
        let target_lang = params.target_lang.trim();
        if target_lang.is_empty() {
            return ApiResult::err("Hedef dil (target_lang) boş olamaz.", None);
        }
        if let Some(byok_err) = self.byok_error() {
            return ApiResult::err(byok_err, None);
        }

        let translator = {
            let t = params.translator.trim();
            if t.is_empty() { DEFAULT_TRANSLATOR } else { t }
        };
        let effort = params
            .reasoning_effort
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| REASONING_EFFORTS.contains(&s.as_str()) && s != "none");
        let prompt: String = params
            .custom_prompt
            .trim()
            .chars()
            .take(MAX_CUSTOM_PROMPT_CHARS)
            .collect();
        let glossary: String = params
            .glossary
            .trim()
            .chars()
            .take(MAX_GLOSSARY_CHARS)
            .collect();
        let ctx = normalize_context(params.context.as_deref());
        let texts_json = serde_json::to_string(texts).unwrap_or_else(|_| "[]".to_string());
        let url = format!("{BASE_URL}/api/v2/upload");

        let (status, body, headers) = self
            .send_with_retry(
                |client| {
                    let mut form = Form::new()
                        .text("texts", texts_json.clone())
                        .text("target_lang", target_lang.to_string())
                        .text("translator", translator.to_string());
                    if let Some(ref eff) = effort {
                        form = form.text("reasoning_effort", eff.clone());
                    }
                    if params.use_context {
                        form = form.text("context", ctx.clone());
                    }
                    if !prompt.is_empty() {
                        form = form.text("custom_prompt", prompt.clone());
                    }
                    if !glossary.is_empty() {
                        form = form.text("glossary", glossary.clone());
                    }
                    form = self.apply_byok(form);
                    client.post(&url).multipart(form)
                },
                true,
            )
            .await;

        self.finish_request(status, body, &headers)
    }

    pub async fn get_credits(&self) -> Result<f64, String> {
        let url = format!("{BASE_URL}/api/credits");
        let (status, body, headers) = self
            .send_with_retry(|client| client.get(&url), false)
            .await;
        let res = self.finish_request(status, body.clone(), &headers);
        if !res.success {
            return Err(res.error.unwrap_or_else(|| format!("HTTP {status}")));
        }
        if let Some(obj) = body.as_ref().and_then(|v| v.as_object()) {
            for key in ["credits", "balance", "remaining"] {
                if let Some(v) = obj.get(key)
                    && let Some(num) = v
                        .as_f64()
                        .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
                {
                    return Ok(num);
                }
            }
        }
        res.credits_remaining
            .ok_or_else(|| "Kredi yaniti ayristirilamadi.".to_string())
    }

    pub async fn ocr_image(&self, image_path: &Path) -> ApiResult {
        let image_bytes = match Self::read_image(image_path) {
            Ok(b) => b,
            Err(e) => return ApiResult::err(e, None),
        };
        let file_name = image_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("page.png")
            .to_string();
        let mime = content_type_for(image_path);
        let url = format!("{BASE_URL}/api/v2/ocr");

        let (status, body, headers) = self
            .send_with_retry(
                |client| {
                    let part = Part::bytes(image_bytes.clone())
                        .file_name(file_name.clone())
                        .mime_str(mime)
                        .expect("valid mime");
                    client.post(&url).multipart(Form::new().part("file", part))
                },
                true,
            )
            .await;

        let mut res = self.finish_request(status, body.clone(), &headers);
        if res.success
            && let Some(b) = body
        {
            if b.is_array() {
                res.text = b.clone();
                res.data = Some(b);
            } else if let Some(arr) = b.get("text").filter(|v| v.is_array()) {
                res.text = arr.clone();
                res.data = Some(arr.clone());
            }
        }
        res
    }

    pub async fn inpaint_image(&self, image_path: &Path, mask_path: &Path) -> ApiResult {
        let image_bytes = match Self::read_image(image_path) {
            Ok(b) => b,
            Err(e) => return ApiResult::err(e, None),
        };
        let mask_bytes = match Self::read_image(mask_path) {
            Ok(b) => b,
            Err(e) => return ApiResult::err(format!("Maske: {e}"), None),
        };
        let img_name = image_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("image.png")
            .to_string();
        let mask_name = mask_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("mask.png")
            .to_string();
        let img_mime = content_type_for(image_path);
        let mask_mime = content_type_for(mask_path);
        let url = format!("{BASE_URL}/api/inpaint");

        let (status, body, headers) = self
            .send_with_retry(
                |client| {
                    let p_img = Part::bytes(image_bytes.clone())
                        .file_name(img_name.clone())
                        .mime_str(img_mime)
                        .expect("valid mime");
                    let p_mask = Part::bytes(mask_bytes.clone())
                        .file_name(mask_name.clone())
                        .mime_str(mask_mime)
                        .expect("valid mime");
                    client
                        .post(&url)
                        .multipart(Form::new().part("image", p_img).part("mask", p_mask))
                },
                true,
            )
            .await;

        self.finish_request(status, body, &headers)
    }

    pub async fn typeset_image(
        &self,
        image_path: &Path,
        text_boxes: &[Value],
        font: &str,
        min_font_size: Option<u32>,
        stroke_disabled: bool,
    ) -> ApiResult {
        if text_boxes.is_empty() {
            return ApiResult::err("Typeset icin en az bir metin kutusu gerekli.", None);
        }
        if text_boxes.len() > 500 {
            return ApiResult::err("Typeset en fazla 500 metin kutusu kabul eder.", None);
        }
        let mut total_chars = 0usize;
        for b in text_boxes {
            let text = b.get("text").and_then(|v| v.as_str()).unwrap_or("");
            let len = text.chars().count();
            if len > 5000 {
                return ApiResult::err("Bir metin kutusu en fazla 5.000 karakter olabilir.", None);
            }
            total_chars += len;
        }
        if total_chars > 20_000 {
            return ApiResult::err("Typeset toplam metni en fazla 20.000 karakter olabilir.", None);
        }

        let image_bytes = match Self::read_image(image_path) {
            Ok(b) => b,
            Err(e) => return ApiResult::err(e, None),
        };
        let payload = serde_json::to_string(text_boxes).unwrap_or_else(|_| "[]".to_string());
        let font_code = resolve_font_code(if font.trim().is_empty() { "NotoSans" } else { font });
        let mfs = min_font_size.filter(|&v| (MIN_FONT_SIZE_MIN..=MIN_FONT_SIZE_MAX).contains(&v));
        let file_name = image_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("clean.png")
            .to_string();
        let mime = content_type_for(image_path);
        let url = format!("{BASE_URL}/api/typeset");

        let (status, body, headers) = self
            .send_with_retry(
                |client| {
                    let part = Part::bytes(image_bytes.clone())
                        .file_name(file_name.clone())
                        .mime_str(mime)
                        .expect("valid mime");
                    let mut form = Form::new()
                        .part("file", part)
                        .text("text_boxes", payload.clone())
                        .text("font", font_code.clone())
                        .text(
                            "stroke_disabled",
                            if stroke_disabled { "true" } else { "false" },
                        );
                    if let Some(v) = mfs {
                        form = form.text("min_font_size", v.to_string());
                    }
                    client.post(&url).multipart(form)
                },
                true,
            )
            .await;

        self.finish_request(status, body, &headers)
    }

    pub async fn colorize_image(
        &self,
        image_path: &Path,
        model: &str,
        prompt: Option<&str>,
        byok_key: Option<&str>,
    ) -> ApiResult {
        let image_bytes = match Self::read_image(image_path) {
            Ok(b) => b,
            Err(e) => return ApiResult::err(e, None),
        };
        let chosen = {
            let m = model.trim().to_ascii_lowercase();
            if m.is_empty() {
                DEFAULT_COLORIZE_MODEL.to_string()
            } else {
                m
            }
        };
        if !COLORIZE_MODELS.contains(&chosen.as_str()) {
            return ApiResult::err(
                format!(
                    "Gecersiz colorize modeli. Gecerli: {}.",
                    COLORIZE_MODELS.join(", ")
                ),
                None,
            );
        }

        let hint: String = if chosen != "local" {
            prompt
                .unwrap_or("")
                .trim()
                .chars()
                .take(MAX_COLORIZE_PROMPT_CHARS)
                .collect()
        } else {
            String::new()
        };
        let own_key = byok_key.unwrap_or("").trim().to_string();
        let byok_field = if !own_key.is_empty() && chosen != "local" {
            colorize_byok_field(&chosen)
        } else {
            None
        };

        let file_name = image_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("page.png")
            .to_string();
        let mime = content_type_for(image_path);
        let url = format!("{BASE_URL}/api/colorize");

        // Live Torii docs: `local` colorize runs 1 image at a time globally and returns "busy";
        // retry up to 3 times after a short delay when busy.
        let max_busy_retries = if chosen == "local" { 3 } else { 0 };
        let mut busy_attempt = 0usize;

        loop {
            let (status, body, headers) = self
                .send_with_retry(
                    |client| {
                        let part = Part::bytes(image_bytes.clone())
                            .file_name(file_name.clone())
                            .mime_str(mime)
                            .expect("valid mime");
                        let mut form = Form::new()
                            .part("image", part)
                            .text("colorize_model", chosen.clone());
                        if !hint.is_empty() {
                            form = form.text("colorize_prompt", hint.clone());
                        }
                        if let Some(field) = byok_field {
                            form = form.text(field, own_key.clone());
                        }
                        client.post(&url).multipart(form)
                    },
                    true,
                )
                .await;

            let res = self.finish_request(status, body, &headers);
            let is_busy = !res.success
                && res
                    .error
                    .as_deref()
                    .map(|e| e.to_ascii_lowercase().contains("busy"))
                    .unwrap_or(false);
            if is_busy && busy_attempt < max_busy_retries {
                busy_attempt += 1;
                let wait = 2.5 + Self::jitter_secs();
                info!(
                    "Colorize local meşgul, {}/{} yeniden deneme ({:.1}s)...",
                    busy_attempt, max_busy_retries, wait
                );
                tokio::time::sleep(Duration::from_secs_f64(wait)).await;
                continue;
            }
            return res;
        }
    }

    pub async fn get_usage(
        &self,
        days: u32,
        scope: &str,
        key_id: Option<&str>,
        by_key: bool,
    ) -> ApiResult {
        let clamped_days = days.clamp(1, 730);
        let scope_low = scope.trim().to_ascii_lowercase();
        let mut final_scope = if USAGE_SCOPES.contains(&scope_low.as_str()) {
            scope_low
        } else {
            "key".to_string()
        };

        let mut query: Vec<(String, String)> = vec![("days".into(), clamped_days.to_string())];
        if let Some(kid) = key_id.map(|s| s.trim()).filter(|s| !s.is_empty()) {
            final_scope = "key".to_string();
            query.push(("key_id".into(), kid.to_string()));
        } else if by_key && final_scope == "api" {
            query.push(("by_key".into(), "true".to_string()));
        }
        query.push(("scope".into(), final_scope));

        let url = format!("{BASE_URL}/api/usage");
        let (status, body, headers) = self
            .send_with_retry(|client| client.get(&url).query(&query), false)
            .await;
        self.finish_request(status, body, &headers)
    }

    pub async fn get_keys(&self) -> ApiResult {
        let url = format!("{BASE_URL}/api/keys");
        let (status, body, headers) = self
            .send_with_retry(|client| client.get(&url), false)
            .await;
        self.finish_request(status, body, &headers)
    }

    pub async fn share_credits(&self, email: &str, amount: i64) -> ApiResult {
        let email = email.trim();
        if email.is_empty() || !email.contains('@') {
            return ApiResult::err("Gecerli bir e-posta adresi gerekli.", None);
        }
        if amount <= 0 {
            return ApiResult::err("Paylasilacak kredi 0'dan buyuk bir tam sayi olmali.", None);
        }
        let url = format!("{BASE_URL}/api/credits/share");
        let payload = json!({
            "target_email": email,
            "shared_credits": amount,
        });
        let (status, body, headers) = self
            .send_with_retry(|client| client.post(&url).json(&payload), false)
            .await;
        self.finish_request(status, body, &headers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_code_resolution_matches_torii_api() {
        assert_eq!(resolve_font_code("NotoSans"), "noto");
        assert_eq!(resolve_font_code("KomikaJam"), "komika");
        assert_eq!(resolve_font_code("Mogul Irina"), "mogul");
        assert_eq!(resolve_font_code("RIDIBatang"), "ridi");
        assert_eq!(resolve_font_code("noto"), "noto");
        assert_eq!(
            resolve_font_code("ShantellSansInformal"),
            "shantellsansinformal"
        );
        assert_eq!(resolve_font_code("FiraGO"), "firago");
        assert_eq!(resolve_font_code("CDXStarstreak"), "cdxstarstreak");
        assert_eq!(MAX_CUSTOM_PROMPT_CHARS, 2_000);
        assert_eq!(MAX_GLOSSARY_CHARS, 12_000);
    }

    #[test]
    fn context_normalizes_and_keeps_tail() {
        assert_eq!(normalize_context(None), "None");
        assert_eq!(normalize_context(Some("   ")), "None");
        let long = format!("{}{}", "a".repeat(5000), "b".repeat(10_000));
        assert_eq!(normalize_context(Some(&long)), "b".repeat(10_000));
    }

    #[test]
    fn lang_whitelist_normalizes() {
        assert_eq!(
            normalize_lang_list_str("JA, ko; ja, zh-cn "),
            vec!["ja", "ko", "zh-cn"]
        );
    }

    #[test]
    fn byok_validation_works() {
        let ok = ToriiApiClient::new("tt_test", Some("openai"), Some("sk-123"), None, true);
        assert!(ok.byok_error().is_none());

        let missing = ToriiApiClient::new("tt_test", Some("openai"), Some(""), None, false);
        assert!(missing.byok_error().is_some());

        let local_ok = ToriiApiClient::new(
            "tt_test",
            Some("local"),
            None,
            Some("https://example.com/v1"),
            false,
        );
        assert!(local_ok.byok_error().is_none());

        let local_bad = ToriiApiClient::new("tt_test", Some("local"), None, None, false);
        assert!(local_bad.byok_error().is_some());
    }

    #[test]
    fn finish_request_handles_success_false_header() {
        let client = ToriiApiClient::new("tt_test", None, None, None, false);
        let mut headers = HeaderMap::new();
        headers.insert("success", "false".parse().unwrap());
        headers.insert("credits", "0".parse().unwrap());
        let res = client.finish_request(
            200,
            Some(json!({ "message": "Insufficient credits" })),
            &headers,
        );
        assert!(!res.success);
        assert!(res.error.unwrap().contains("Insufficient credits"));
        assert_eq!(res.credits_remaining, Some(0.0));
    }
}
