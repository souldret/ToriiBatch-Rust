# ToriiBatch — Rust Edition

**ToriiBatch**, manga ve webtoon bölümlerini toplu olarak [toriitranslate.com](https://toriitranslate.com) API'si üzerinden çeviren native Rust (eframe/egui + Tokio) masaüstü ve CLI uygulamasıdır.

## Özellikler

- **Native Masaüstü Arayüzü (GUI) + CLI** — Argümansız çalıştırıldığında koyu/açık temalı masaüstü arayüzü açılır; alt komutlarla (`translate`, `ocr`, `colorize`, `inpaint`, `typeset`, `credits`, `usage`, `keys`, `share`, `sync`) doğrudan terminalden de kullanılabilir.
- **Tüm Torii Translate API Uçları (`https://api.toriitranslate.com`)**:
  - `POST /api/v2/upload` — Toplu ve tek sayfa çeviri (otomatik Context Chain, `reasoning_effort`, `source_langs_whitelist`, `bubbles_only`, `stroke_disabled`, `min_font_size`, `custom_prompt`, `text_align`)
  - `POST /api/v2/ocr` — Görsel OCR
  - `POST /api/colorize` — Siyah-beyaz renklendirme (`local`, `muse`, `gpt`, `grok`, `gemini` + modele özel BYOK)
  - `POST /api/inpaint` — Maske tabanlı temizleme
  - `POST /api/typeset` — JSON metin kutularını görsele basma
  - `GET /api/credits`, `GET /api/usage`, `GET /api/keys`, `POST /api/credits/share`
- **BYOK (Bring Your Own Key)** — `openai`, `openrouter`, `google`, `anthropic`, `deepseek`, `xai`, `local` (`x-byok-*`, `x-byok-local-url`, `x-byok-fallback`).
- **Akıllı Rate Limit & Retry** — Saniyede 1 istek sınırı, 429/503 için `Retry-After` + exponential backoff + jitter (maks 5 deneme), ağ hatalarında 3 deneme.
- **Kaldığı Yerden Devam (Resume)** — Zaten çevrilmiş sayfaları otomatik atlar (`_original`, `_inpainted`, `_preview` dosyalarını hariç tutar).
- **Görsel Format Dönüştürme** — PNG / JPG / WebP çıktı (JPEG için şeffaf alanlar beyaz zemine düzlenir), `.tmp` + atomic rename ile güvenli yazım.
- **Otomatik Katalog Senkronizasyonu** — Açılışta `https://toriitranslate.com/api` sayfasından güncel model ve font listesini çeker.
- **Windows Credential Manager & SQLite Geçmiş** — API ve BYOK anahtarları Windows Credential Manager'da (`ToriiBatch/api_key`, `ToriiBatch/byok_key`), çeviri oturum geçmişi `%APPDATA%\ToriiBatch\history.db` içinde saklanır.
- **İş Kuyruğu, Hatalı Sayfa Yeniden Deneme, Sürükle-Bırak, Canlı Log & Dışa Aktarma, ETA**.

## Derleme ve Çalıştırma

```powershell
# Masaüstü uygulamasını başlat
cargo run --release

# Testleri çalıştır
cargo test

# CLI örnekleri
.\target\release\toriibatch-rust.exe sync
.\target\release\toriibatch-rust.exe credits
.\target\release\toriibatch-rust.exe translate "C:\Manga\Seri" --lang tr --model gemini-3.1-flash-lite
.\target\release\toriibatch-rust.exe ocr "C:\Manga\page01.png"
.\target\release\toriibatch-rust.exe colorize "C:\Manga\page01.png" --model muse
```
