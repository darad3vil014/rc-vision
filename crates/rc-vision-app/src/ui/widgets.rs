use crate::theme::{Palette, font_medium, font_semibold};
use crate::ui::icons::{Icon, draw_icon};
use egui::{Color32, CornerRadius, Margin, Response, RichText, Sense, Stroke, Ui, vec2};

/// Sleek bordered surface card that cleanly fills its parent's available width.
pub fn surface_card<R>(ui: &mut Ui, pal: &Palette, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let target_w = ui.available_width();
    egui::Frame::new()
        .fill(pal.bg_card)
        .stroke(Stroke::new(1.0, pal.border_subtle))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            let inner_w = (target_w - 32.0).max(120.0);
            ui.set_min_width(inner_w);
            ui.set_max_width(inner_w);
            add_contents(ui)
        })
        .inner
}

/// Section header row with soft accent icon badge, uppercase eyebrow, and optional subtitle.
pub fn card_header(ui: &mut Ui, pal: &Palette, icon: Icon, title: &str, subtitle: &str) {
    ui.horizontal(|ui| {
        let (ic_r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
        ui.painter().rect_filled(ic_r, 7.0, pal.accent_soft);
        ui.painter().rect_stroke(
            ic_r,
            7.0,
            Stroke::new(1.0, pal.accent_border.linear_multiply(0.5)),
            egui::StrokeKind::Inside,
        );
        draw_icon(ui.painter(), ic_r.shrink(6.0), icon, pal.accent);
        ui.add_space(2.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            section_eyebrow(ui, pal, title);
            if !subtitle.is_empty() {
                ui.label(
                    RichText::new(subtitle)
                        .font(crate::theme::font_ui(11.0))
                        .color(pal.text_muted),
                );
            }
        });
    });
}

/// Fixed-width centered pill badge so stacked readouts form a crisp aligned column.
pub fn pill_badge_fixed(ui: &mut Ui, text: &str, fg: Color32, bg: Color32, min_width: f32) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            let inner_w = (min_width - 16.0).max(20.0);
            let (rect, _) = ui.allocate_exact_size(vec2(inner_w, 13.0), Sense::hover());
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                font_semibold(10.5),
                fg,
            );
        });
}

/// Small uppercase section eyebrow label.
pub fn section_eyebrow(ui: &mut Ui, pal: &Palette, label: &str) {
    ui.label(
        RichText::new(label.to_ascii_uppercase())
            .font(font_semibold(10.5))
            .color(pal.text_muted),
    );
}

/// Compact pill badge chip (e.g. `DVR`, `4 CH`, `TCP`, `MAIN`).
pub fn pill_badge(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).font(font_semibold(10.0)).color(fg));
        });
}

/// Icon-only square toolbar button with crisp hover fill and tooltip.
#[allow(clippy::too_many_arguments)]
pub fn icon_button(
    ui: &mut Ui,
    size: f32,
    icon: Icon,
    active: bool,
    fg_default: Color32,
    fg_active: Color32,
    bg_hover: Color32,
    bg_active: Color32,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let bg = if active {
        bg_active
    } else if resp.hovered() {
        bg_hover
    } else {
        Color32::TRANSPARENT
    };
    let fg = if active { fg_active } else { fg_default };
    if bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, 6.0, bg);
    }
    draw_icon(ui.painter(), rect.shrink(size * 0.21), icon, fg);
    resp.on_hover_text(tooltip)
}

/// Primary accent button with optional leading vector icon.
pub fn primary_button(ui: &mut Ui, pal: &Palette, icon: Option<Icon>, label: &str) -> Response {
    primary_button_sized(ui, pal, icon, label, 0.0)
}

