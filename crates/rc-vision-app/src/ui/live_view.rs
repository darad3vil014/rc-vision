use crate::backend::AppBackend;
use crate::state::{DragCameraPayload, UiState};
use crate::theme::{Palette, font_medium, font_semibold, font_ui, palette};
use crate::ui::icons::{Icon, draw_icon};
use crate::ui::widgets::{icon_button, pill_badge, secondary_button};
use crate::video_renderer::paint_video_frame;
use chrono::Utc;
use egui::{Color32, CornerRadius, Margin, Pos2, Rect, RichText, Sense, Stroke, pos2, vec2};
use rc_vision_core::{AspectRatioMode, LayoutConfig, LayoutPreset, SnapshotFormat, StreamKind};
use rc_vision_media::{StreamStatus, save_snapshot};
use std::path::PathBuf;

// Always use bright foregrounds on top of translucent dark video HUD pills (both dark & light themes).
const HUD_TEXT_PRIMARY: Color32 = Color32::from_rgb(241, 245, 249);
const HUD_TEXT_SECONDARY: Color32 = Color32::from_rgb(191, 206, 224);
const HUD_HOVER_BG: Color32 = Color32::from_rgba_premultiplied(32, 32, 32, 32);

pub fn show_live_view(ui: &mut egui::Ui, state: &mut UiState, backend: &mut AppBackend) {
    let pal = palette(state.is_dark);

    // Sleek compact sub-toolbar (layout presets & fullscreen live in top command bar).
    if !state.is_fullscreen {
        render_live_subbar(ui, state, backend, &pal);
        ui.add_space(6.0);
    }

    // Ensure GStreamer streams match the currently visible slots.
    sync_all_active_streams(state, backend);

    let avail = ui.available_rect_before_wrap();
    let mut swap_slots: Option<(usize, usize)> = None;
    let mut drop_assign: Option<(usize, DragCameraPayload)> = None;
    let mut toggle_maximize: Option<usize> = None;
    let mut toggle_rec: Option<usize> = None;
    let mut snapshot_req: Option<(usize, SnapshotFormat)> = None;
    let mut clear_slot_req: Option<usize> = None;

    if let Some(max_idx) = state.maximized_slot {
        render_single_panel(
            ui,
            avail,
            max_idx,
            true,
            state,
            backend,
            &pal,
            &mut swap_slots,
            &mut drop_assign,
            &mut toggle_maximize,
            &mut toggle_rec,
            &mut snapshot_req,
            &mut clear_slot_req,
        );
    } else {
        let rects = compute_layout_rects(avail, state.active_layout.preset);
        for (idx, rect) in rects.into_iter().enumerate() {
            if idx >= state.active_layout.slots.len() {
                break;
            }
            let prefer_main = should_prefer_main(state, idx);
            render_single_panel(
                ui,
                rect,
                idx,
                prefer_main,
                state,
                backend,
                &pal,
                &mut swap_slots,
                &mut drop_assign,
                &mut toggle_maximize,
                &mut toggle_rec,
                &mut snapshot_req,
                &mut clear_slot_req,
            );
        }
    }

    if let Some((a, b)) = swap_slots
        && a < state.active_layout.slots.len()
        && b < state.active_layout.slots.len()
        && a != b
    {
        state.active_layout.slots.swap(a, b);
        state.active_layout.slots[a].slot_index = a;
        state.active_layout.slots[b].slot_index = b;
        sync_all_active_streams(state, backend);
    }

    if let Some((target_idx, payload)) = drop_assign {
        if let Some(src_idx) = payload.source_slot {
            if src_idx < state.active_layout.slots.len()
                && target_idx < state.active_layout.slots.len()
                && src_idx != target_idx
            {
                state.active_layout.slots.swap(src_idx, target_idx);
                state.active_layout.slots[src_idx].slot_index = src_idx;
                state.active_layout.slots[target_idx].slot_index = target_idx;
            }
        } else if let Some(slot) = state.active_layout.slots.get_mut(target_idx) {
            slot.device_id = Some(payload.device_id);
            slot.channel_id = Some(payload.channel_id);
            slot.digital_zoom = 1.0;
            slot.pan_x = 0.0;
            slot.pan_y = 0.0;
        }
        state.selected_slot = target_idx;
        sync_all_active_streams(state, backend);
    }

    if let Some(idx) = toggle_maximize {
        if state.maximized_slot == Some(idx) {
            state.maximized_slot = None;
        } else {
            state.maximized_slot = Some(idx);
            state.selected_slot = idx;
        }
        sync_all_active_streams(state, backend);
    }

    if let Some(idx) = toggle_rec {
        backend.toggle_slot_recording(idx, &state.settings.local_recording_dir);
    }

    if let Some((idx, fmt)) = snapshot_req {
        capture_slot_snapshot(idx, fmt, state, backend);
    }

    if let Some(idx) = clear_slot_req {
        if let Some(slot) = state.active_layout.slots.get_mut(idx) {
            slot.device_id = None;
            slot.channel_id = None;
            slot.digital_zoom = 1.0;
            slot.pan_x = 0.0;
            slot.pan_y = 0.0;
        }
        backend.stop_live_slot(idx);
        if state.maximized_slot == Some(idx) {
            state.maximized_slot = None;
        }
    }
}

