// language: Rust, file: src/ui/icon.rs, target: Windows, Cargo
use egui::IconData;
use std::sync::Arc;

const ICON_ICO_BYTES: &[u8] = include_bytes!("../../assets/icon.ico");

/// Decodes the embedded Torii Gate icon into `egui::IconData` for native window titlebars & taskbar.
pub fn load_app_icon() -> Option<Arc<IconData>> {
    // Our ICO embeds a 64x64 PNG starting at byte offset 22
    let png_slice = ICON_ICO_BYTES.get(22..)?;
    let img = image::load_from_memory(png_slice).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(Arc::new(IconData {
        rgba: img.into_raw(),
        width,
        height,
    }))
}
