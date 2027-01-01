use crate::backend::AppBackend;
use crate::state::UiState;
use crate::theme::{Palette, font_medium, font_semibold, font_ui, palette};
use crate::ui::icons::{Icon, draw_icon};
use crate::ui::sidebar::assign_all_device_channels;
use crate::ui::widgets::{
    danger_button, icon_button, pill_badge, pill_tab, primary_button, secondary_button,
    section_eyebrow, surface_card,
};
use rc_vision_core::{CameraGroup, DeviceKind, StreamTransport};
use rc_vision_discovery::resize_device_channels;
use rc_vision_platform::{pick_export_json_file, pick_import_json_file};
use rc_vision_storage::DeviceExportBundle;
use uuid::Uuid;

pub fn show_devices_view(ui: &mut egui::Ui, state: &mut UiState, backend: &mut AppBackend) {
    let pal = palette(state.is_dark);
    let wide_header = ui.available_width() >= 880.0;

    // Responsive top action strip
    if wide_header {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    egui::RichText::new("Devices, Groups & Remote Configuration")
                        .font(font_semibold(16.0))
                        .color(pal.text_primary),
                );
                ui.label(
                    egui::RichText::new(
                        "Manage IP cameras, multi-channel DVRs/NVRs, credentials, and capability-gated ONVIF settings.",
                    )
                    .font(font_ui(11.5))
                    .color(pal.text_muted),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                render_header_actions(ui, state, backend, &pal);
            });
        });
    } else {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(
                egui::RichText::new("Devices, Groups & Remote Configuration")
                    .font(font_semibold(15.5))
                    .color(pal.text_primary),
            );
            ui.label(
                egui::RichText::new(
                    "Manage cameras, multi-channel DVRs/NVRs, credentials, and ONVIF settings.",
                )
                .font(font_ui(11.5))
                .color(pal.text_muted),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                render_header_actions(ui, state, backend, &pal);
            });
        });
    }

    ui.add_space(12.0);

    let total_w = ui.available_width();
    let total_h = ui.available_height();

    if total_w >= 820.0 {
        // Master-detail side-by-side layout on standard & wide displays.
        let left_w = (total_w * 0.34).clamp(285.0, 390.0);
        let right_w = (total_w - left_w - 16.0).max(280.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            ui.allocate_ui_with_layout(
                egui::vec2(left_w, total_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_min_width(left_w);
                    ui.set_max_width(left_w);
                    render_left_fleet_pane(ui, state, backend, &pal, total_h, false);
                },
            );
            ui.allocate_ui_with_layout(
                egui::vec2(right_w, total_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_min_width(right_w);
                    ui.set_max_width(right_w);
                    render_right_inspector_pane(ui, state, backend, &pal);
                },
            );
        });
    } else {
        // Stacked layout for narrow/tiled screens so neither pane gets crushed.
        egui::ScrollArea::vertical()
            .id_salt("devices_stacked_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                render_left_fleet_pane(ui, state, backend, &pal, total_h, true);
                ui.add_space(14.0);
                render_right_inspector_pane(ui, state, backend, &pal);
            });
    }
}

fn render_header_actions(
    ui: &mut egui::Ui,
    state: &mut UiState,
    backend: &mut AppBackend,
    pal: &Palette,
) {
    if primary_button(ui, pal, Some(Icon::Discover), "Discover / Add Device").clicked() {
        state.discovery.open = true;
    }
    if secondary_button(ui, pal, Some(Icon::Upload), "Export JSON").clicked()
        && let Some(path) = pick_export_json_file("rc-vision-devices.json")
    {
        match backend
            .repo
            .export_bundle()
            .and_then(|b| b.to_pretty_json())
        {
            Ok(json) => match std::fs::write(&path, json) {
                Ok(()) => state.push_toast(
                    false,
                    format!(
                        "Exported configuration (credentials omitted) to {}",
                        path.display()
                    ),
                ),
                Err(e) => state.push_toast(true, format!("Write failed: {e}")),
            },
            Err(e) => state.push_toast(true, format!("Export failed: {e}")),
        }
    }
    if secondary_button(ui, pal, Some(Icon::Download), "Import JSON").clicked()
        && let Some(path) = pick_import_json_file()
    {
        match std::fs::read_to_string(&path)
            .map_err(rc_vision_core::RcError::Io)
            .and_then(|raw| DeviceExportBundle::from_json(&raw))
            .and_then(|bundle| backend.repo.import_bundle(&bundle))
        {
            Ok(()) => {
                state.devices = backend.repo.list_devices().unwrap_or_default();
                state.groups = backend.repo.list_groups().unwrap_or_default();
                state.favorites = backend.repo.list_favorites().unwrap_or_default();
                state.saved_layouts = backend.repo.list_layouts().unwrap_or_default();
                state.push_toast(false, "Imported device topology");
            }
            Err(e) => state.push_toast(true, format!("Import failed: {e}")),
        }
    }
}

