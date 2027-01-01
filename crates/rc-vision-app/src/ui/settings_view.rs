use crate::backend::AppBackend;
use crate::state::UiState;
use crate::theme::{Palette, font_semibold, font_ui, palette};
use crate::ui::icons::{Icon, draw_icon};
use crate::ui::widgets::{
    card_header, pill_badge, pill_badge_fixed, pill_tab, secondary_button, surface_card,
};
use egui::{Color32, CornerRadius, Margin, RichText, Sense, Stroke, pos2, vec2};
use rc_vision_core::{HardwareDecoderBackend, StreamTransport, ThemeMode};
use rc_vision_platform::pick_directory;

pub fn show_settings_view(ui: &mut egui::Ui, state: &mut UiState, backend: &mut AppBackend) {
    let pal = palette(state.is_dark);
    let mut changed = false;

    egui::ScrollArea::vertical()
        .id_salt("settings_main_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let max_w = ui.available_width().min(860.0);
            let side_pad = ((ui.available_width() - max_w) * 0.5).max(0.0);
            let inner_w = (max_w - 32.0).max(260.0);
            let stacked_rows = inner_w < 540.0;
            let label_w = if stacked_rows { 0.0 } else { 220.0 };
            let ctrl_w = if stacked_rows {
                inner_w
            } else {
                (inner_w - label_w - 16.0).max(200.0)
            };
            let pill_w = 72.0;
            let slider_w = (ctrl_w - pill_w - 12.0).max(110.0);
            let browse_w = 88.0;
            let dir_input_w = (ctrl_w - browse_w - 10.0).max(120.0);
            let combo_w = ctrl_w.min(300.0);

            ui.horizontal(|ui| {
                if side_pad > 0.0 {
                    ui.add_space(side_pad);
                }
                ui.allocate_ui_with_layout(
                    vec2(max_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_min_width(max_w);
                        ui.set_max_width(max_w);
                        ui.spacing_mut().item_spacing.y = 14.0;

                        // Page Header
                        ui.horizontal(|ui| {
                            let (hdr_r, _) =
                                ui.allocate_exact_size(vec2(38.0, 38.0), Sense::hover());
                            ui.painter().rect_filled(hdr_r, 10.0, pal.accent_soft);
                            ui.painter().rect_stroke(
                                hdr_r,
                                10.0,
                                Stroke::new(1.0, pal.accent_border),
                                egui::StrokeKind::Inside,
                            );
                            draw_icon(ui.painter(), hdr_r.shrink(9.0), Icon::Settings, pal.accent);
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(
                                    RichText::new("Application Settings")
                                        .font(font_semibold(17.5))
                                        .color(pal.text_primary),
                                );
                                ui.label(
                                    RichText::new(
                                        "Configure appearance, hardware video decoding, stream buffering, discovery limits, and local storage.",
                                    )
                                    .font(font_ui(12.0))
                                    .color(pal.text_muted),
                                );
                            });
                        });

                        // 1. Appearance card
                        surface_card(ui, &pal, |ui| {
                            card_header(
                                ui,
                                &pal,
                                if pal.is_dark { Icon::Moon } else { Icon::Sun },
                                "Appearance",
                                "Choose your workspace theme or follow the desktop preference.",
                            );
                            ui.add_space(12.0);
                            let card_w = if inner_w >= 560.0 {
                                ((inner_w - 22.0) / 3.0).floor().max(165.0)
                            } else {
                                inner_w
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                                for (mode, title, desc, icon, is_split, bg_sw, fg_sw, dot_sw) in [
                                    (
                                        ThemeMode::System,
                                        "System",
                                        "Follow OS preference",
                                        Icon::Monitor,
                                        true,
                                        Color32::from_rgb(15, 20, 30),
                                        Color32::from_rgb(241, 245, 249),
                                        Color32::from_rgb(56, 189, 248),
                                    ),
                                    (
                                        ThemeMode::Dark,
                                        "Obsidian Dark",
                                        "Low-glare control room",
                                        Icon::Moon,
                                        false,
                                        Color32::from_rgb(7, 10, 15),
                                        Color32::from_rgb(20, 27, 40),
                                        Color32::from_rgb(56, 189, 248),
                                    ),
                                    (
                                        ThemeMode::Light,
                                        "Studio Light",
                                        "Crisp daylight workspace",
                                        Icon::Sun,
                                        false,
                                        Color32::from_rgb(226, 232, 240),
                                        Color32::WHITE,
                                        Color32::from_rgb(2, 132, 199),
                                    ),
                                ] {
                                    let selected = state.settings.theme == mode;
                                    let (rect, resp) =
                                        ui.allocate_exact_size(vec2(card_w, 72.0), Sense::click());
                                    let fill = if selected {
                                        pal.accent_soft
                                    } else if resp.hovered() {
                                        pal.bg_hover
                                    } else {
                                        pal.bg_input
                                    };
                                    let stroke = if selected {
                                        Stroke::new(1.5, pal.accent)
                                    } else {
                                        Stroke::new(1.0, pal.border_subtle)
                                    };
                                    ui.painter().rect_filled(rect, 9.0, fill);
                                    ui.painter()
                                        .rect_stroke(rect, 9.0, stroke, egui::StrokeKind::Inside);

                                    // Miniature theme preview swatch (split dark/light for System)
                                    let sw = egui::Rect::from_min_size(
                                        rect.min + vec2(12.0, 14.0),
                                        vec2(44.0, 44.0),
                                    );
                                    ui.painter().rect_filled(sw, 7.0, bg_sw);
                                    if is_split {
                                        let right_half = egui::Rect::from_min_max(
                                            pos2(sw.center().x, sw.min.y),
                                            sw.max,
                                        );
                                        ui.painter().rect_filled(
                                            right_half,
                                            CornerRadius {
                                                nw: 0,
                                                ne: 7,
                                                sw: 0,
                                                se: 7,
                                            },
                                            fg_sw,
                                        );
                                        ui.painter().circle_filled(sw.center(), 5.0, dot_sw);
                                    } else {
                                        let inner_sw = sw.shrink(8.0);
                                        ui.painter().rect_filled(inner_sw, 4.0, fg_sw);
                                        ui.painter()
                                            .circle_filled(inner_sw.center(), 4.5, dot_sw);
                                    }
                                    ui.painter().rect_stroke(
                                        sw,
                                        7.0,
                                        Stroke::new(1.0, pal.border_strong),
                                        egui::StrokeKind::Inside,
                                    );

                                    let title_fg = if selected {
                                        pal.accent
                                    } else {
                                        pal.text_primary
                                    };
                                    ui.painter().text(
                                        rect.min + vec2(68.0, 27.0),
                                        egui::Align2::LEFT_CENTER,
                                        title,
                                        font_semibold(12.5),
                                        title_fg,
                                    );
                                    ui.painter().text(
                                        rect.min + vec2(68.0, 46.0),
                                        egui::Align2::LEFT_CENTER,
                                        desc,
                                        font_ui(10.5),
                                        pal.text_muted,
                                    );

                                    // Small corner icon badge inside theme card
                                    let small_ic = egui::Rect::from_center_size(
                                        pos2(rect.max.x - 18.0, rect.min.y + 18.0),
                                        vec2(14.0, 14.0),
                                    );
                                    draw_icon(
                                        ui.painter(),
                                        small_ic,
                                        icon,
                                        if selected { pal.accent } else { pal.text_muted },
                                    );

                                    if resp.clicked() {
                                        state.settings.theme = mode;
                                        changed = true;
                                    }
                                }
                            });
                        });

                        // 2. Video Decoding & Streaming card
                        surface_card(ui, &pal, |ui| {
                            card_header(
                                ui,
                                &pal,
                                Icon::Monitor,
                                "Video Decoding & Streaming",
                                "Hardware acceleration, RTSP transport, adaptive buffering, and reconnect policy.",
                            );
                            ui.add_space(12.0);
                            ui.separator();
                            ui.add_space(10.0);

                            ui.spacing_mut().item_spacing.y = 12.0;

                            setting_row(
                                ui,
                                &pal,
                                stacked_rows,
                                label_w,
                                "Hardware Video Decoder",
                                |ui| {
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 6.0;
                                        egui::ComboBox::from_id_salt("hw_dec_cb")
                                            .selected_text(state.settings.hw_decoder.display_name())
                                            .width(combo_w)
                                            .show_ui(ui, |ui| {
                                                for b in [
                                                    HardwareDecoderBackend::Auto,
                                                    HardwareDecoderBackend::VaApi,
                                                    HardwareDecoderBackend::Nvdec,
                                                    HardwareDecoderBackend::Software,
                                                ] {
                                                    if ui
                                                        .selectable_label(
                                                            state.settings.hw_decoder == b,
                                                            b.display_name(),
                                                        )
                                                        .clicked()
                                                    {
                                                        state.settings.hw_decoder = b;
                                                        backend.apply_hw_backend(b);
                                                        changed = true;
                                                    }
                                                }
                                            });
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                            for token in backend
                                                .decoder_caps
                                                .summary()
                                                .split(',')
                                                .map(str::trim)
                                                .filter(|s| !s.is_empty())
                                            {
                                                let is_hw = token.contains("VA-API")
                                                    || token.contains("NVDEC");
                                                pill_badge(
                                                    ui,
                                                    token,
                                                    if is_hw { pal.teal } else { pal.text_secondary },
                                                    if is_hw {
                                                        Color32::from_rgba_unmultiplied(
                                                            45, 212, 191, 26,
                                                        )
                                                    } else {
                                                        pal.bg_elevated
                                                    },
                                                );
                                            }
                                        });
                                    });
                                },
                            );

                            setting_row(
                                ui,
                                &pal,
                                stacked_rows,
                                label_w,
                                "Default RTSP Transport",
                                |ui| {
                                    egui::Frame::new()
                                        .fill(pal.bg_input)
                                        .stroke(Stroke::new(1.0, pal.border_subtle))
                                        .corner_radius(CornerRadius::same(7))
                                        .inner_margin(Margin::symmetric(3, 2))
                                        .show(ui, |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing.x = 2.0;
                                                for t in [
                                                    StreamTransport::Auto,
                                                    StreamTransport::Tcp,
                                                    StreamTransport::Udp,
                                                ] {
                                                    if pill_tab(
                                                        ui,
                                                        &pal,
                                                        state.settings.default_transport == t,
                                                        t.display_name(),
                                                    )
                                                    .clicked()
                                                    {
                                                        state.settings.default_transport = t;
                                                        changed = true;
                                                    }
                                                }
                                            });
                                        });
                                },
                            );

                            setting_row(
                                ui,
                                &pal,
                                stacked_rows,
                                label_w,
                                "Auto-Upgrade Main Stream",
                                |ui| {
                                    changed |= ui
                                        .checkbox(
                                            &mut state.settings.auto_upgrade_main_on_maximize,
                                            "Use Main Stream automatically on large & maximized tiles",
                                        )
                                        .changed();
                                },
                            );

                            setting_row(
                                ui,
                                &pal,
                                stacked_rows,
                                label_w,
                                "Adaptive Jitter Buffer",
                                |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().slider_width = slider_w;
                                        changed |= ui
                                            .add(
                                                egui::Slider::new(
                                                    &mut state.settings.adaptive_jitter_ms,
                                                    40..=1000,
                                                )
                                                .show_value(false),
                                            )
                                            .changed();
                                        ui.add_space(4.0);
                                        pill_badge_fixed(
                                            ui,
                                            &format!("{} ms", state.settings.adaptive_jitter_ms),
                                            pal.accent,
                                            pal.accent_soft,
                                            pill_w,
                                        );
                                    });
                                },
                            );

                            setting_row(
                                ui,
                                &pal,
                                stacked_rows,
                                label_w,
                                "Connection Timeout",
                                |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().slider_width = slider_w;
                                        changed |= ui
                                            .add(
                                                egui::Slider::new(
                                                    &mut state.settings.connection_timeout_ms,
                                                    1000..=15000,
                                                )
                                                .show_value(false),
                                            )
                                            .changed();
                                        ui.add_space(4.0);
                                        pill_badge_fixed(
                                            ui,
                                            &format!("{} ms", state.settings.connection_timeout_ms),
                                            pal.accent,
                                            pal.accent_soft,
                                            pill_w,
                                        );
                                    });
                                },
                            );

                            setting_row(
                                ui,
                                &pal,
                                stacked_rows,
                                label_w,
                                "Max Reconnect Backoff",
                                |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().slider_width = slider_w;
                                        changed |= ui
                                            .add(
                                                egui::Slider::new(
                                                    &mut state.settings.max_reconnect_backoff_secs,
                                                    5..=120,
                                                )
                                                .show_value(false),
                                            )
                                            .changed();
                                        ui.add_space(4.0);
                                        pill_badge_fixed(
                                            ui,
                                            &format!(
                                                "{} s",
                                                state.settings.max_reconnect_backoff_secs
                                            ),
                                            pal.accent,
                                            pal.accent_soft,
                                            pill_w,
                                        );
                                    });
                                },
                            );
                        });

                        // 3. Discovery & Storage card
                        surface_card(ui, &pal, |ui| {
                            card_header(
                                ui,
                                &pal,
                                Icon::Folder,
                                "Discovery & Local Storage",
                                "Network probe pacing and output folders for local recordings and snapshots.",
                            );
                            ui.add_space(12.0);
                            ui.separator();
                            ui.add_space(10.0);

                            ui.spacing_mut().item_spacing.y = 12.0;

                            setting_row(
                                ui,
                                &pal,
                                stacked_rows,
                                label_w,
                                "Subnet Scan Rate Limit",
                                |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().slider_width = slider_w;
                                        changed |= ui
                                            .add(
                                                egui::Slider::new(
                                                    &mut state.settings.discovery_rate_limit_pps,
                                                    20..=500,
                                                )
                                                .show_value(false),
                                            )
                                            .changed();
                                        ui.add_space(4.0);
                                        pill_badge_fixed(
                                            ui,
                                            &format!(
                                                "{} pps",
                                                state.settings.discovery_rate_limit_pps
                                            ),
                                            pal.accent,
                                            pal.accent_soft,
                                            pill_w,
                                        );
                                    });
                                },
                            );

                            setting_row(
                                ui,
                                &pal,
                                stacked_rows,
                                label_w,
                                "Local Recordings Folder",
                                |ui| {
                                    ui.horizontal(|ui| {
                                        changed |= ui
                                            .add(
                                                egui::TextEdit::singleline(
                                                    &mut state.settings.local_recording_dir,
                                                )
                                                .font(font_ui(11.5))
                                                .desired_width(dir_input_w),
                                            )
                                            .changed();
                                        if secondary_button(
                                            ui,
                                            &pal,
                                            Some(Icon::Folder),
                                            "Browse",
                                        )
                                        .clicked()
                                            && let Some(dir) =
                                                pick_directory("Select Recordings Folder")
                                        {
                                            state.settings.local_recording_dir =
                                                dir.to_string_lossy().to_string();
                                            changed = true;
                                        }
                                    });
                                },
                            );

                            setting_row(
                                ui,
                                &pal,
                                stacked_rows,
                                label_w,
                                "Snapshots Folder",
                                |ui| {
                                    ui.horizontal(|ui| {
                                        changed |= ui
                                            .add(
                                                egui::TextEdit::singleline(
                                                    &mut state.settings.snapshot_dir,
                                                )
                                                .font(font_ui(11.5))
                                                .desired_width(dir_input_w),
                                            )
                                            .changed();
                                        if secondary_button(
                                            ui,
                                            &pal,
                                            Some(Icon::Folder),
                                            "Browse",
                                        )
                                        .clicked()
                                            && let Some(dir) =
                                                pick_directory("Select Snapshots Folder")
                                        {
                                            state.settings.snapshot_dir =
                                                dir.to_string_lossy().to_string();
                                            changed = true;
                                        }
                                    });
                                },
                            );
                        });
                    },
                );
            });
        });

    if changed {
        let _ = backend.repo.save_settings(&state.settings);
    }
}

fn setting_row(
    ui: &mut egui::Ui,
    pal: &Palette,
    stacked: bool,
    label_w: f32,
    label: &str,
    add_control: impl FnOnce(&mut egui::Ui),
) {
    if stacked {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(
                RichText::new(label)
                    .font(font_ui(12.5))
                    .color(pal.text_primary),
            );
            add_control(ui);
        });
    } else {
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                vec2(label_w, 26.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.label(
                        RichText::new(label)
                            .font(font_ui(12.5))
                            .color(pal.text_primary),
                    );
                },
            );
            ui.add_space(8.0);
            add_control(ui);
        });
    }
}