fn render_live_subbar(
    ui: &mut egui::Ui,
    state: &mut UiState,
    backend: &mut AppBackend,
    pal: &Palette,
) {
    let narrow = ui.available_width() < 760.0;
    egui::Frame::new()
        .fill(pal.bg_rail)
        .stroke(Stroke::new(1.0, pal.border_subtle))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);

                if let Some(max_idx) = state.maximized_slot {
                    pill_badge(
                        ui,
                        &format!("MAXIMIZED · SLOT {}", max_idx + 1),
                        pal.accent,
                        pal.accent_soft,
                    );
                    if secondary_button(ui, pal, Some(Icon::Restore), "Restore Grid").clicked() {
                        state.maximized_slot = None;
                        sync_all_active_streams(state, backend);
                    }
                    ui.separator();
                }

                // Custom grid dimensions
                ui.label(
                    RichText::new("Grid")
                        .font(font_medium(11.0))
                        .color(pal.text_muted),
                );
                ui.add(
                    egui::DragValue::new(&mut state.custom_rows)
                        .range(1..=4)
                        .prefix("R "),
                );
                ui.label(RichText::new("×").font(font_ui(11.0)).color(pal.text_muted));
                ui.add(
                    egui::DragValue::new(&mut state.custom_cols)
                        .range(1..=4)
                        .prefix("C "),
                );
                if secondary_button(ui, pal, None, "Apply").clicked() {
                    let preset = LayoutPreset::Custom {
                        rows: state.custom_rows,
                        cols: state.custom_cols,
                    };
                    state.maximized_slot = None;
                    state.active_layout.resize_for_preset(preset);
                    sync_all_active_streams(state, backend);
                }

                ui.separator();

                // Saved layout selector
                ui.label(
                    RichText::new("Layout")
                        .font(font_medium(11.0))
                        .color(pal.text_muted),
                );
                let combo_w = if narrow { 120.0 } else { 150.0 };
                egui::ComboBox::from_id_salt("saved_layout_picker")
                    .selected_text(RichText::new(&state.active_layout.name).font(font_ui(12.0)))
                    .width(combo_w)
                    .show_ui(ui, |ui| {
                        for saved in state.saved_layouts.clone() {
                            if ui
                                .selectable_label(saved.id == state.active_layout.id, &saved.name)
                                .clicked()
                            {
                                state.maximized_slot = None;
                                state.active_layout = saved;
                                sync_all_active_streams(state, backend);
                            }
                        }
                    });

                // Save layout controls flow cleanly on right when wide or wrap cleanly when narrow.
                let save_input_w = if narrow { 115.0 } else { 140.0 };
                let save_cluster = |ui: &mut egui::Ui,
                                    state: &mut UiState,
                                    backend: &mut AppBackend| {
                    egui::Frame::new()
                        .fill(pal.bg_input)
                        .stroke(Stroke::new(1.0, pal.border_subtle))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut state.new_layout_name)
                                    .hint_text("Save layout as...")
                                    .frame(egui::Frame::NONE)
                                    .desired_width(save_input_w),
                            );
                        });
                    if secondary_button(ui, pal, Some(Icon::Plus), "Save").clicked() {
                        let name = if state.new_layout_name.trim().is_empty() {
                            state.active_layout.preset.display_name()
                        } else {
                            state.new_layout_name.trim().to_string()
                        };
                        let mut to_save = state.active_layout.clone();
                        to_save.id = uuid::Uuid::new_v4();
                        to_save.name = name;
                        if backend.repo.save_layout(&to_save).is_ok() {
                            state.saved_layouts = backend.repo.list_layouts().unwrap_or_default();
                            state.active_layout = to_save;
                            state.new_layout_name.clear();
                            state.push_toast(false, "Saved viewing layout");
                        }
                    }
                };

                if !narrow && ui.available_width() >= 230.0 {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Reverse order inside right_to_left so Save stays at the far right edge.
                        if secondary_button(ui, pal, Some(Icon::Plus), "Save").clicked() {
                            let name = if state.new_layout_name.trim().is_empty() {
                                state.active_layout.preset.display_name()
                            } else {
                                state.new_layout_name.trim().to_string()
                            };
                            let mut to_save = state.active_layout.clone();
                            to_save.id = uuid::Uuid::new_v4();
                            to_save.name = name;
                            if backend.repo.save_layout(&to_save).is_ok() {
                                state.saved_layouts =
                                    backend.repo.list_layouts().unwrap_or_default();
                                state.active_layout = to_save;
                                state.new_layout_name.clear();
                                state.push_toast(false, "Saved viewing layout");
                            }
                        }
                        egui::Frame::new()
                            .fill(pal.bg_input)
                            .stroke(Stroke::new(1.0, pal.border_subtle))
                            .corner_radius(CornerRadius::same(7))
                            .inner_margin(Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.new_layout_name)
                                        .hint_text("Save layout as...")
                                        .frame(egui::Frame::NONE)
                                        .desired_width(save_input_w),
                                );
                            });
                    });
                } else {
                    save_cluster(ui, state, backend);
                }
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn render_single_panel(
    ui: &mut egui::Ui,
    rect: Rect,
    slot_idx: usize,
    is_single_or_max: bool,
    state: &mut UiState,
    backend: &mut AppBackend,
    pal: &Palette,
    _swap_slots: &mut Option<(usize, usize)>,
    drop_assign: &mut Option<(usize, DragCameraPayload)>,
    toggle_maximize: &mut Option<usize>,
    toggle_rec: &mut Option<usize>,
    snapshot_req: &mut Option<(usize, SnapshotFormat)>,
    clear_slot_req: &mut Option<usize>,
) {
    let slot = state.active_layout.slots[slot_idx].clone();
    let is_selected = state.selected_slot == slot_idx;
    let is_hovered = ui.rect_contains_pointer(rect);
    let corner = CornerRadius::same(8);

    let mut panel_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    panel_ui.set_clip_rect(rect);

    let panel_bg = if slot.is_assigned() {
        Color32::from_rgb(4, 6, 10)
    } else if pal.is_dark {
        Color32::from_rgb(10, 14, 21)
    } else {
        Color32::from_rgb(233, 238, 245)
    };
    panel_ui.painter().rect_filled(rect, corner, panel_bg);

    let interaction_resp = panel_ui.interact(
        rect,
        panel_ui.make_persistent_id(("live_panel_interact", slot_idx)),
        Sense::click_and_drag(),
    );
    if interaction_resp.clicked() {
        state.selected_slot = slot_idx;
    }
    if interaction_resp.double_clicked() && slot.is_assigned() {
        *toggle_maximize = Some(slot_idx);
    }

    // Accept drag-and-drop camera assignment from sidebar or another panel.
    let dnd_hovering = interaction_resp
        .dnd_hover_payload::<DragCameraPayload>()
        .is_some();
    if let Some(payload) = interaction_resp.dnd_release_payload::<DragCameraPayload>() {
        *drop_assign = Some((slot_idx, (*payload).clone()));
    }

    if let (Some(dev_id), Some(ch_id)) = (slot.device_id, slot.channel_id) {
        // Digital zoom via scroll wheel + pointer drag panning when zoomed.
        if is_hovered {
            let scroll_y = panel_ui.ctx().input(|i| i.smooth_scroll_delta.y);
            if scroll_y.abs() > 0.5
                && let Some(s) = state.active_layout.slots.get_mut(slot_idx)
            {
                let delta = if scroll_y > 0.0 { 1.12 } else { 0.89 };
                s.digital_zoom = (s.digital_zoom * delta).clamp(1.0, 8.0);
                if s.digital_zoom <= 1.01 {
                    s.digital_zoom = 1.0;
                    s.pan_x = 0.0;
                    s.pan_y = 0.0;
                }
            }
        }
        if interaction_resp.dragged() && slot.digital_zoom > 1.01 {
            let delta = interaction_resp.drag_delta();
            if let Some(s) = state.active_layout.slots.get_mut(slot_idx) {
                s.pan_x =
                    (s.pan_x - delta.x / (rect.width().max(1.0) * s.digital_zoom)).clamp(-0.5, 0.5);
                s.pan_y = (s.pan_y - delta.y / (rect.height().max(1.0) * s.digital_zoom))
                    .clamp(-0.5, 0.5);
            }
        }

        // Paint live decoded GPU frame if available.
        let status_and_stats = backend.get_live_status(slot_idx);
        let maybe_frame = backend
            .live_slots
            .get(&slot_idx)
            .and_then(|h| h.stream.frame_slot().snapshot());

        if let Some(frame) = maybe_frame {
            paint_video_frame(
                &mut panel_ui,
                rect.shrink(1.5),
                slot_idx as u64,
                frame,
                slot.aspect_ratio,
                slot.digital_zoom,
                slot.pan_x,
                slot.pan_y,
            );
        } else {
            render_connecting_state(&mut panel_ui, rect, status_and_stats.as_ref(), pal);
        }

        let (st_status, st_stats) =
            status_and_stats.unwrap_or((StreamStatus::Connecting, Default::default()));
        let conn_color = match st_status {
            StreamStatus::Playing => pal.ok,
            StreamStatus::Reconnecting { .. } | StreamStatus::Connecting => pal.warn,
            StreamStatus::Error(_) | StreamStatus::Idle => pal.danger,
        };
        let label = state.selected_device_channel_label(dev_id, ch_id);
        let eff_kind = slot.effective_stream_kind(
            is_single_or_max && state.settings.auto_upgrade_main_on_maximize,
        );
        let stream_label = match eff_kind {
            StreamKind::Main => "MAIN",
            StreamKind::Sub => "SUB",
            StreamKind::Third => "3RD",
        };
        let show_telemetry = st_stats.width > 0 && rect.width() >= 420.0;
        let show_full_dock = rect.width() >= 400.0;

        // Top HUD overlay row: prevents name pill & telemetry pill from ever colliding.
        let top_rect = Rect::from_min_size(
            rect.min + vec2(8.0, 8.0),
            vec2((rect.width() - 16.0).max(40.0), 26.0),
        );
        let mut top_ui = panel_ui.new_child(egui::UiBuilder::new().max_rect(top_rect));
        top_ui.horizontal(|ui| {
            let reserved_right = if show_telemetry { 165.0 } else { 0.0 };
            let avail_for_name_pill = (ui.available_width() - reserved_right).max(80.0);
            let max_chars = ((avail_for_name_pill - 96.0) / 6.8).clamp(8.0, 36.0) as usize;

            egui::Frame::new()
                .fill(pal.glass_bg)
                .stroke(Stroke::new(1.0, pal.glass_border))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(9, 3))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.dnd_drag_source(
                        ui.make_persistent_id(("panel_drag_src", slot_idx)),
                        DragCameraPayload {
                            device_id: dev_id,
                            channel_id: ch_id,
                            source_slot: Some(slot_idx),
                        },
                        |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                ui.label(RichText::new("●").font(font_ui(8.5)).color(conn_color));
                                ui.label(
                                    RichText::new(truncate_chars(&label, max_chars))
                                        .font(font_semibold(11.5))
                                        .color(HUD_TEXT_PRIMARY),
                                );
                            });
                        },
                    )
                    .response
                    .on_hover_text("Drag to swap with another panel");

                    if st_stats.recording_active {
                        let pulse = ((ui.input(|i| i.time) * 3.0).sin() * 0.5 + 0.5) as f32;
                        let rec_fg = Color32::from_rgb(
                            255,
                            (70.0 + pulse * 45.0) as u8,
                            (70.0 + pulse * 45.0) as u8,
                        );
                        egui::Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(239, 68, 68, 52))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(6, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("● REC")
                                        .font(font_semibold(9.5))
                                        .color(rec_fg),
                                );
                            });
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(120));
                    }

                    let stream_resp = ui.add(
                        egui::Button::new(
                            RichText::new(stream_label).font(font_semibold(9.5)).color(
                                if eff_kind == StreamKind::Main {
                                    pal.accent
                                } else {
                                    HUD_TEXT_SECONDARY
                                },
                            ),
                        )
                        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 20))
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(12))
                        .min_size(vec2(34.0, 16.0)),
                    );
                    if stream_resp
                        .on_hover_text("Click to toggle Main / Sub stream")
                        .clicked()
                        && let Some(s) = state.active_layout.slots.get_mut(slot_idx)
                    {
                        s.stream_override = Some(match eff_kind {
                            StreamKind::Main => StreamKind::Sub,
                            _ => StreamKind::Main,
                        });
                    }
                });

            if show_telemetry {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::Frame::new()
                        .fill(pal.glass_bg)
                        .stroke(Stroke::new(1.0, pal.glass_border))
                        .corner_radius(CornerRadius::same(255))
                        .inner_margin(Margin::symmetric(9, 3))
                        .show(ui, |ui| {
                            let tele = format!(
                                "{}×{} · {:.0}fps · {}kbps",
                                st_stats.width,
                                st_stats.height,
                                st_stats.fps,
                                st_stats.bitrate_kbps
                            );
                            ui.label(
                                RichText::new(tele)
                                    .font(font_medium(10.0))
                                    .color(HUD_TEXT_SECONDARY),
                            );
                        });
                });
            }
        });

        // Bottom-center floating glass action dock (tightly centered for every tile size).
        if (is_hovered || is_selected) && rect.height() >= 100.0 && rect.width() >= 165.0 {
            let pill_w: f32 = if show_full_dock { 366.0 } else { 158.0 };
            let dock_w = pill_w.min((rect.width() - 16.0).max(150.0));
            let dock_rect = Rect::from_center_size(
                pos2(rect.center().x, rect.max.y - 24.0),
                vec2(dock_w, 32.0),
            );
            let mut dock_ui = panel_ui.new_child(egui::UiBuilder::new().max_rect(dock_rect));
            egui::Frame::new()
                .fill(pal.glass_bg)
                .stroke(Stroke::new(1.0, pal.glass_border))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(Margin::symmetric(8, 3))
                .show(&mut dock_ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;

                        if icon_button(
                            ui,
                            24.0,
                            Icon::Snapshot,
                            false,
                            HUD_TEXT_PRIMARY,
                            pal.accent,
                            HUD_HOVER_BG,
                            HUD_HOVER_BG,
                            "Capture PNG snapshot",
                        )
                        .clicked()
                        {
                            *snapshot_req = Some((slot_idx, SnapshotFormat::Png));
                        }

                        if icon_button(
                            ui,
                            24.0,
                            if st_stats.recording_active {
                                Icon::Stop
                            } else {
                                Icon::Record
                            },
                            st_stats.recording_active,
                            HUD_TEXT_PRIMARY,
                            pal.danger,
                            HUD_HOVER_BG,
                            Color32::from_rgba_unmultiplied(239, 68, 68, 60),
                            "Start / Stop local MP4 recording",
                        )
                        .clicked()
                        {
                            *toggle_rec = Some(slot_idx);
                        }

                        if icon_button(
                            ui,
                            24.0,
                            if slot.audio_enabled {
                                Icon::AudioOn
                            } else {
                                Icon::AudioOff
                            },
                            slot.audio_enabled,
                            HUD_TEXT_SECONDARY,
                            pal.accent,
                            HUD_HOVER_BG,
                            pal.accent_soft,
                            "Toggle camera audio",
                        )
                        .clicked()
                            && let Some(s) = state.active_layout.slots.get_mut(slot_idx)
                        {
                            s.audio_enabled = !s.audio_enabled;
                        }

                        if show_full_dock {
                            draw_dock_divider(ui, pal.glass_border);

                            if icon_button(
                                ui,
                                22.0,
                                Icon::ZoomOut,
                                false,
                                HUD_TEXT_SECONDARY,
                                pal.accent,
                                HUD_HOVER_BG,
                                HUD_HOVER_BG,
                                "Zoom out",
                            )
                            .clicked()
                                && let Some(s) = state.active_layout.slots.get_mut(slot_idx)
                            {
                                s.digital_zoom = (s.digital_zoom / 1.25).clamp(1.0, 8.0);
                                if s.digital_zoom <= 1.01 {
                                    s.digital_zoom = 1.0;
                                    s.pan_x = 0.0;
                                    s.pan_y = 0.0;
                                }
                            }

                            let zoom_btn = ui.add(
                                egui::Button::new(
                                    RichText::new(format!("{:.1}×", slot.digital_zoom))
                                        .font(font_medium(10.0))
                                        .color(if slot.digital_zoom > 1.01 {
                                            pal.accent
                                        } else {
                                            HUD_TEXT_SECONDARY
                                        }),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .min_size(vec2(34.0, 20.0)),
                            );
                            if zoom_btn
                                .on_hover_text("Reset digital zoom to 1.0×")
                                .clicked()
                                && let Some(s) = state.active_layout.slots.get_mut(slot_idx)
                            {
                                s.digital_zoom = 1.0;
                                s.pan_x = 0.0;
                                s.pan_y = 0.0;
                            }

                            if icon_button(
                                ui,
                                22.0,
                                Icon::ZoomIn,
                                false,
                                HUD_TEXT_SECONDARY,
                                pal.accent,
                                HUD_HOVER_BG,
                                HUD_HOVER_BG,
                                "Zoom in (scroll wheel also works)",
                            )
                            .clicked()
                                && let Some(s) = state.active_layout.slots.get_mut(slot_idx)
                            {
                                s.digital_zoom = (s.digital_zoom * 1.25).clamp(1.0, 8.0);
                            }

                            draw_dock_divider(ui, pal.glass_border);

                            egui::ComboBox::from_id_salt(("aspect_cb", slot_idx))
                                .selected_text(
                                    RichText::new(slot.aspect_ratio.display_name())
                                        .font(font_ui(10.5))
                                        .color(HUD_TEXT_PRIMARY),
                                )
                                .width(78.0)
                                .show_ui(ui, |ui| {
                                    for mode in [
                                        AspectRatioMode::Preserve,
                                        AspectRatioMode::FillCrop,
                                        AspectRatioMode::Ratio16x9,
                                        AspectRatioMode::Ratio4x3,
                                        AspectRatioMode::Stretch,
                                    ] {
                                        if ui
                                            .selectable_label(
                                                slot.aspect_ratio == mode,
                                                mode.display_name(),
                                            )
                                            .clicked()
                                            && let Some(s) =
                                                state.active_layout.slots.get_mut(slot_idx)
                                        {
                                            s.aspect_ratio = mode;
                                        }
                                    }
                                });
                        }

                        draw_dock_divider(ui, pal.glass_border);

                        if icon_button(
                            ui,
                            24.0,
                            if state.maximized_slot == Some(slot_idx) {
                                Icon::Restore
                            } else {
                                Icon::Maximize
                            },
                            state.maximized_slot == Some(slot_idx),
                            HUD_TEXT_PRIMARY,
                            pal.accent,
                            HUD_HOVER_BG,
                            pal.accent_soft,
                            "Maximize / Restore panel (double-click)",
                        )
                        .clicked()
                        {
                            *toggle_maximize = Some(slot_idx);
                        }

                        if icon_button(
                            ui,
                            24.0,
                            Icon::Close,
                            false,
                            HUD_TEXT_SECONDARY,
                            pal.danger,
                            Color32::from_rgba_unmultiplied(239, 68, 68, 55),
                            HUD_HOVER_BG,
                            "Close stream",
                        )
                        .clicked()
                        {
                            *clear_slot_req = Some(slot_idx);
                        }
                    });
                });
        }
    } else {
        // Empty slot placeholder with clean dashed border & responsive sizing.
        if dnd_hovering {
            panel_ui
                .painter()
                .rect_filled(rect.shrink(2.0), corner, pal.accent_soft);
        }
        draw_dashed_rounded_rect(
            panel_ui.painter(),
            rect.shrink(8.0),
            if dnd_hovering {
                Stroke::new(2.0, pal.accent)
            } else {
                Stroke::new(1.0, pal.border_strong.linear_multiply(0.55))
            },
        );
        let tiny = rect.height() < 120.0 || rect.width() < 190.0;
        let icon_y_off = if tiny { -10.0 } else { -16.0 };
        let icon_size = if tiny { 22.0 } else { 28.0 };
        let icon_rect = Rect::from_center_size(
            pos2(rect.center().x, rect.center().y + icon_y_off),
            vec2(icon_size, icon_size),
        );
        draw_icon(
            panel_ui.painter(),
            icon_rect,
            Icon::Camera,
            if dnd_hovering {
                pal.accent
            } else {
                pal.text_muted.linear_multiply(0.75)
            },
        );
        let slot_label = if dnd_hovering {
            format!("DROP · SLOT {}", slot_idx + 1)
        } else {
            format!("SLOT {}", slot_idx + 1)
        };
        panel_ui.painter().text(
            pos2(
                rect.center().x,
                rect.center().y + if tiny { 11.0 } else { 12.0 },
            ),
            egui::Align2::CENTER_CENTER,
            slot_label,
            font_semibold(if tiny { 10.0 } else { 11.0 }),
            if dnd_hovering {
                pal.accent
            } else {
                pal.text_muted
            },
        );
        if !tiny && !dnd_hovering && rect.width() >= 250.0 {
            panel_ui.painter().text(
                pos2(rect.center().x, rect.center().y + 30.0),
                egui::Align2::CENTER_CENTER,
                "Drag a camera here or double-click in drawer",
                font_ui(10.5),
                pal.text_muted.linear_multiply(0.75),
            );
        }
    }

    // Outer frame stroke highlighting drag-hover or active selection.
    let (stroke_w, border_color) = if dnd_hovering {
        (2.0, pal.accent)
    } else if is_selected {
        (1.6, pal.accent)
    } else {
        (1.0, pal.border_subtle)
    };
    panel_ui.painter().rect_stroke(
        rect,
        corner,
        Stroke::new(stroke_w, border_color),
        egui::StrokeKind::Inside,
    );
}

