// language: Rust, file: src/cli.rs, target: Windows, Cargo
use crate::core::api_client::{ToriiApiClient, TranslateParams};
use crate::core::catalog_sync::{CATALOG_URL, sync_catalog};
use crate::core::engine::{EngineControl, EngineEvent, run_batch};
use crate::core::file_scanner::{filter_already_translated, scan_root_folder};
use crate::core::image_io::write_base64_image;
use crate::core::settings::AppSettings;
use crate::core::updater::{
    CURRENT_VERSION, SelfUpdateProgress, check_latest_release, download_and_apply_update,
};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::sync::mpsc;

#[derive(Parser, Debug)]
#[command(
    name = "toriibatch-rust",
    version,
    about = "ToriiBatch — Torii Translate API toplu manga/webtoon ceviri uygulamasi (GUI + CLI)"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Klasordeki bolumleri toplu cevir
    Translate {
        /// Kaynak manga/webtoon klasoru
        source: PathBuf,
        /// Cikti klasoru (varsayilan: <kaynak>_translated)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Hedef dil (orn: tr, en)
        #[arg(short, long)]
        lang: Option<String>,
        /// Ceviri modeli
        #[arg(short, long)]
        model: Option<String>,
        /// Font
        #[arg(short, long)]
        font: Option<String>,
        /// Sozluk (glossary) JSON veya metin dosyasi
        #[arg(short, long)]
        glossary: Option<PathBuf>,
        /// Zaten cevrilmis sayfalari atlama (varsayilan: resume acik)
        #[arg(long)]
        no_resume: bool,
    },
    /// Ham metin dizisini cevir (/api/v2/upload texts)
    TranslateText {
        /// Cevrilecek metinler
        texts: Vec<String>,
        /// Hedef dil (orn: tr, en)
        #[arg(short, long)]
        lang: Option<String>,
        /// Ceviri modeli
        #[arg(short, long)]
        model: Option<String>,
    },
    /// Tek gorsel uzerinde OCR calistir
    Ocr { image: PathBuf },
    /// Tek gorseli renklendir (/api/colorize)
    Colorize {
        image: PathBuf,
        #[arg(short, long, default_value = "muse")]
        model: String,
        #[arg(short, long)]
        prompt: Option<String>,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Maskeli bolgeyi temizle (/api/inpaint)
    Inpaint {
        image: PathBuf,
        mask: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Temiz gorsele JSON metin kutularini bas (/api/typeset)
    Typeset {
        image: PathBuf,
        /// Metin kutulari JSON dosyasi
        boxes_json: PathBuf,
        #[arg(short, long)]
        font: Option<String>,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Kalan kredi bakiyesini goster
    Credits,
    /// Gunluk kullanim istatistiklerini goster
    Usage {
        #[arg(short, long, default_value_t = 30)]
        days: u32,
        #[arg(short, long, default_value = "key")]
        scope: String,
    },
    /// Hesaptaki API anahtarlarini listele
    Keys,
    /// Baska bir Torii hesabina kredi aktar
    Share { email: String, amount: i64 },
    /// toriitranslate.com/api uzerinden model/font katalogunu guncelle
    Sync,
    /// GitHub Releases uzerinden uygulamayi tek komutla guncelle
    Update,
}

pub async fn run_cli(cmd: Commands) -> Result<(), String> {
    let mut settings = AppSettings::load();

    match cmd {
        Commands::Sync => {
            let res = sync_catalog(&mut settings, CATALOG_URL).await;
            if res.success {
                println!(
                    "Katalog güncellendi: {} model, {} font ({} yeni model, {} yeni font).",
                    res.models.len(),
                    res.fonts.len(),
                    res.added_models.len(),
                    res.added_fonts.len()
                );
                Ok(())
            } else {
                Err(format!("Katalog senkronizasyonu başarısız: {}", res.error))
            }
        }
        Commands::Update => {
            let info = check_latest_release().await?;
            if !info.is_newer {
                println!("Zaten güncel sürüm kullanılıyor (v{CURRENT_VERSION}).");
                return Ok(());
            }
            let Some(url) = info.download_url else {
                return Err(format!(
                    "Yeni sürüm ({}) bulundu ancak Windows .exe paketi yok: {}",
                    info.latest_version, info.html_url
                ));
            };
            println!(
                "Yeni sürüm indiriliyor: {} ({})...",
                info.latest_version, url
            );
            let (tx, rx) = mpsc::channel::<SelfUpdateProgress>();
            let printer = std::thread::spawn(move || {
                let mut err_out: Option<String> = None;
                while let Ok(ev) = rx.recv() {
                    match ev {
                        SelfUpdateProgress::Downloading { downloaded, total } => {
                            if let Some(t) = total
                                && t > 0
                            {
                                let pct = (downloaded as f64 / t as f64) * 100.0;
                                println!(
                                    "İndiriliyor: {:.1}/{:.1} MB ({:.0}%)",
                                    downloaded as f64 / 1_048_576.0,
                                    t as f64 / 1_048_576.0,
                                    pct
                                );
                            }
                        }
                        SelfUpdateProgress::Installing => {
                            println!("Güncelleme doğrulanıyor ve kuruluyor...");
                        }
                        SelfUpdateProgress::DoneRestarting => {
                            println!("Güncelleme tamamlandı, yeni sürüm başlatıldı.");
                            break;
                        }
                        SelfUpdateProgress::Failed(e) => {
                            err_out = Some(e);
                            break;
                        }
                    }
                }
                err_out
            });
            download_and_apply_update(url, info.asset_size, tx).await;
            if let Ok(Some(e)) = printer.join() {
                return Err(e);
            }
            Ok(())
        }
        Commands::Credits => {
            let client = ToriiApiClient::from_settings(&settings);
            let cr = client.get_credits().await?;
            println!("Kalan kredi: {:.2}", cr);
            Ok(())
        }
        Commands::Usage { days, scope } => {
            let client = ToriiApiClient::from_settings(&settings);
            let res = client.get_usage(days, &scope, None, false).await;
            if res.success {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&res.data).unwrap_or_default()
                );
                Ok(())
            } else {
                Err(res.error.unwrap_or_else(|| "Kullanim alinamadi.".into()))
            }
        }
        Commands::Keys => {
            let client = ToriiApiClient::from_settings(&settings);
            let res = client.get_keys().await;
            if res.success {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&res.data).unwrap_or_default()
                );
                Ok(())
            } else {
                Err(res.error.unwrap_or_else(|| "Anahtarlar alinamadi.".into()))
            }
        }
        Commands::Share { email, amount } => {
            let client = ToriiApiClient::from_settings(&settings);
            let res = client.share_credits(&email, amount).await;
            if res.success {
                println!("Kredi aktarimi basarili: {} -> {} kredi.", email, amount);
                Ok(())
            } else {
                Err(res.error.unwrap_or_else(|| "Kredi paylasimi basarisiz.".into()))
            }
        }
        Commands::Ocr { image } => {
            let client = ToriiApiClient::from_settings(&settings);
            let res = client.ocr_image(&image).await;
            if res.success {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&res.text).unwrap_or_default()
                );
                Ok(())
            } else {
                Err(res.error.unwrap_or_else(|| "OCR basarisiz.".into()))
            }
        }
        Commands::Colorize {
            image,
            model,
            prompt,
            output,
        } => {
            let client = ToriiApiClient::from_settings(&settings);
            let res = client
                .colorize_image(&image, &model, prompt.as_deref(), None)
                .await;
            if !res.success {
                return Err(res.error.unwrap_or_else(|| "Colorize basarisiz.".into()));
            }
            let out = output.unwrap_or_else(|| {
                let stem = image.file_stem().and_then(|s| s.to_str()).unwrap_or("page");
                image.with_file_name(format!("{stem}_colorized.jpg"))
            });
            let b64 = res
                .image_b64
                .ok_or_else(|| "Yanitta gorsel yok.".to_string())?;
            write_base64_image(&b64, &out)?;
            println!("Renklendirilmis gorsel kaydedildi: {}", out.display());
            Ok(())
        }
        Commands::Inpaint {
            image,
            mask,
            output,
        } => {
            let client = ToriiApiClient::from_settings(&settings);
            let res = client.inpaint_image(&image, &mask).await;
            if !res.success {
                return Err(res.error.unwrap_or_else(|| "Inpaint basarisiz.".into()));
            }
            let out = output.unwrap_or_else(|| {
                let stem = image.file_stem().and_then(|s| s.to_str()).unwrap_or("page");
                image.with_file_name(format!("{stem}_inpainted.png"))
            });
            let b64 = res
                .image_b64
                .ok_or_else(|| "Yanitta gorsel yok.".to_string())?;
            write_base64_image(&b64, &out)?;
            println!("Inpaint gorseli kaydedildi: {}", out.display());
            Ok(())
        }
        Commands::Typeset {
            image,
            boxes_json,
            font,
            output,
        } => {
            let raw = std::fs::read_to_string(&boxes_json)
                .map_err(|e| format!("JSON okunamadi: {e}"))?;
            let boxes: Vec<serde_json::Value> = serde_json::from_str(&raw)
                .map_err(|e| format!("JSON ayristirilamadi: {e}"))?;
            let client = ToriiApiClient::from_settings(&settings);
            let chosen_font = font.unwrap_or_else(|| settings.font.clone());
            let res = client
                .typeset_image(
                    &image,
                    &boxes,
                    &chosen_font,
                    settings.min_font_size,
                    settings.stroke_disabled,
                )
                .await;
            if !res.success {
                return Err(res.error.unwrap_or_else(|| "Typeset basarisiz.".into()));
            }
            let out = output.unwrap_or_else(|| {
                let stem = image.file_stem().and_then(|s| s.to_str()).unwrap_or("page");
                image.with_file_name(format!("{stem}_typeset.png"))
            });
            let b64 = res
                .image_b64
                .ok_or_else(|| "Yanitta gorsel yok.".to_string())?;
            write_base64_image(&b64, &out)?;
            println!("Typeset gorseli kaydedildi: {}", out.display());
            Ok(())
        }
        Commands::TranslateText { texts, lang, model } => {
            if let Some(l) = lang {
                settings.target_lang = l;
            }
            if let Some(m) = model {
                settings.translator = m;
            }
            let client = ToriiApiClient::from_settings(&settings);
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
                context: Some("None".into()),
                use_context: false,
                reasoning_effort: Some(settings.reasoning_effort.clone()),
                source_langs_whitelist: settings.source_langs_whitelist.clone(),
            };
            let res = client.translate_texts(&texts, &params).await;
            if res.success {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&res.text).unwrap_or_default()
                );
                Ok(())
            } else {
                Err(res.error.unwrap_or_else(|| "Metin çevirisi başarısız.".into()))
            }
        }
        Commands::Translate {
            source,
            output,
            lang,
            model,
            font,
            glossary,
            no_resume,
        } => {
            if let Some(l) = lang {
                settings.target_lang = l;
            }
            if let Some(m) = model {
                settings.translator = m;
            }
            if let Some(f) = font {
                settings.font = f;
            }
            if let Some(gpath) = glossary {
                settings.glossary = std::fs::read_to_string(&gpath)
                    .map_err(|e| format!("Sözlük dosyası okunamadı: {e}"))?;
            }
            if no_resume {
                settings.resume_mode = false;
            }
            if source.is_file() {
                let out_file = output.unwrap_or_else(|| {
                    let stem = source
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("page");
                    let ext = if settings.output_image_format.trim().is_empty() {
                        "png"
                    } else {
                        settings.output_image_format.trim()
                    };
                    source.with_file_name(format!("{stem}_translated.{ext}"))
                });
                let client = ToriiApiClient::from_settings(&settings);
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
                    context: Some("None".into()),
                    use_context: false,
                    reasoning_effort: Some(settings.reasoning_effort.clone()),
                    source_langs_whitelist: settings.source_langs_whitelist.clone(),
                };
                let res = client.translate_image(&source, &params).await;
                if !res.success {
                    return Err(res.error.unwrap_or_else(|| "Çeviri başarısız.".into()));
                }
                let b64 = res
                    .image_b64
                    .ok_or_else(|| "Yanıtta görsel yok.".to_string())?;
                write_base64_image(&b64, &out_file)?;
                println!("Kaydedildi: {}", out_file.display());
                return Ok(());
            }

            let output_root = output.unwrap_or_else(|| {
                let name = source
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("output");
                source.with_file_name(format!("{name}_translated"))
            });

            let mut chapters = scan_root_folder(&source)?;
            if settings.resume_mode {
                chapters = chapters
                    .into_iter()
                    .map(|c| filter_already_translated(&c, &output_root, Some(&source)))
                    .filter(|c| !c.image_paths.is_empty())
                    .collect();
            }

            let control = EngineControl::new();
            control.reset_for_run();
            let (tx, rx) = mpsc::channel::<EngineEvent>();

            let printer = std::thread::spawn(move || {
                while let Ok(ev) = rx.recv() {
                    match ev {
                        EngineEvent::Log { message, .. } => println!("{message}"),
                        EngineEvent::FatalError(e) => eprintln!("KRITIK HATA: {e}"),
                        EngineEvent::AllFinished {
                            successful, failed, ..
                        } => {
                            println!("Bitti: {successful} basarili, {failed} hatali.");
                            break;
                        }
                        _ => {}
                    }
                }
            });

            run_batch(chapters, settings, source, output_root, control, tx).await;
            let _ = printer.join();
            Ok(())
        }
    }
}