fn render_left_fleet_pane(
    ui: &mut egui::Ui,
    state: &mut UiState,
    backend: &mut AppBackend,
    pal: &Palette,
    total_h: f32,
    stacked: bool,
) {
    let mut delete_dev: Option<Uuid> = None;
    let mut select_dev: Option<Uuid> = None;
    let mut configure_dev: Option<rc_vision_core::Device> = None;

    ui.horizontal(|ui| {
        section_eyebrow(ui, pal, "Registered Fleet");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            pill_badge(
                ui,
                &format!("{}", state.devices.len()),
                pal.text_secondary,
                pal.bg_elevated,
            );
        });
    });
    ui.add_space(6.0);

    let list_max_h = if stacked {
        260.0
    } else {
        (total_h - 270.0).max(180.0)
    };
    egui::ScrollArea::vertical()
        .id_salt("dev_list_scroll")
        .max_height(list_max_h)
        .auto_shrink([false, stacked])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;

            if state.devices.is_empty() {
                surface_card(ui, pal, |ui| {
                    ui.vertical_centered(|ui| {
                        let (r, _) =
                            ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
                        draw_icon(ui.painter(), r, Icon::Devices, pal.text_muted);
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new("No devices registered")
                                .font(font_semibold(13.0))
                                .color(pal.text_primary),
                        );
                        ui.label(
                            egui::RichText::new("Click Discover / Add Device to scan your LAN.")
                                .font(font_ui(11.0))
                                .color(pal.text_muted),
                        );
                    });
                });
            }

            for dev in &state.devices {
                let selected = state.selected_device_id == Some(dev.id);
                let kind_label = match dev.kind {
                    DeviceKind::Dvr => "DVR",
                    DeviceKind::Nvr => "NVR",
                    DeviceKind::VideoEncoder => "ENC",
                    DeviceKind::IpCamera => "CAM",
                };
                let fill = if selected {
                    pal.bg_elevated
                } else {
                    pal.bg_card
                };
                let stroke = if selected {
                    egui::Stroke::new(1.5, pal.accent_border)
                } else {
                    egui::Stroke::new(1.0, pal.border_subtle)
                };

                egui::Frame::new()
                    .fill(fill)
                    .stroke(stroke)
                    .corner_radius(egui::CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let reserved = if dev.has_saved_credentials {
                                72.0
                            } else {
                                52.0
                            };
                            let name_w = (ui.available_width() - reserved).max(60.0);
                            ui.allocate_ui_with_layout(
                                egui::vec2(name_w, 22.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    let name_resp = ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&dev.name)
                                                .font(font_semibold(13.0))
                                                .color(if selected {
                                                    pal.accent
                                                } else {
                                                    pal.text_primary
                                                }),
                                        )
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                    );
                                    if name_resp.clicked() {
                                        select_dev = Some(dev.id);
                                    }
                                },
                            );

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if icon_button(
                                        ui,
                                        22.0,
                                        Icon::Trash,
                                        false,
                                        pal.text_muted,
                                        pal.danger,
                                        pal.danger_soft,
                                        pal.danger_soft,
                                        "Delete device",
                                    )
                                    .clicked()
                                    {
                                        delete_dev = Some(dev.id);
                                    }
                                    if icon_button(
                                        ui,
                                        22.0,
                                        Icon::Settings,
                                        false,
                                        pal.text_muted,
                                        pal.accent,
                                        pal.bg_hover,
                                        pal.accent_soft,
                                        "Select & fetch remote ONVIF config",
                                    )
                                    .clicked()
                                    {
                                        select_dev = Some(dev.id);
                                        configure_dev = Some(dev.clone());
                                    }
                                    if dev.has_saved_credentials {
                                        let (lr, _) = ui.allocate_exact_size(
                                            egui::vec2(14.0, 14.0),
                                            egui::Sense::hover(),
                                        );
                                        draw_icon(ui.painter(), lr, Icon::Lock, pal.ok);
                                    }
                                },
                            );
                        });

                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            pill_badge(
                                ui,
                                kind_label,
                                if selected {
                                    pal.accent
                                } else {
                                    pal.text_secondary
                                },
                                if selected {
                                    pal.accent_soft
                                } else {
                                    pal.bg_hover
                                },
                            );
                            pill_badge(
                                ui,
                                &format!("{} CH", dev.channels.len()),
                                pal.text_secondary,
                                pal.bg_input,
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} · {}",
                                    dev.host,
                                    dev.vendor.display_name()
                                ))
                                .font(font_ui(10.5))
                                .color(pal.text_muted),
                            );
                        });

                        if !dev.channels.is_empty() {
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                                for ch in &dev.channels {
                                    egui::Frame::new()
                                        .fill(pal.bg_input)
                                        .stroke(egui::Stroke::new(1.0, pal.border_subtle))
                                        .corner_radius(egui::CornerRadius::same(6))
                                        .inner_margin(egui::Margin::symmetric(6, 2))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "C{}: {}",
                                                        ch.channel_number, ch.name
                                                    ))
                                                    .font(font_ui(10.5))
                                                    .color(pal.text_secondary),
                                                );
                                                if icon_button(
                                                    ui,
                                                    15.0,
                                                    Icon::Edit,
                                                    false,
                                                    pal.text_muted,
                                                    pal.accent,
                                                    pal.bg_hover,
                                                    pal.bg_hover,
                                                    "Rename channel",
                                                )
                                                .clicked()
                                                {
                                                    state.rename_channel_id = Some(ch.id);
                                                    state.rename_channel_buf = ch.name.clone();
                                                }
                                            });
                                        });
                                }
                            });
                        }
                    });
            }
        });

    if let Some(id) = select_dev {
        state.selected_device_id = Some(id);
    }
    if let Some(dev) = configure_dev {
        backend.spawn_load_remote_config(dev, state.settings.connection_timeout_ms);
    }
    if let Some(id) = delete_dev {
        let _ = backend.repo.delete_device(id);
        backend.delete_credentials_sync(id);
        state.devices = backend.repo.list_devices().unwrap_or_default();
        if state.selected_device_id == Some(id) {
            state.selected_device_id = state.devices.first().map(|d| d.id);
        }
    }

    ui.add_space(12.0);

    // Camera Groups section card
    surface_card(ui, pal, |ui| {
        ui.horizontal(|ui| {
            section_eyebrow(ui, pal, "Camera Groups");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                pill_badge(
                    ui,
                    &format!("{}", state.groups.len()),
                    pal.text_secondary,
                    pal.bg_elevated,
                );
            });
        });
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            let input_w = (ui.available_width() - 78.0).max(80.0);
            ui.add(
                egui::TextEdit::singleline(&mut state.new_group_name)
                    .hint_text("Group name")
                    .desired_width(input_w),
            );
            if primary_button(ui, pal, Some(Icon::Plus), "Add").clicked()
                && !state.new_group_name.trim().is_empty()
            {
                let grp = CameraGroup {
                    id: Uuid::new_v4(),
                    name: state.new_group_name.trim().to_string(),
                    description: None,
                    building: (!state.new_group_building.trim().is_empty())
                        .then(|| state.new_group_building.trim().to_string()),
                    location: (!state.new_group_location.trim().is_empty())
                        .then(|| state.new_group_location.trim().to_string()),
                    department: (!state.new_group_department.trim().is_empty())
                        .then(|| state.new_group_department.trim().to_string()),
                    channel_ids: Vec::new(),
                };
                if backend.repo.upsert_group(&grp).is_ok() {
                    state.groups = backend.repo.list_groups().unwrap_or_default();
                    state.new_group_name.clear();
                    state.new_group_building.clear();
                    state.new_group_location.clear();
                    state.new_group_department.clear();
                }
            }
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let field_w = ((ui.available_width() - 16.0) / 3.0).max(46.0);
            ui.add(
                egui::TextEdit::singleline(&mut state.new_group_building)
                    .hint_text("Building")
                    .desired_width(field_w),
            );
            ui.add(
                egui::TextEdit::singleline(&mut state.new_group_location)
                    .hint_text("Location")
                    .desired_width(field_w),
            );
            ui.add(
                egui::TextEdit::singleline(&mut state.new_group_department)
                    .hint_text("Dept")
                    .desired_width(field_w),
            );
        });

        if !state.groups.is_empty() {
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .id_salt("groups_list_scroll")
                .max_height(104.0)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for grp in state.groups.clone() {
                        egui::Frame::new()
                            .fill(pal.bg_input)
                            .stroke(egui::Stroke::new(1.0, pal.border_subtle))
                            .corner_radius(egui::CornerRadius::same(7))
                            .inner_margin(egui::Margin::symmetric(8, 5))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(&grp.name)
                                            .font(font_medium(12.0))
                                            .color(pal.text_primary),
                                    );
                                    pill_badge(
                                        ui,
                                        &format!("{} cam", grp.channel_ids.len()),
                                        pal.text_muted,
                                        pal.bg_elevated,
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if icon_button(
                                                ui,
                                                20.0,
                                                Icon::Trash,
                                                false,
                                                pal.text_muted,
                                                pal.danger,
                                                pal.danger_soft,
                                                pal.danger_soft,
                                                "Delete group",
                                            )
                                            .clicked()
                                            {
                                                let _ = backend.repo.delete_group(grp.id);
                                                state.groups =
                                                    backend.repo.list_groups().unwrap_or_default();
                                            }
                                        },
                                    );
                                });
                            });
                    }
                });
        }
    });
}

