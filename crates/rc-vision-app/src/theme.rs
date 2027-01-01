use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow, Stroke, Style,
    TextStyle, Visuals,
};
use rc_vision_core::ThemeMode;
use std::sync::Arc;

const INTER_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.otf");
const INTER_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/Inter-Medium.otf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.otf");

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub is_dark: bool,
    pub bg_void: Color32,
    pub bg_rail: Color32,
    pub bg_panel: Color32,
    pub bg_card: Color32,
    pub bg_elevated: Color32,
    pub bg_hover: Color32,
    pub bg_input: Color32,
    pub border_subtle: Color32,
    pub border_strong: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub accent_border: Color32,
    pub accent_text: Color32,
    pub teal: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub ok: Color32,
    pub ok_soft: Color32,
    pub warn: Color32,
    pub warn_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub glass_bg: Color32,
    pub glass_border: Color32,
    pub shadow_color: Color32,
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            is_dark: true,
            bg_void: Color32::from_rgb(7, 10, 15),
            bg_rail: Color32::from_rgb(12, 16, 24),
            bg_panel: Color32::from_rgb(15, 20, 30),
            bg_card: Color32::from_rgb(20, 27, 40),
            bg_elevated: Color32::from_rgb(26, 35, 51),
            bg_hover: Color32::from_rgb(34, 46, 66),
            bg_input: Color32::from_rgb(11, 16, 24),
            border_subtle: Color32::from_rgb(33, 44, 62),
            border_strong: Color32::from_rgb(49, 64, 88),
            accent: Color32::from_rgb(56, 189, 248),
            accent_soft: Color32::from_rgba_unmultiplied(56, 189, 248, 34),
            accent_border: Color32::from_rgba_unmultiplied(56, 189, 248, 120),
            accent_text: Color32::from_rgb(8, 15, 26),
            teal: Color32::from_rgb(45, 212, 191),
            text_primary: Color32::from_rgb(238, 243, 249),
            text_secondary: Color32::from_rgb(172, 186, 206),
            text_muted: Color32::from_rgb(108, 124, 148),
            ok: Color32::from_rgb(34, 197, 94),
            ok_soft: Color32::from_rgba_unmultiplied(34, 197, 94, 34),
            warn: Color32::from_rgb(245, 158, 11),
            warn_soft: Color32::from_rgba_unmultiplied(245, 158, 11, 34),
            danger: Color32::from_rgb(239, 68, 68),
            danger_soft: Color32::from_rgba_unmultiplied(239, 68, 68, 38),
            glass_bg: Color32::from_rgba_unmultiplied(9, 13, 20, 198),
            glass_border: Color32::from_rgba_unmultiplied(255, 255, 255, 30),
            shadow_color: Color32::from_rgba_unmultiplied(0, 0, 0, 110),
        }
    } else {
        Palette {
            is_dark: false,
            bg_void: Color32::from_rgb(226, 232, 240),
            bg_rail: Color32::from_rgb(248, 250, 252),
            bg_panel: Color32::from_rgb(241, 245, 249),
            bg_card: Color32::from_rgb(255, 255, 255),
            bg_elevated: Color32::from_rgb(248, 250, 252),
            bg_hover: Color32::from_rgb(226, 232, 240),
            bg_input: Color32::from_rgb(248, 250, 252),
            border_subtle: Color32::from_rgb(214, 222, 233),
            border_strong: Color32::from_rgb(180, 194, 212),
            accent: Color32::from_rgb(2, 132, 199),
            accent_soft: Color32::from_rgba_unmultiplied(2, 132, 199, 28),
            accent_border: Color32::from_rgba_unmultiplied(2, 132, 199, 110),
            accent_text: Color32::WHITE,
            teal: Color32::from_rgb(13, 148, 136),
            text_primary: Color32::from_rgb(15, 23, 42),
            text_secondary: Color32::from_rgb(51, 65, 85),
            text_muted: Color32::from_rgb(100, 116, 139),
            ok: Color32::from_rgb(22, 163, 74),
            ok_soft: Color32::from_rgba_unmultiplied(22, 163, 74, 28),
            warn: Color32::from_rgb(217, 119, 6),
            warn_soft: Color32::from_rgba_unmultiplied(217, 119, 6, 28),
            danger: Color32::from_rgb(220, 38, 38),
            danger_soft: Color32::from_rgba_unmultiplied(220, 38, 38, 26),
            glass_bg: Color32::from_rgba_unmultiplied(15, 23, 42, 190),
            glass_border: Color32::from_rgba_unmultiplied(255, 255, 255, 42),
            shadow_color: Color32::from_rgba_unmultiplied(15, 23, 42, 32),
        }
    }
}

