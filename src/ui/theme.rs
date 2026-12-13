// language: Rust, file: src/ui/theme.rs, target: Windows, Cargo
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Style, TextStyle, Visuals};
use std::sync::Arc;

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg_base: Color32,
    pub bg_surface: Color32,
    pub bg_elevated: Color32,
    pub border: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub info: Color32,
}

pub const DARK: Palette = Palette {
    bg_base: Color32::from_rgb(11, 16, 23),
    bg_surface: Color32::from_rgb(19, 26, 36),
    bg_elevated: Color32::from_rgb(27, 36, 50),
    border: Color32::from_rgb(41, 53, 72),
    text_primary: Color32::from_rgb(235, 241, 248),
    text_secondary: Color32::from_rgb(148, 163, 184),
    accent: Color32::from_rgb(45, 212, 191),
    accent_text: Color32::from_rgb(9, 20, 24),
    success: Color32::from_rgb(52, 211, 153),
    warning: Color32::from_rgb(251, 191, 36),
    error: Color32::from_rgb(248, 113, 113),
    info: Color32::from_rgb(96, 165, 250),
};

pub const LIGHT: Palette = Palette {
    bg_base: Color32::from_rgb(243, 246, 250),
    bg_surface: Color32::from_rgb(255, 255, 255),
    bg_elevated: Color32::from_rgb(236, 241, 248),
    border: Color32::from_rgb(203, 213, 225),
    text_primary: Color32::from_rgb(15, 23, 42),
    text_secondary: Color32::from_rgb(100, 116, 139),
    accent: Color32::from_rgb(13, 148, 136),
    accent_text: Color32::from_rgb(255, 255, 255),
    success: Color32::from_rgb(16, 185, 129),
    warning: Color32::from_rgb(217, 119, 6),
    error: Color32::from_rgb(220, 38, 38),
    info: Color32::from_rgb(37, 99, 235),
};

pub fn palette_for(theme: &str) -> Palette {
    if theme.eq_ignore_ascii_case("light") {
        LIGHT
    } else {
        DARK
    }
}

/// Loads native Windows Segoe UI and Consolas fonts for crisp Turkish glyph rendering.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts.font_data.insert(
            "segoe_ui".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe_ui".to_owned());
    }

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts.font_data.insert(
            "consolas".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "consolas".to_owned());
    }

    ctx.set_fonts(fonts);
}

pub fn apply_theme(ctx: &egui::Context, theme: &str) {
    let is_light = theme.eq_ignore_ascii_case("light");
    let p = palette_for(theme);

    let mut visuals = if is_light {
        Visuals::light()
    } else {
        Visuals::dark()
    };

    visuals.window_fill = p.bg_surface;
    visuals.panel_fill = p.bg_base;
    visuals.faint_bg_color = p.bg_surface;
    visuals.extreme_bg_color = p.bg_base;
    visuals.override_text_color = Some(p.text_primary);
    visuals.selection.bg_fill = p.accent;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent_text);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.window_stroke = Stroke::new(1.0_f32, p.border);

    visuals.widgets.noninteractive.bg_fill = p.bg_surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(7);

    visuals.widgets.inactive.bg_fill = p.bg_elevated;
    visuals.widgets.inactive.weak_bg_fill = p.bg_elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);

    visuals.widgets.hovered.bg_fill = p.bg_elevated;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);

    visuals.widgets.active.bg_fill = p.accent;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.active.corner_radius = CornerRadius::same(7);

    let mut style = Style {
        visuals,
        ..Style::default()
    };
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.window_margin = egui::Margin::same(16);
    style.text_styles.insert(
        TextStyle::Body,
        egui::FontId::new(14.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Button,
        egui::FontId::new(13.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Heading,
        egui::FontId::new(18.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        egui::FontId::new(12.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        egui::FontId::new(12.5, FontFamily::Monospace),
    );

    ctx.set_style(style);
}