fn render_right_inspector_pane(
    ui: &mut egui::Ui,
    state: &mut UiState,
    backend: &mut AppBackend,
    pal: &Palette,
) {
    let Some(selected_id) = state.selected_device_id else {
        surface_card(ui, pal, |ui| {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                let (r, _) =
                    ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::hover());
                draw_icon(ui.painter(), r, Icon::Devices, pal.text_muted);
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new("Select a device to inspect")
                        .font(font_semibold(14.5))
                        .color(pal.text_primary),
                );
                ui.label(
                    egui::RichText::new(
                        "Edit credentials, RTSP stream URIs, DVR channel counts, or remote ONVIF settings.",
                    )
                    .font(font_ui(12.0))
                    .color(pal.text_muted),
                );
            });
            ui.add_space(40.0);
        });
        return;
    };

    let Some(mut dev) = state.find_device(selected_id).cloned() else {
        return;
    };

    // Load cached credentials once per selected device to avoid D-Bus polling per frame.
    if state
        .editing_creds
        .as_ref()
        .is_none_or(|(id, _, _)| *id != dev.id)
    {
        let loaded = if dev.has_saved_credentials {
            backend.load_credentials_sync(dev.id).unwrap_or_default()
        } else {
            rc_vision_core::DeviceCredentials::default()
        };
        state.editing_creds = Some((
            dev.id,
            loaded.username,
            loaded.password.expose().to_string(),
        ));
    }

    let kind_label = match dev.kind {
        DeviceKind::Dvr => "DVR",
        DeviceKind::Nvr => "NVR",
        DeviceKind::VideoEncoder => "ENC",
        DeviceKind::IpCamera => "CAM",
    };

    let inspector_w = ui.available_width();
    let field_w = (inspector_w - 180.0).clamp(150.0, 340.0);

    egui::ScrollArea::vertical()
        .id_salt("dev_inspector_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;

            // 1. Hero banner card
            surface_card(ui, pal, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(&dev.name)
                                .font(font_semibold(17.0))
                                .color(pal.text_primary),
                        );
                        pill_badge(ui, kind_label, pal.accent, pal.accent_soft);
                        pill_badge(
                            ui,
                            dev.vendor.display_name(),
                            pal.text_secondary,
                            pal.bg_elevated,
                        );
                        if dev.capabilities.supports_onvif {
                            pill_badge(ui, "ONVIF", pal.teal, pal.bg_elevated);
                        }
                    });
                    ui.label(
                        egui::RichText::new(format!(
                            "{}  ·  HTTP :{}  ·  RTSP :{}  ·  {} channel(s)",
                            dev.host,
                            dev.http_port,
                            dev.rtsp_port,
                            dev.channels.len()
                        ))
                        .font(font_medium(11.0))
                        .color(pal.text_muted),
                    );
                });

                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    if dev.channels.len() > 1
                        && primary_button(ui, pal, Some(Icon::Play), "Open All in Live View")
                            .clicked()
                    {
                        assign_all_device_channels(state, &dev);
                        state.page = crate::state::ActivePage::LiveView;
                    }
                    if secondary_button(ui, pal, Some(Icon::Refresh), "Re-Detect Channels")
                        .on_hover_text(
                            "Re-query ONVIF & vendor APIs to detect all connected DVR/NVR cameras",
                        )
                        .clicked()
                    {
                        backend.spawn_reprobe_device(
                            dev.clone(),
                            state.settings.connection_timeout_ms,
                        );
                    }
                    if dev.capabilities.supports_onvif
                        && secondary_button(ui, pal, Some(Icon::Settings), "Fetch Remote Config")
                            .clicked()
                    {
                        backend.spawn_load_remote_config(
                            dev.clone(),
                            state.settings.connection_timeout_ms,
                        );
                    }
                    if dev.capabilities.supports_reboot
                        && danger_button(ui, pal, Some(Icon::Refresh), "Reboot Device").clicked()
                    {
                        state.confirm_reboot_device = Some(dev.id);
                    }
                });
            });

            // 2. Access Credentials card
            surface_card(ui, pal, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let (r, _) =
                        ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                    draw_icon(ui.painter(), r, Icon::Lock, pal.accent);
                    section_eyebrow(ui, pal, "Access Credentials");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if dev.has_saved_credentials {
                            pill_badge(ui, "SAVED IN KEYRING", pal.ok, pal.ok_soft);
                        } else {
                            pill_badge(ui, "NOT SET", pal.warn, pal.warn_soft);
                        }
                    });
                });
                ui.add_space(8.0);

                if let Some((_, ref mut username, ref mut password)) = state.editing_creds {
                    egui::Grid::new("device_creds_grid")
                        .num_columns(2)
                        .spacing([18.0, 8.0])
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new("Username")
                                    .font(font_ui(12.0))
                                    .color(pal.text_secondary),
                            );
                            ui.add(
                                egui::TextEdit::singleline(username)
                                    .hint_text("admin")
                                    .desired_width(field_w),
                            );
                            ui.end_row();

                            ui.label(
                                egui::RichText::new("Password")
                                    .font(font_ui(12.0))
                                    .color(pal.text_secondary),
                            );
                            ui.add(
                                egui::TextEdit::singleline(password)
                                    .password(true)
                                    .hint_text("••••••••")
                                    .desired_width(field_w),
                            );
                            ui.end_row();
                        });

                    ui.add_space(8.0);
                    if primary_button(ui, pal, Some(Icon::Shield), "Save Credentials").clicked() {
                        let creds = rc_vision_core::DeviceCredentials::new(
                            username.trim(),
                            password.as_str(),
                        );
                        backend.persist_credentials_sync(dev.id, &creds);
                        if !dev.has_saved_credentials {
                            dev.has_saved_credentials = true;
                            let _ = backend.repo.upsert_device(&dev);
                            state.devices = backend.repo.list_devices().unwrap_or_default();
                        }
                        backend.restart_device_streams(dev.id);
                        state.push_toast(false, format!("Saved credentials for '{}'", dev.name));
                    }
                }
            });

            // 3. Device & Network Metadata card
            let mut local_changed = false;
            surface_card(ui, pal, |ui| {
                section_eyebrow(ui, pal, "Device & Network Metadata");
                ui.add_space(8.0);

                egui::Grid::new("local_dev_meta_grid")
                    .num_columns(2)
                    .spacing([18.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new("Display Name")
                                .font(font_ui(12.0))
                                .color(pal.text_secondary),
                        );
                        local_changed |= ui
                            .add(egui::TextEdit::singleline(&mut dev.name).desired_width(field_w))
                            .changed();
                        ui.end_row();

                        ui.label(
                            egui::RichText::new("Host / IP")
                                .font(font_ui(12.0))
                                .color(pal.text_secondary),
                        );
                        local_changed |= ui
                            .add(
                                egui::TextEdit::singleline(&mut dev.host)
                                    .font(font_medium(12.0))
                                    .desired_width(field_w),
                            )
                            .changed();
                        ui.end_row();

                        ui.label(
                            egui::RichText::new("Building")
                                .font(font_ui(12.0))
                                .color(pal.text_secondary),
                        );
                        let mut b = dev.building.clone().unwrap_or_default();
                        if ui
                            .add(egui::TextEdit::singleline(&mut b).desired_width(field_w))
                            .changed()
                        {
                            dev.building = (!b.is_empty()).then_some(b);
                            local_changed = true;
                        }
                        ui.end_row();

                        ui.label(
                            egui::RichText::new("Location")
                                .font(font_ui(12.0))
                                .color(pal.text_secondary),
                        );
                        let mut l = dev.location.clone().unwrap_or_default();
                        if ui
                            .add(egui::TextEdit::singleline(&mut l).desired_width(field_w))
                            .changed()
                        {
                            dev.location = (!l.is_empty()).then_some(l);
                            local_changed = true;
                        }
                        ui.end_row();

                        ui.label(
                            egui::RichText::new("Department")
                                .font(font_ui(12.0))
                                .color(pal.text_secondary),
                        );
                        let mut d = dev.department.clone().unwrap_or_default();
                        if ui
                            .add(egui::TextEdit::singleline(&mut d).desired_width(field_w))
                            .changed()
                        {
                            dev.department = (!d.is_empty()).then_some(d);
                            local_changed = true;
                        }
                        ui.end_row();

                        ui.label(
                            egui::RichText::new("RTSP Transport")
                                .font(font_ui(12.0))
                                .color(pal.text_secondary),
                        );
                        egui::Frame::new()
                            .fill(pal.bg_input)
                            .stroke(egui::Stroke::new(1.0, pal.border_subtle))
                            .corner_radius(egui::CornerRadius::same(7))
                            .inner_margin(egui::Margin::symmetric(3, 2))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    for t in [
                                        StreamTransport::Auto,
                                        StreamTransport::Tcp,
                                        StreamTransport::Udp,
                                    ] {
                                        if pill_tab(ui, pal, dev.transport == t, t.display_name())
                                            .clicked()
                                        {
                                            dev.transport = t;
                                            local_changed = true;
                                        }
                                    }
                                });
                            });
                        ui.end_row();

                        ui.label(
                            egui::RichText::new("Verify HTTPS TLS")
                                .font(font_ui(12.0))
                                .color(pal.text_secondary),
                        );
                        local_changed |= ui
                            .checkbox(&mut dev.verify_tls, "Require trusted CA certificate")
                            .changed();
                        ui.end_row();
                    });
            });

            if local_changed {
                dev.updated_at = chrono::Utc::now();
                if backend.repo.upsert_device(&dev).is_ok() {
                    state.devices = backend.repo.list_devices().unwrap_or_default();
                }
            }

            // 4. DVR / NVR Channels & Editable RTSP URIs card
            surface_card(ui, pal, |ui| {
                ui.horizontal_wrapped(|ui| {
                    section_eyebrow(
                        ui,
                        pal,
                        &format!("Channels & Stream URIs ({})", dev.channels.len()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        egui::Frame::new()
                            .fill(pal.bg_input)
                            .stroke(egui::Stroke::new(1.0, pal.border_subtle))
                            .corner_radius(egui::CornerRadius::same(7))
                            .inner_margin(egui::Margin::symmetric(3, 2))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    for cnt in [1u32, 3, 4, 8, 16] {
                                        if pill_tab(
                                            ui,
                                            pal,
                                            dev.channels.len() == cnt as usize,
                                            &format!("{cnt}"),
                                        )
                                        .on_hover_text("Resize DVR/NVR channel count")
                                        .clicked()
                                        {
                                            resize_device_channels(&mut dev, cnt);
                                            dev.updated_at = chrono::Utc::now();
                                            if backend.repo.upsert_device(&dev).is_ok() {
                                                state.devices =
                                                    backend.repo.list_devices().unwrap_or_default();
                                                assign_all_device_channels(state, &dev);
                                                state.push_toast(
                                                    false,
                                                    format!(
                                                        "Configured {} channels for '{}'",
                                                        cnt, dev.name
                                                    ),
                                                );
                                            }
                                        }
                                    }
                                });
                            });
                    });
                });

                ui.add_space(8.0);
                let mut uri_changed = false;
                ui.spacing_mut().item_spacing.y = 6.0;
                for ch in &mut dev.channels {
                    egui::Frame::new()
                        .fill(pal.bg_input)
                        .stroke(egui::Stroke::new(1.0, pal.border_subtle))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 5.0;
                                ui.horizontal(|ui| {
                                    pill_badge(
                                        ui,
                                        &format!("CH{}", ch.channel_number),
                                        pal.accent,
                                        pal.accent_soft,
                                    );
                                    let name_width = (ui.available_width() - 28.0).max(48.0);
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(name_width, 20.0),
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(&ch.name)
                                                        .font(font_semibold(12.0))
                                                        .color(pal.text_primary),
                                                )
                                                .truncate(),
                                            );
                                        },
                                    );
                                    if icon_button(
                                        ui,
                                        20.0,
                                        Icon::Edit,
                                        false,
                                        pal.text_muted,
                                        pal.accent,
                                        pal.bg_hover,
                                        pal.bg_hover,
                                        "Rename channel",
                                    )
                                    .clicked()
                                    {
                                        state.rename_channel_id = Some(ch.id);
                                        state.rename_channel_buf = ch.name.clone();
                                    }
                                });
                                if let Some(main_prof) = ch.profiles.first_mut() {
                                    uri_changed |= ui
                                        .add(
                                            egui::TextEdit::singleline(&mut main_prof.rtsp_uri)
                                                .font(font_ui(11.5))
                                                .desired_width(ui.available_width().max(160.0)),
                                        )
                                        .changed();
                                }
                            });
                        });
                }

                if uri_changed {
                    dev.updated_at = chrono::Utc::now();
                    if backend.repo.upsert_device(&dev).is_ok() {
                        state.devices = backend.repo.list_devices().unwrap_or_default();
                        backend.restart_device_streams(dev.id);
                    }
                }
            });

            // 5. Capability-gated Remote ONVIF Configuration card
            if !dev.capabilities.supports_onvif {
                surface_card(ui, pal, |ui| {
                    section_eyebrow(ui, pal, "Remote ONVIF Configuration");
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(
                            "Remote ONVIF/vendor configuration not supported for this device.",
                        )
                        .font(font_ui(12.0))
                        .color(pal.text_muted),
                    );
                });
            } else if state
                .remote_config
                .as_ref()
                .is_some_and(|(id, _)| *id == dev.id)
                && let Some((_, ref mut cfg)) = state.remote_config
            {
                surface_card(ui, pal, |ui| {
                    section_eyebrow(ui, pal, "Remote ONVIF Configuration");
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        pill_badge(
                            ui,
                            &format!("MODEL: {}", cfg.model),
                            pal.text_secondary,
                            pal.bg_elevated,
                        );
                        pill_badge(
                            ui,
                            &format!("FW: {}", cfg.firmware),
                            pal.text_secondary,
                            pal.bg_elevated,
                        );
                        pill_badge(
                            ui,
                            &format!("SN: {}", cfg.serial),
                            pal.text_muted,
                            pal.bg_input,
                        );
                    });
                    ui.add_space(10.0);

                    if dev.capabilities.supports_network_config {
                        ui.label(
                            egui::RichText::new("Network")
                                .font(font_semibold(12.5))
                                .color(pal.text_primary),
                        );
                        egui::Grid::new("remote_net_grid")
                            .num_columns(2)
                            .spacing([18.0, 6.0])
                            .show(ui, |ui| {
                                if let Some(ref mut ip) = cfg.ip_address {
                                    ui.label("IP Address");
                                    ui.add(
                                        egui::TextEdit::singleline(ip)
                                            .font(font_ui(11.5))
                                            .desired_width(field_w),
                                    );
                                    ui.end_row();
                                }
                                if let Some(ref mut gw) = cfg.gateway {
                                    ui.label("Gateway");
                                    ui.add(
                                        egui::TextEdit::singleline(gw)
                                            .font(font_ui(11.5))
                                            .desired_width(field_w),
                                    );
                                    ui.end_row();
                                }
                                if let Some(ref mut dns) = cfg.dns_primary {
                                    ui.label("Primary DNS");
                                    ui.add(
                                        egui::TextEdit::singleline(dns)
                                            .font(font_ui(11.5))
                                            .desired_width(field_w),
                                    );
                                    ui.end_row();
                                }
                            });
                        ui.add_space(8.0);
                    }

                    if dev.capabilities.supports_imaging {
                        ui.label(
                            egui::RichText::new("Image Adjustment")
                                .font(font_semibold(12.5))
                                .color(pal.text_primary),
                        );
                        egui::Grid::new("remote_img_grid")
                            .num_columns(2)
                            .spacing([18.0, 6.0])
                            .show(ui, |ui| {
                                if let Some(ref mut b) = cfg.brightness {
                                    ui.label("Brightness");
                                    ui.add(egui::Slider::new(b, 0.0..=100.0));
                                    ui.end_row();
                                }
                                if let Some(ref mut c) = cfg.contrast {
                                    ui.label("Contrast");
                                    ui.add(egui::Slider::new(c, 0.0..=100.0));
                                    ui.end_row();
                                }
                                if let Some(ref mut s) = cfg.saturation {
                                    ui.label("Saturation");
                                    ui.add(egui::Slider::new(s, 0.0..=100.0));
                                    ui.end_row();
                                }
                            });
                        ui.add_space(8.0);
                    }

                    if dev.capabilities.supports_ntp {
                        let mut ntp = cfg.ntp_server.clone().unwrap_or_default();
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                egui::RichText::new("NTP Server")
                                    .font(font_semibold(12.5))
                                    .color(pal.text_primary),
                            );
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut ntp)
                                        .font(font_ui(11.5))
                                        .desired_width(field_w),
                                )
                                .changed()
                            {
                                cfg.ntp_server = Some(ntp);
                            }
                        });
                        ui.add_space(8.0);
                    }

                    if dev.capabilities.supports_encoder_config && !dev.channels.is_empty() {
                        ui.label(
                            egui::RichText::new("Main & Sub Stream Profiles")
                                .font(font_semibold(12.5))
                                .color(pal.text_primary),
                        );
                        ui.add_space(4.0);
                        for prof in &dev.channels[0].profiles {
                            egui::Frame::new()
                                .fill(pal.bg_input)
                                .stroke(egui::Stroke::new(1.0, pal.border_subtle))
                                .corner_radius(egui::CornerRadius::same(7))
                                .inner_margin(egui::Margin::symmetric(10, 5))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        pill_badge(
                                            ui,
                                            &format!("{:?}", prof.kind).to_ascii_uppercase(),
                                            pal.accent,
                                            pal.accent_soft,
                                        );
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{}  ·  {}  ·  {:.0} fps  ·  {} kbps",
                                                prof.codec.display_name(),
                                                prof.resolution_label(),
                                                prof.fps,
                                                prof.bitrate_kbps
                                            ))
                                            .font(font_medium(11.0))
                                            .color(pal.text_secondary),
                                        );
                                    });
                                });
                        }
                        ui.add_space(8.0);
                    }

                    if primary_button(
                        ui,
                        pal,
                        Some(Icon::Shield),
                        "Apply Supported Remote Changes",
                    )
                    .clicked()
                    {
                        backend.spawn_apply_remote_config(
                            dev,
                            cfg.clone(),
                            state.settings.connection_timeout_ms,
                        );
                    }
                });
            }
        });
}