fn draw_dock_divider(ui: &mut egui::Ui, color: Color32) {
    let (sep_r, _) = ui.allocate_exact_size(vec2(6.0, 14.0), Sense::hover());
    ui.painter().line_segment(
        [
            pos2(sep_r.center().x, sep_r.min.y),
            pos2(sep_r.center().x, sep_r.max.y),
        ],
        Stroke::new(1.0, color),
    );
}

fn render_connecting_state(
    panel_ui: &mut egui::Ui,
    rect: Rect,
    status_and_stats: Option<&(StreamStatus, rc_vision_media::StreamStats)>,
    pal: &Palette,
) {
    let box_w = (rect.width() - 20.0).clamp(90.0, 320.0);
    let box_h = (rect.height() - 20.0).clamp(50.0, 90.0);
    let center_rect = Rect::from_center_size(rect.center(), vec2(box_w, box_h));
    let mut overlay_ui = panel_ui.new_child(egui::UiBuilder::new().max_rect(center_rect));
    overlay_ui.vertical_centered(|ui| match status_and_stats.map(|(st, _)| st) {
        Some(StreamStatus::Reconnecting { attempt, reason }) => {
            ui.add(egui::Spinner::new().size(20.0).color(pal.warn));
            ui.add_space(6.0);
            pill_badge(
                ui,
                &format!("RECONNECTING · #{attempt}"),
                pal.warn,
                pal.warn_soft,
            );
            if box_h >= 76.0 {
                ui.add_space(3.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(truncate_chars(reason, 64))
                            .font(font_ui(10.5))
                            .color(HUD_TEXT_SECONDARY),
                    )
                    .truncate(),
                );
            }
        }
        Some(StreamStatus::Error(err)) => {
            pill_badge(ui, "STREAM ERROR", pal.danger, pal.danger_soft);
            if box_h >= 66.0 {
                ui.add_space(5.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(truncate_chars(err, 90))
                            .font(font_ui(11.0))
                            .color(HUD_TEXT_SECONDARY),
                    )
                    .wrap(),
                );
            }
        }
        _ => {
            ui.add(egui::Spinner::new().size(20.0).color(pal.accent));
            ui.add_space(6.0);
            ui.label(
                RichText::new("CONNECTING")
                    .font(font_semibold(10.5))
                    .color(HUD_TEXT_SECONDARY),
            );
        }
    });
}

