use crate::backend::AppBackend;
use crate::state::{DragCameraPayload, UiState};
use crate::theme::{font_medium, font_semibold, font_ui, palette};
use crate::ui::icons::{Icon, draw_icon};
use crate::ui::widgets::{
    icon_button, pill_badge, pill_tab, primary_button_sized, section_eyebrow,
};
use crate::video_renderer::paint_video_frame;
use egui::{Color32, CornerRadius, Margin, RichText, Sense, Stroke, vec2};
use rc_vision_core::{AspectRatioMode, Channel, Device, DeviceKind, LayoutPreset};
use uuid::Uuid;

pub fn show_sidebar(ui: &mut egui::Ui, state: &mut UiState, backend: &mut AppBackend) {
    if state.sidebar_collapsed {
        return;
    }

    let pal = palette(state.is_dark);
    egui::Panel::left("rc_sidebar")
        .resizable(true)
        .default_size(268.0)
        .min_size(220.0)
        .max_size(380.0)
        .frame(
            egui::Frame::new()
                .fill(pal.bg_panel)
                .stroke(Stroke::new(1.0, pal.border_subtle))
                .inner_margin(Margin::symmetric(12, 12)),
        )
        .show(ui, |ui| {
            // Drawer Header
            ui.horizontal(|ui| {
                section_eyebrow(ui, &pal, "Camera Drawer");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ch_total: usize = state.devices.iter().map(|d| d.channels.len()).sum();
                    pill_badge(
                        ui,
                        &format!("{ch_total} CH"),
                        pal.text_secondary,
                        pal.bg_elevated,
                    );
                });
            });

            ui.add_space(8.0);

            // Segmented filter pills + adaptive group filter dropdown
            ui.horizontal(|ui| {
                if pill_tab(ui, &pal, !state.favorites_only, "All").clicked() {
                    state.favorites_only = false;
                }
                if pill_tab(ui, &pal, state.favorites_only, "Favorites").clicked() {
                    state.favorites_only = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let selected_grp_name = state
                        .selected_group_id
                        .and_then(|gid| state.groups.iter().find(|g| g.id == gid))
                        .map(|g| g.name.as_str())
                        .unwrap_or("All Groups");
                    let combo_w = ui.available_width().clamp(88.0, 140.0);
                    egui::ComboBox::from_id_salt("sidebar_group_filter")
                        .selected_text(RichText::new(selected_grp_name).font(font_ui(11.0)))
                        .width(combo_w)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut state.selected_group_id, None, "All Groups");
                            for grp in &state.groups {
                                ui.selectable_value(
                                    &mut state.selected_group_id,
                                    Some(grp.id),
                                    &grp.name,
                                );
                            }
                        });
                });
            });

            ui.add_space(10.0);

            let group_members: Option<Vec<Uuid>> = state.selected_group_id.and_then(|gid| {
                state
                    .groups
                    .iter()
                    .find(|g| g.id == gid)
                    .map(|g| g.channel_ids.clone())
            });

            // Reserve footer (and optional hover preview card) at the bottom so the scroll list
            // ALWAYS fills the exact remaining height without ever overlapping at any screen size.
            let mut discover_clicked = false;
            let mut assign_request: Option<(Uuid, Uuid)> = None;
            let mut open_all_device_request: Option<Uuid> = None;
            let mut preview_request: Option<(Uuid, Uuid, String)> = None;
            let mut toggle_fav_request: Option<Uuid> = None;

            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                // Full-width Discover Devices action footer
                let btn_w = ui.available_width().max(120.0);
                if primary_button_sized(ui, &pal, Some(Icon::Discover), "Discover Devices", btn_w)
                    .clicked()
                {
                    discover_clicked = true;
                }

                // Docked Instant Preview PiP card on hover (only shown when hovering a channel)
                if let Some((_, _, ref label)) = state.hover_preview_channel {
                    ui.add_space(8.0);
                    egui::Frame::new()
                        .fill(pal.bg_card)
                        .stroke(Stroke::new(1.0, pal.accent_border))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("●").font(font_ui(8.0)).color(pal.accent));
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!("PREVIEW · {label}"))
                                            .font(font_semibold(10.0))
                                            .color(pal.text_secondary),
                                    )
                                    .truncate(),
                                );
                            });
                            ui.add_space(3.0);
                            let (rect, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 112.0),
                                Sense::hover(),
                            );
                            if let Some((_, ref stream)) = backend.preview_stream {
                                if let Some(frame) = stream.frame_slot().snapshot() {
                                    paint_video_frame(
                                        ui,
                                        rect,
                                        99_999,
                                        frame,
                                        AspectRatioMode::Preserve,
                                        1.0,
                                        0.0,
                                        0.0,
                                    );
                                } else {
                                    ui.painter().rect_filled(rect, 6.0, pal.bg_void);
                                    ui.painter().text(
                                        rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        "Connecting preview...",
                                        font_ui(11.0),
                                        pal.text_muted,
                                    );
                                }
                            }
                        });
                }

                ui.add_space(10.0);

                // Remaining space belongs strictly to the scrollable camera list.
                let scroll_h = ui.available_height().max(80.0);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("sidebar_camera_scroll")
                        .max_height(scroll_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 8.0;

                            if state.devices.is_empty() {
                                ui.add_space(12.0);
                                egui::Frame::new()
                                    .fill(pal.bg_card)
                                    .stroke(Stroke::new(1.0, pal.border_subtle))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::same(16))
                                    .show(ui, |ui| {
                                        ui.vertical_centered(|ui| {
                                            let (ic_r, _) = ui.allocate_exact_size(
                                                vec2(30.0, 30.0),
                                                Sense::hover(),
                                            );
                                            draw_icon(
                                                ui.painter(),
                                                ic_r,
                                                Icon::Camera,
                                                pal.text_muted,
                                            );
                                            ui.add_space(6.0);
                                            ui.label(
                                                RichText::new("No cameras added")
                                                    .font(font_semibold(13.0))
                                                    .color(pal.text_primary),
                                            );
                                            ui.add_space(2.0);
                                            ui.label(
                                                RichText::new(
                                                    "Click Discover Devices below to scan your network or add a camera manually.",
                                                )
                                                .font(font_ui(11.0))
                                                .color(pal.text_muted),
                                            );
                                        });
                                    });
                            }

                            for dev in &state.devices {
                                let visible_channels: Vec<&Channel> = dev
                                    .channels
                                    .iter()
                                    .filter(|ch| {
                                        let fav_ok = !state.favorites_only
                                            || state.favorites.contains(&ch.id);
                                        let grp_ok = group_members
                                            .as_ref()
                                            .is_none_or(|ids| ids.contains(&ch.id));
                                        fav_ok && grp_ok
                                    })
                                    .collect();

                                if visible_channels.is_empty() {
                                    continue;
                                }

                                let dev_live = backend
                                    .live_slots
                                    .values()
                                    .any(|h| h.device_id == dev.id);
                                let kind_label = match dev.kind {
                                    DeviceKind::Dvr => "DVR",
                                    DeviceKind::Nvr => "NVR",
                                    DeviceKind::VideoEncoder => "ENC",
                                    DeviceKind::IpCamera => "CAM",
                                };

                                egui::Frame::new()
                                    .fill(pal.bg_card)
                                    .stroke(Stroke::new(
                                        1.0,
                                        if dev_live {
                                            pal.accent_border
                                        } else {
                                            pal.border_subtle
                                        },
                                    ))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        // Device card header (truncates safely so badge never clips)
                                        ui.horizontal(|ui| {
                                            let dot_color =
                                                if dev_live { pal.ok } else { pal.text_muted };
                                            ui.label(
                                                RichText::new("●")
                                                    .font(font_ui(8.5))
                                                    .color(dot_color),
                                            );
                                            let name_max_w = (ui.available_width() - 48.0).max(40.0);
                                            ui.allocate_ui_with_layout(
                                                vec2(name_max_w, 18.0),
                                                egui::Layout::left_to_right(egui::Align::Center),
                                                |ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(&dev.name)
                                                                .font(font_semibold(12.5))
                                                                .color(pal.text_primary),
                                                        )
                                                        .truncate(),
                                                    );
                                                },
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    pill_badge(
                                                        ui,
                                                        kind_label,
                                                        if dev_live {
                                                            pal.accent
                                                        } else {
                                                            pal.text_muted
                                                        },
                                                        if dev_live {
                                                            pal.accent_soft
                                                        } else {
                                                            pal.bg_elevated
                                                        },
                                                    );
                                                },
                                            );
                                        });

                                        ui.horizontal(|ui| {
                                            let meta_max_w = if dev.channels.len() > 1 {
                                                (ui.available_width() - 68.0).max(40.0)
                                            } else {
                                                ui.available_width()
                                            };
                                            ui.allocate_ui_with_layout(
                                                vec2(meta_max_w, 18.0),
                                                egui::Layout::left_to_right(egui::Align::Center),
                                                |ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(format!(
                                                                "{} · {}",
                                                                dev.host,
                                                                dev.vendor.display_name()
                                                            ))
                                                            .font(font_ui(10.5))
                                                            .color(pal.text_muted),
                                                        )
                                                        .truncate(),
                                                    );
                                                },
                                            );
                                            if dev.channels.len() > 1 {
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        if pill_tab(ui, &pal, false, "Open All")
                                                            .on_hover_text(
                                                                "Assign all DVR/NVR channels to the live grid",
                                                            )
                                                            .clicked()
                                                        {
                                                            open_all_device_request = Some(dev.id);
                                                        }
                                                    },
                                                );
                                            }
                                        });

                                        ui.add_space(4.0);
                                        ui.separator();
                                        ui.add_space(2.0);

                                        // Channel rows
                                        ui.spacing_mut().item_spacing.y = 3.0;
                                        for ch in visible_channels {
                                            let is_fav = state.favorites.contains(&ch.id);
                                            let ch_live = backend
                                                .live_slots
                                                .values()
                                                .any(|h| h.channel_id == ch.id);

                                            let row_fill = if ch_live {
                                                pal.accent_soft
                                            } else {
                                                Color32::TRANSPARENT
                                            };
                                            egui::Frame::new()
                                                .fill(row_fill)
                                                .corner_radius(CornerRadius::same(7))
                                                .inner_margin(Margin::symmetric(6, 4))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        let drag_w =
                                                            (ui.available_width() - 52.0).max(50.0);
                                                        let drag_resp = ui.allocate_ui_with_layout(
                                                            vec2(drag_w, 22.0),
                                                            egui::Layout::left_to_right(
                                                                egui::Align::Center,
                                                            ),
                                                            |ui| {
                                                                ui.dnd_drag_source(
                                                                    ui.make_persistent_id((
                                                                        "sidebar_ch",
                                                                        ch.id,
                                                                    )),
                                                                    DragCameraPayload {
                                                                        device_id: dev.id,
                                                                        channel_id: ch.id,
                                                                        source_slot: None,
                                                                    },
                                                                    |ui| {
                                                                        ui.horizontal(|ui| {
                                                                            let ch_bg = if ch_live {
                                                                                pal.ok_soft
                                                                            } else {
                                                                                pal.bg_elevated
                                                                            };
                                                                            let ch_fg = if ch_live {
                                                                                pal.ok
                                                                            } else {
                                                                                pal.text_muted
                                                                            };
                                                                            pill_badge(
                                                                                ui,
                                                                                &format!(
                                                                                    "C{}",
                                                                                    ch.channel_number
                                                                                ),
                                                                                ch_fg,
                                                                                ch_bg,
                                                                            );
                                                                            ui.add(
                                                                                egui::Label::new(
                                                                                    RichText::new(
                                                                                        &ch.name,
                                                                                    )
                                                                                    .font(
                                                                                        if ch_live {
                                                                                            font_medium(12.0)
                                                                                        } else {
                                                                                            font_ui(12.0)
                                                                                        },
                                                                                    )
                                                                                    .color(if ch_live {
                                                                                        pal.text_primary
                                                                                    } else {
                                                                                        pal.text_secondary
                                                                                    }),
                                                                                )
                                                                                .truncate(),
                                                                            );
                                                                        })
                                                                    },
                                                                )
                                                                .response
                                                            },
                                                        )
                                                        .inner;

                                                        if drag_resp.double_clicked() {
                                                            assign_request = Some((dev.id, ch.id));
                                                        }
                                                        if drag_resp.hovered() {
                                                            preview_request = Some((
                                                                dev.id,
                                                                ch.id,
                                                                ch.name.clone(),
                                                            ));
                                                        }
                                                        drag_resp.on_hover_text(
                                                            "Drag onto a viewing panel or double-click to open",
                                                        );

                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(
                                                                egui::Align::Center,
                                                            ),
                                                            |ui| {
                                                                if icon_button(
                                                                    ui,
                                                                    22.0,
                                                                    Icon::Play,
                                                                    ch_live,
                                                                    pal.text_muted,
                                                                    pal.accent,
                                                                    pal.bg_hover,
                                                                    Color32::TRANSPARENT,
                                                                    "Open in selected / next empty panel",
                                                                )
                                                                .clicked()
                                                                {
                                                                    assign_request =
                                                                        Some((dev.id, ch.id));
                                                                }
                                                                if icon_button(
                                                                    ui,
                                                                    22.0,
                                                                    if is_fav {
                                                                        Icon::StarFilled
                                                                    } else {
                                                                        Icon::StarOutline
                                                                    },
                                                                    is_fav,
                                                                    pal.text_muted,
                                                                    pal.warn,
                                                                    pal.bg_hover,
                                                                    Color32::TRANSPARENT,
                                                                    "Toggle favorite",
                                                                )
                                                                .clicked()
                                                                {
                                                                    toggle_fav_request =
                                                                        Some(ch.id);
                                                                }
                                                            },
                                                        );
                                                    });
                                                });
                                        }
                                    });
                            }
                        });
                });
            });

            if discover_clicked {
                state.discovery.open = true;
                state.discovery.scanning = true;
                backend.spawn_discovery(
                    rc_vision_discovery::DiscoveryOptions {
                        enable_ws_discovery: state.discovery.use_ws_discovery,
                        enable_mdns: state.discovery.use_mdns,
                        enable_subnet_scan: state.discovery.use_subnet_scan,
                        rate_limit_pps: state.settings.discovery_rate_limit_pps,
                        timeout_ms: state.settings.connection_timeout_ms,
                        custom_cidrs: Vec::new(),
                    },
                    state.devices.clone(),
                );
            }

            if let Some(ch_id) = toggle_fav_request {
                let currently_fav = state.favorites.contains(&ch_id);
                let _ = backend.repo.set_favorite(ch_id, !currently_fav);
                state.favorites = backend.repo.list_favorites().unwrap_or_default();
            }

            if let Some((dev_id, ch_id)) = assign_request {
                assign_channel_to_best_slot(state, dev_id, ch_id);
            }

            if let Some(dev_id) = open_all_device_request
                && let Some(dev) = state.devices.iter().find(|d| d.id == dev_id).cloned()
            {
                assign_all_device_channels(state, &dev);
            }

            if let Some((dev_id, ch_id, label)) = preview_request {
                if let Some(dev) = state.devices.iter().find(|d| d.id == dev_id).cloned() {
                    backend.start_instant_preview(&dev, ch_id, &state.settings);
                    state.hover_preview_channel = Some((dev_id, ch_id, label));
                }
            } else {
                state.hover_preview_channel = None;
                backend.stop_instant_preview();
            }
        });
}

