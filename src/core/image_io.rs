// language: Rust, file: src/core/image_io.rs, target: Windows, Cargo
use base64::Engine;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use std::fs;
use std::io::Cursor;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedFormat {
    Png,
    Jpeg,
    Webp,
}

pub fn sniff_format(data: &[u8]) -> Option<DetectedFormat> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(DetectedFormat::Png)
    } else if data.starts_with(b"\xff\xd8\xff") {
        Some(DetectedFormat::Jpeg)
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some(DetectedFormat::Webp)
    } else {
        None
    }
}

pub fn target_format_from_ext(ext: &str) -> Option<DetectedFormat> {
    match ext.trim().trim_start_matches('.').to_ascii_lowercase().as_str() {
        "png" => Some(DetectedFormat::Png),
        "jpg" | "jpeg" => Some(DetectedFormat::Jpeg),
        "webp" => Some(DetectedFormat::Webp),
        _ => None,
    }
}

pub fn decode_base64_image(b64_data: &str) -> Result<Vec<u8>, String> {
    let trimmed = b64_data.trim();
    if trimmed.is_empty() {
        return Err("Bos base64 verisi.".into());
    }
    let payload = match trimmed.split_once(',') {
        Some((_, after)) => after.trim(),
        None => trimmed,
    };
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .map_err(|e| format!("Base64 cozumlenemedi: {e}"))?;
    if decoded.is_empty() {
        return Err("Cozumlenen gorsel bos.".into());
    }
    Ok(decoded)
}

pub fn convert_image_bytes(data: &[u8], target: DetectedFormat) -> Result<Vec<u8>, String> {
    let img = image::load_from_memory(data).map_err(|e| format!("Gorsel okunamadi: {e}"))?;
    let mut buf = Cursor::new(Vec::new());

    match target {
        DetectedFormat::Png => {
            img.write_to(&mut buf, ImageFormat::Png)
                .map_err(|e| format!("PNG kodlanamadi: {e}"))?;
        }
        DetectedFormat::Webp => {
            img.write_to(&mut buf, ImageFormat::WebP)
                .map_err(|e| format!("WebP kodlanamadi: {e}"))?;
        }
        DetectedFormat::Jpeg => {
            let flattened = flatten_to_white_rgb(&img);
            let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 95);
            encoder
                .encode_image(&flattened)
                .map_err(|e| format!("JPEG kodlanamadi: {e}"))?;
        }
    }

    Ok(buf.into_inner())
}

fn flatten_to_white_rgb(img: &DynamicImage) -> RgbImage {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut out = RgbImage::new(w, h);
    for (x, y, px) in rgba.enumerate_pixels() {
        let a = px[3] as f32 / 255.0;
        let inv = 1.0 - a;
        let r = (px[0] as f32 * a + 255.0 * inv).round().clamp(0.0, 255.0) as u8;
        let g = (px[1] as f32 * a + 255.0 * inv).round().clamp(0.0, 255.0) as u8;
        let b = (px[2] as f32 * a + 255.0 * inv).round().clamp(0.0, 255.0) as u8;
        out.put_pixel(x, y, Rgb([r, g, b]));
    }
    out
}

pub fn write_base64_image(b64_data: &str, output_path: &Path) -> Result<(), String> {
    let mut bytes = decode_base64_image(b64_data)?;

    let target = output_path
        .extension()
        .and_then(|e| e.to_str())
        .and_then(target_format_from_ext);
    let source = sniff_format(&bytes);

    if let (Some(tgt), Some(src)) = (target, source)
        && tgt != src
    {
        bytes = convert_image_bytes(&bytes, tgt)?;
    }

    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("Klasör oluşturulamadı: {e}"))?;
    }

    let tmp_name = format!(
        "{}.tmp",
        output_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("page")
    );
    let tmp_path = output_path.with_file_name(tmp_name);

    if let Err(e) = fs::write(&tmp_path, &bytes) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Geçici dosya yazılamadı: {e}"));
    }

    if let Err(first_err) = fs::rename(&tmp_path, output_path) {
        // Retry once after brief pause (handles transient OneDrive/AV file locks on Windows)
        std::thread::sleep(std::time::Duration::from_millis(60));
        if let Err(e) = fs::rename(&tmp_path, output_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("Dosya taşınamadı: {e} ({first_err})"));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn strips_data_uri_and_writes_atomically() {
        let dir = tempdir().unwrap();
        let raw = b"hello-image";
        let b64 = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(raw)
        );
        let dest = dir.path().join("out.png");
        write_base64_image(&b64, &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), raw);
        assert!(!dir.path().join("out.png.tmp").exists());
    }

    #[test]
    fn converts_png_to_jpg_and_webp() {
        let dir = tempdir().unwrap();
        let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 100, 50, 128]));
        let mut png_buf = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(img)
            .write_to(&mut png_buf, ImageFormat::Png)
            .unwrap();
        let png_b64 = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png_buf.into_inner())
        );

        let jpg_path = dir.path().join("page.jpg");
        let webp_path = dir.path().join("page.webp");
        write_base64_image(&png_b64, &jpg_path).unwrap();
        write_base64_image(&png_b64, &webp_path).unwrap();

        assert_eq!(
            sniff_format(&fs::read(&jpg_path).unwrap()),
            Some(DetectedFormat::Jpeg)
        );
        assert_eq!(
            sniff_format(&fs::read(&webp_path).unwrap()),
            Some(DetectedFormat::Webp)
        );
    }
}