fn draw_dashed_rounded_rect(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    let dash = 10.0;
    let gap = 7.0;
    let r = 8.0;

    let draw_dashed = |p0: Pos2, p1: Pos2| {
        let dir = p1 - p0;
        let len = dir.length();
        if len <= 0.1 {
            return;
        }
        let unit = dir / len;
        let mut t = 0.0;
        while t < len {
            let end = (t + dash).min(len);
            painter.line_segment([p0 + unit * t, p0 + unit * end], stroke);
            t += dash + gap;
        }
    };

    draw_dashed(
        pos2(rect.min.x + r, rect.min.y),
        pos2(rect.max.x - r, rect.min.y),
    );
    draw_dashed(
        pos2(rect.min.x + r, rect.max.y),
        pos2(rect.max.x - r, rect.max.y),
    );
    draw_dashed(
        pos2(rect.min.x, rect.min.y + r),
        pos2(rect.min.x, rect.max.y - r),
    );
    draw_dashed(
        pos2(rect.max.x, rect.min.y + r),
        pos2(rect.max.x, rect.max.y - r),
    );
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let head: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{head}…")
    }
}

pub fn sync_all_active_streams(state: &UiState, backend: &mut AppBackend) {
    let visible_count = if state.maximized_slot.is_some() {
        1
    } else {
        state.active_layout.preset.slot_count()
    };

    // Stop streams no longer in active visible slots.
    let active_indices: Vec<usize> = backend.live_slots.keys().copied().collect();
    for idx in active_indices {
        let should_keep = if let Some(max_idx) = state.maximized_slot {
            idx == max_idx
        } else {
            idx < visible_count
                && state
                    .active_layout
                    .slots
                    .get(idx)
                    .is_some_and(|s| s.is_assigned())
        };
        if !should_keep {
            backend.stop_live_slot(idx);
        }
    }

    for (idx, slot) in state.active_layout.slots.iter().enumerate() {
        if let Some(max_idx) = state.maximized_slot {
            if idx != max_idx {
                continue;
            }
        } else if idx >= visible_count {
            continue;
        }
        if let (Some(dev_id), Some(ch_id)) = (slot.device_id, slot.channel_id)
            && let Some(dev) = state.find_device(dev_id)
        {
            let prefer_main = should_prefer_main(state, idx);
            let desired_kind = slot.effective_stream_kind(prefer_main);
            backend.ensure_live_stream(
                idx,
                dev,
                ch_id,
                desired_kind,
                slot.audio_enabled,
                &state.settings,
            );
        }
    }
}