/// Primary accent button that stretches to at least `min_width`.
pub fn primary_button_sized(
    ui: &mut Ui,
    pal: &Palette,
    icon: Option<Icon>,
    label: &str,
    min_width: f32,
) -> Response {
    let font = font_semibold(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), pal.accent_text);
    let content_w = if icon.is_some() {
        galley.size().x + 20.0
    } else {
        galley.size().x
    };
    let width = (content_w + 24.0).max(min_width);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    let fill = if resp.hovered() {
        pal.accent.linear_multiply(1.12)
    } else {
        pal.accent
    };
    ui.painter().rect_filled(rect, 7.0, fill);
    let start_x = rect.center().x - content_w * 0.5;
    if let Some(ic) = icon {
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(start_x + 7.0, rect.center().y),
            vec2(14.0, 14.0),
        );
        draw_icon(ui.painter(), icon_rect, ic, pal.accent_text);
        ui.painter().text(
            egui::pos2(start_x + 20.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            font,
            pal.accent_text,
        );
    } else {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            font,
            pal.accent_text,
        );
    }
    resp
}

/// Secondary subtle outline button with optional leading vector icon.
pub fn secondary_button(ui: &mut Ui, pal: &Palette, icon: Option<Icon>, label: &str) -> Response {
    let font = font_medium(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), pal.text_primary);
    let pad_left = if icon.is_some() { 26.0 } else { 12.0 };
    let width = galley.size().x + pad_left + 12.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click());
    let fill = if resp.hovered() {
        pal.bg_hover
    } else {
        pal.bg_elevated
    };
    let border = if resp.hovered() {
        pal.border_strong
    } else {
        pal.border_subtle
    };
    ui.painter().rect_filled(rect, 7.0, fill);
    ui.painter().rect_stroke(
        rect,
        7.0,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    if let Some(ic) = icon {
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(rect.min.x + 14.0, rect.center().y),
            vec2(14.0, 14.0),
        );
        draw_icon(ui.painter(), icon_rect, ic, pal.text_secondary);
    }
    ui.painter().text(
        egui::pos2(rect.min.x + pad_left, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        pal.text_primary,
    );
    resp
}

/// Danger-tinted confirmation/action button.
pub fn danger_button(ui: &mut Ui, pal: &Palette, icon: Option<Icon>, label: &str) -> Response {
    let font = font_medium(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), pal.danger);
    let pad_left = if icon.is_some() { 26.0 } else { 12.0 };
    let width = galley.size().x + pad_left + 12.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click());
    let fill = if resp.hovered() {
        pal.danger
    } else {
        pal.danger_soft
    };
    let fg = if resp.hovered() {
        Color32::WHITE
    } else {
        pal.danger
    };
    ui.painter().rect_filled(rect, 7.0, fill);
    ui.painter().rect_stroke(
        rect,
        7.0,
        Stroke::new(1.0, pal.danger.linear_multiply(0.5)),
        egui::StrokeKind::Inside,
    );
    if let Some(ic) = icon {
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(rect.min.x + 14.0, rect.center().y),
            vec2(14.0, 14.0),
        );
        draw_icon(ui.painter(), icon_rect, ic, fg);
    }
    ui.painter().text(
        egui::pos2(rect.min.x + pad_left, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    resp
}

/// Crisp segmented pill toggle option inside a shared pill rail.
pub fn pill_tab(ui: &mut Ui, pal: &Palette, selected: bool, label: &str) -> Response {
    let font = font_medium(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), pal.text_primary);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 16.0, 24.0), Sense::click());
    let fill = if selected {
        pal.accent_soft
    } else if resp.hovered() {
        pal.bg_hover
    } else {
        Color32::TRANSPARENT
    };
    let fg = if selected {
        pal.accent
    } else if resp.hovered() {
        pal.text_primary
    } else {
        pal.text_muted
    };
    ui.painter().rect_filled(rect, 6.0, fill);
    if selected {
        ui.painter().rect_stroke(
            rect,
            6.0,
            Stroke::new(1.0, pal.accent_border),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter()
        .text(rect.center(), egui::Align2::CENTER_CENTER, label, font, fg);
    resp
}