/// Register bundled Inter fonts as primary typeface across all text families.
pub fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback: Vec<String> = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    fonts.font_data.insert(
        "inter-regular".into(),
        Arc::new(FontData::from_static(INTER_REGULAR)),
    );
    fonts.font_data.insert(
        "inter-medium".into(),
        Arc::new(FontData::from_static(INTER_MEDIUM)),
    );
    fonts.font_data.insert(
        "inter-semibold".into(),
        Arc::new(FontData::from_static(INTER_SEMIBOLD)),
    );

    let chain = |primary: &str| -> Vec<String> {
        let mut list = Vec::with_capacity(1 + fallback.len());
        list.push(primary.to_string());
        list.extend(fallback.iter().cloned());
        list
    };

    fonts
        .families
        .insert(FontFamily::Proportional, chain("inter-regular"));
    fonts
        .families
        .insert(FontFamily::Monospace, chain("inter-regular"));
    fonts.families.insert(
        FontFamily::Name("inter-medium".into()),
        chain("inter-medium"),
    );
    fonts.families.insert(
        FontFamily::Name("inter-semibold".into()),
        chain("inter-semibold"),
    );

    ctx.set_fonts(fonts);
}

pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode, system_mode: ThemeMode) -> bool {
    let effective = match mode {
        ThemeMode::System => system_mode,
        other => other,
    };
    let is_dark = !matches!(effective, ThemeMode::Light);
    let pal = palette(is_dark);

    let mut style = Style::default();
    let mut visuals = if is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = pal.bg_panel;
    visuals.window_fill = pal.bg_card;
    visuals.extreme_bg_color = pal.bg_input;
    visuals.faint_bg_color = pal.bg_elevated;
    visuals.override_text_color = Some(pal.text_primary);
    visuals.hyperlink_color = pal.accent;
    visuals.warn_fg_color = pal.warn;
    visuals.error_fg_color = pal.danger;

    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.window_stroke = Stroke::new(1.0, pal.border_strong);
    visuals.window_shadow = Shadow {
        offset: [0, 12],
        blur: 32,
        spread: 0,
        color: pal.shadow_color,
    };

    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.popup_shadow = Shadow {
        offset: [0, 8],
        blur: 20,
        spread: 0,
        color: pal.shadow_color,
    };

    visuals.selection.bg_fill = pal.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0, pal.accent);

    visuals.widgets.noninteractive.bg_fill = pal.bg_card;
    visuals.widgets.noninteractive.weak_bg_fill = pal.bg_elevated;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, pal.border_subtle);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, pal.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = pal.bg_elevated;
    visuals.widgets.inactive.weak_bg_fill = pal.bg_elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, pal.border_subtle);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, pal.text_secondary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = pal.bg_hover;
    visuals.widgets.hovered.weak_bg_fill = pal.bg_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, pal.border_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, pal.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

    visuals.widgets.active.bg_fill = pal.accent_soft;
    visuals.widgets.active.weak_bg_fill = pal.accent_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, pal.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5, pal.accent);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    visuals.widgets.open.bg_fill = pal.bg_hover;
    visuals.widgets.open.weak_bg_fill = pal.bg_hover;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, pal.accent_border);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, pal.text_primary);
    visuals.widgets.open.corner_radius = CornerRadius::same(6);

    visuals.slider_trailing_fill = true;
    visuals.handle_shape = egui::style::HandleShape::Circle;

    style
        .text_styles
        .insert(TextStyle::Heading, font_semibold(16.0));
    style.text_styles.insert(TextStyle::Body, font_ui(12.5));
    style
        .text_styles
        .insert(TextStyle::Monospace, font_ui(11.5));
    style
        .text_styles
        .insert(TextStyle::Button, font_medium(12.0));
    style.text_styles.insert(TextStyle::Small, font_ui(10.5));

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.interact_size = egui::vec2(28.0, 26.0);
    style.spacing.window_margin = egui::Margin::same(16);
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.floating = true;

    let egui_theme = if is_dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_theme(egui_theme);
    ctx.set_style_of(egui_theme, style);
    is_dark
}