fn capture_slot_snapshot(
    slot_idx: usize,
    format: SnapshotFormat,
    state: &mut UiState,
    backend: &AppBackend,
) {
    let Some(handle) = backend.live_slots.get(&slot_idx) else {
        state.push_toast(true, "No active stream in selected panel");
        return;
    };
    let Some(frame) = handle.stream.frame_slot().snapshot() else {
        state.push_toast(true, "No video frame decoded yet");
        return;
    };
    let ext = match format {
        SnapshotFormat::Png => "png",
        SnapshotFormat::Jpeg => "jpg",
    };
    let filename = format!(
        "snap_{}_{}.{ext}",
        slot_idx + 1,
        Utc::now().format("%Y%m%d_%H%M%S")
    );
    let path = PathBuf::from(&state.settings.snapshot_dir).join(&filename);
    match save_snapshot(&frame, &path, format) {
        Ok(()) => state.push_toast(false, format!("Saved snapshot to {}", path.display())),
        Err(e) => state.push_toast(true, format!("Snapshot failed: {e}")),
    }
}

pub fn compute_layout_rects(area: Rect, preset: LayoutPreset) -> Vec<Rect> {
    let gap = 6.0;
    match preset {
        LayoutPreset::Single1x1 => vec![area],
        LayoutPreset::Grid2x2 => grid_rects(area, 2, 2, gap),
        LayoutPreset::Grid3x3 => grid_rects(area, 3, 3, gap),
        LayoutPreset::Grid4x4 => grid_rects(area, 4, 4, gap),
        LayoutPreset::Custom { rows, cols } => grid_rects(area, rows.max(1), cols.max(1), gap),
        LayoutPreset::Focus1Plus5 => {
            // 3x3 logical grid: top-left 2x2 is slot 0, right column has 2 slots, bottom row has 3 slots.
            let cw = (area.width() - gap * 2.0) / 3.0;
            let ch = (area.height() - gap * 2.0) / 3.0;
            let x0 = area.min.x;
            let y0 = area.min.y;
            vec![
                Rect::from_min_size(pos2(x0, y0), vec2(cw * 2.0 + gap, ch * 2.0 + gap)),
                Rect::from_min_size(pos2(x0 + (cw + gap) * 2.0, y0), vec2(cw, ch)),
                Rect::from_min_size(pos2(x0 + (cw + gap) * 2.0, y0 + ch + gap), vec2(cw, ch)),
                Rect::from_min_size(pos2(x0, y0 + (ch + gap) * 2.0), vec2(cw, ch)),
                Rect::from_min_size(pos2(x0 + cw + gap, y0 + (ch + gap) * 2.0), vec2(cw, ch)),
                Rect::from_min_size(
                    pos2(x0 + (cw + gap) * 2.0, y0 + (ch + gap) * 2.0),
                    vec2(cw, ch),
                ),
            ]
        }
        LayoutPreset::Focus1Plus7 => {
            let cw = (area.width() - gap * 3.0) / 4.0;
            let ch = (area.height() - gap * 3.0) / 4.0;
            let x0 = area.min.x;
            let y0 = area.min.y;
            vec![
                Rect::from_min_size(
                    pos2(x0, y0),
                    vec2(cw * 3.0 + gap * 2.0, ch * 3.0 + gap * 2.0),
                ),
                Rect::from_min_size(pos2(x0 + (cw + gap) * 3.0, y0), vec2(cw, ch)),
                Rect::from_min_size(pos2(x0 + (cw + gap) * 3.0, y0 + ch + gap), vec2(cw, ch)),
                Rect::from_min_size(
                    pos2(x0 + (cw + gap) * 3.0, y0 + (ch + gap) * 2.0),
                    vec2(cw, ch),
                ),
                Rect::from_min_size(pos2(x0, y0 + (ch + gap) * 3.0), vec2(cw, ch)),
                Rect::from_min_size(pos2(x0 + cw + gap, y0 + (ch + gap) * 3.0), vec2(cw, ch)),
                Rect::from_min_size(
                    pos2(x0 + (cw + gap) * 2.0, y0 + (ch + gap) * 3.0),
                    vec2(cw, ch),
                ),
                Rect::from_min_size(
                    pos2(x0 + (cw + gap) * 3.0, y0 + (ch + gap) * 3.0),
                    vec2(cw, ch),
                ),
            ]
        }
    }
}