pub fn assign_all_device_channels(state: &mut UiState, device: &Device) {
    let ch_count = device.channels.len();
    if ch_count == 0 {
        return;
    }
    state.maximized_slot = None;
    let needed = ch_count.min(16);
    if state.active_layout.slots.len() < needed {
        let preset = match needed {
            1 => LayoutPreset::Single1x1,
            2..=4 => LayoutPreset::Grid2x2,
            5..=9 => LayoutPreset::Grid3x3,
            _ => LayoutPreset::Grid4x4,
        };
        state.active_layout.resize_for_preset(preset);
    }
    for ch in &device.channels {
        let already_shown = state
            .active_layout
            .slots
            .iter()
            .any(|s| s.device_id == Some(device.id) && s.channel_id == Some(ch.id));
        if !already_shown {
            assign_channel_to_best_slot(state, device.id, ch.id);
        }
    }
}

pub fn assign_channel_to_best_slot(state: &mut UiState, device_id: Uuid, channel_id: Uuid) {
    let idx = if state
        .active_layout
        .slots
        .get(state.selected_slot)
        .is_some_and(|s| !s.is_assigned())
    {
        state.selected_slot
    } else if let Some(empty_idx) = state
        .active_layout
        .slots
        .iter()
        .position(|s| !s.is_assigned())
    {
        empty_idx
    } else {
        state
            .selected_slot
            .min(state.active_layout.slots.len().saturating_sub(1))
    };

    if let Some(slot) = state.active_layout.slots.get_mut(idx) {
        slot.device_id = Some(device_id);
        slot.channel_id = Some(channel_id);
        slot.digital_zoom = 1.0;
        slot.pan_x = 0.0;
        slot.pan_y = 0.0;
    }
    state.selected_slot = idx;
}