pub fn font_ui(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn font_medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("inter-medium".into()))
}

pub fn font_semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("inter-semibold".into()))
}

/// Generate a crisp anti-aliased 64×64 RGBA application icon for Wayland/COSMIC dock identification.
pub fn build_app_icon() -> egui::IconData {
    let size = 64usize;
    let mut rgba = vec![0u8; size * size * 4];
    let center = 31.5f32;

    for y in 0..size {
        for x in 0..size {
            let fx = x as f32;
            let fy = y as f32;

            // Signed distance to rounded square (outer badge).
            let half = 26.0f32;
            let radius = 12.0f32;
            let qx = (fx - center).abs() - (half - radius);
            let qy = (fy - center).abs() - (half - radius);
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
            let inside = qx.max(qy).min(0.0);
            let sdf = outside + inside - radius;

            let alpha = (0.5 - sdf).clamp(0.0, 1.0);
            if alpha <= 0.01 {
                continue;
            }

            let dist = ((fx - center).powi(2) + (fy - center).powi(2)).sqrt();
            let t = (fx + fy) / (2.0 * size as f32);

            // Base obsidian gradient
            let mut r = 10.0 + t * 14.0;
            let mut g = 15.0 + t * 20.0;
            let mut b = 26.0 + t * 28.0;

            // Subtle border stroke
            if sdf > -1.8 {
                r = 56.0;
                g = 189.0;
                b = 248.0;
            } else if dist < 17.5 && dist > 13.8 {
                // Cyan outer aperture ring
                let glow = 1.0 - ((dist - 15.65).abs() / 1.85).clamp(0.0, 1.0);
                r = r * (1.0 - glow) + (38.0 + t * 20.0) * glow;
                g = g * (1.0 - glow) + (189.0 + t * 25.0) * glow;
                b = b * (1.0 - glow) + 248.0 * glow;
            } else if dist < 10.5 && dist > 7.5 {
                // Inner lens ring
                let glow = 1.0 - ((dist - 9.0).abs() / 1.5).clamp(0.0, 1.0);
                r = r * (1.0 - glow) + 224.0 * glow;
                g = g * (1.0 - glow) + 242.0 * glow;
                b = b * (1.0 - glow) + 254.0 * glow;
            } else if dist <= 5.5 {
                // Bright iris core
                let core = (1.0 - dist / 5.5).clamp(0.0, 1.0);
                r = 14.0 + core * 68.0;
                g = 165.0 + core * 60.0;
                b = 233.0 + core * 22.0;
            }

            // Specular highlight dot inside lens
            let sdx = fx - (center - 2.6);
            let sdy = fy - (center - 2.6);
            let sdist = (sdx * sdx + sdy * sdy).sqrt();
            if sdist < 2.2 {
                let spec = (1.0 - sdist / 2.2).clamp(0.0, 1.0);
                r = r * (1.0 - spec) + 255.0 * spec;
                g = g * (1.0 - spec) + 255.0 * spec;
                b = b * (1.0 - spec) + 255.0 * spec;
            }

            // Live REC status dot (top-right inside badge)
            let rdx = fx - 47.0;
            let rdy = fy - 17.0;
            let rdist = (rdx * rdx + rdy * rdy).sqrt();
            if rdist < 3.6 {
                let dot = (3.6 - rdist).clamp(0.0, 1.0);
                r = r * (1.0 - dot) + 239.0 * dot;
                g = g * (1.0 - dot) + 68.0 * dot;
                b = b * (1.0 - dot) + 68.0 * dot;
            }

            let idx = (y * size + x) * 4;
            rgba[idx] = r.clamp(0.0, 255.0) as u8;
            rgba[idx + 1] = g.clamp(0.0, 255.0) as u8;
            rgba[idx + 2] = b.clamp(0.0, 255.0) as u8;
            rgba[idx + 3] = (alpha * 255.0).clamp(0.0, 255.0) as u8;
        }
    }

    egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}