fn grid_rects(area: Rect, rows: u8, cols: u8, gap: f32) -> Vec<Rect> {
    let r = f32::from(rows);
    let c = f32::from(cols);
    let w = ((area.width() - gap * (c - 1.0)) / c).max(20.0);
    let h = ((area.height() - gap * (r - 1.0)) / r).max(20.0);
    let mut out = Vec::with_capacity(usize::from(rows) * usize::from(cols));
    for row in 0..rows {
        for col in 0..cols {
            let x = area.min.x + f32::from(col) * (w + gap);
            let y = area.min.y + f32::from(row) * (h + gap);
            out.push(Rect::from_min_size(pos2(x, y), vec2(w, h)));
        }
    }
    out
}

pub fn should_prefer_main(state: &UiState, slot_idx: usize) -> bool {
    if !state.settings.auto_upgrade_main_on_maximize {
        return false;
    }
    state.maximized_slot == Some(slot_idx)
        || matches!(
            state.active_layout.preset,
            LayoutPreset::Single1x1 | LayoutPreset::Grid2x2
        )
        || (matches!(
            state.active_layout.preset,
            LayoutPreset::Focus1Plus5 | LayoutPreset::Focus1Plus7
        ) && slot_idx == 0)
}

#[allow(dead_code)]
fn _keep_layout_import(_: &LayoutConfig) {}
