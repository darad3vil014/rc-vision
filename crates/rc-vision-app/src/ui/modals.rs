use crate::backend::AppBackend;
use crate::state::UiState;
use crate::theme::{Palette, font_semibold, font_ui, palette};
use crate::ui::icons::{Icon, draw_icon};
use crate::ui::widgets::{
    danger_button, icon_button, pill_badge, pill_tab, primary_button, secondary_button,
    section_eyebrow,
};
use egui::{CornerRadius, Margin, RichText, Sense, Stroke, vec2};
use rc_vision_core::{DeviceCredentials, StreamTransport, VendorKind};
use rc_vision_discovery::{DiscoveryOptions, is_local_lan_host};

pub fn show_modals(ctx: &egui::Context, state: &mut UiState, backend: &mut AppBackend) {
    show_discovery_modal(ctx, state, backend);
    show_auth_prompt_modal(ctx, state, backend);
    show_reboot_confirm_modal(ctx, state, backend);
    show_rename_channel_modal(ctx, state, backend);
}

fn modal_frame(pal: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(pal.bg_card)
        .stroke(Stroke::new(1.0, pal.border_strong))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(18))
        .shadow(egui::Shadow {
            offset: [0, 14],
            blur: 36,
            spread: 0,
            color: pal.shadow_color,
        })
}

#[allow(clippy::too_many_arguments)]
fn modal_header(
    ui: &mut egui::Ui,
    pal: &Palette,
    icon: Icon,
    icon_color: egui::Color32,
    icon_bg: egui::Color32,
    title: &str,
    subtitle: &str,
    closable: bool,
) -> bool {
    let mut close_clicked = false;
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
        ui.painter().rect_filled(r, 8.0, icon_bg);
        draw_icon(ui.painter(), r.shrink(7.0), icon, icon_color);
        ui.add_space(4.0);
        let text_w = (ui.available_width() - if closable { 34.0 } else { 0.0 }).max(100.0);
        ui.allocate_ui_with_layout(
            vec2(text_w, 34.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add(
                    egui::Label::new(
                        RichText::new(title)
                            .font(font_semibold(15.0))
                            .color(pal.text_primary),
                    )
                    .truncate(),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(subtitle)
                            .font(font_ui(11.0))
                            .color(pal.text_muted),
                    )
                    .truncate(),
                );
            },
        );
        if closable {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(
                    ui,
                    26.0,
                    Icon::Close,
                    false,
                    pal.text_muted,
                    pal.text_primary,
                    pal.bg_hover,
                    pal.bg_hover,
                    "Close",
                )
                .clicked()
                {
                    close_clicked = true;
                }
            });
        }
    });
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);
    close_clicked
}

fn show_discovery_modal(ctx: &egui::Context, state: &mut UiState, backend: &mut AppBackend) {
    if !state.discovery.open {
        return;
    }
    let pal = palette(state.is_dark);
    let viewport = ctx.content_rect();
    let modal_w = (viewport.width() - 48.0).clamp(320.0, 720.0);
    let list_max_h = (viewport.height() - 410.0).clamp(110.0, 210.0);
    let field_w = (modal_w - 190.0).clamp(160.0, 440.0);

    let mut open = state.discovery.open;
    egui::Window::new("Discover & Add Surveillance Devices")
        .id(egui::Id::unique("rc_modal_discovery"))
        .title_bar(false)
        .frame(modal_frame(&pal))
        .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .fixed_size(vec2(modal_w, 0.0))
        .resizable(false)
        .show(ctx, |ui| {
            if modal_header(
                ui,
                &pal,
                Icon::Discover,
                pal.accent,
                pal.accent_soft,
                "Discover & Add Devices",
                "Scan local networks via ONVIF WS-Discovery, mDNS, or subnet probing — or add by IP/RTSP URL.",
                true,
            ) {
                open = false;
            }

            // Discovery controls card
            egui::Frame::new()
                .fill(pal.bg_input)
                .stroke(Stroke::new(1.0, pal.border_subtle))
                .corner_radius(CornerRadius::same(9))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut state.discovery.use_ws_discovery, "ONVIF WS-Discovery");
                        ui.checkbox(&mut state.discovery.use_mdns, "mDNS");
                        ui.checkbox(
                            &mut state.discovery.use_subnet_scan,
                            "Rate-limited Subnet Scan",
                        );
                        if state.discovery.use_subnet_scan {
                            ui.add(
                                egui::TextEdit::singleline(&mut state.discovery.custom_cidr)
                                    .hint_text("CIDR e.g. 192.168.1.0/24")
                                    .font(font_ui(11.5))
                                    .desired_width(175.0),
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_enabled_ui(!state.discovery.scanning, |ui| {
                                if primary_button(ui, &pal, Some(Icon::Discover), "Scan Network")
                                    .clicked()
                                {
                                    state.discovery.scanning = true;
                                    let custom_cidrs = if state.discovery.custom_cidr.trim().is_empty()
                                    {
                                        Vec::new()
                                    } else {
                                        vec![state.discovery.custom_cidr.trim().to_string()]
                                    };
                                    backend.spawn_discovery(
                                        DiscoveryOptions {
                                            enable_ws_discovery: state.discovery.use_ws_discovery,
                                            enable_mdns: state.discovery.use_mdns,
                                            enable_subnet_scan: state.discovery.use_subnet_scan,
                                            rate_limit_pps: state.settings.discovery_rate_limit_pps,
                                            timeout_ms: state.settings.connection_timeout_ms,
                                            custom_cidrs,
                                        },
                                        state.devices.clone(),
                                    );
                                }
                            });
                        });
                    });
                });

            if state.discovery.scanning {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0).color(pal.accent));
                    ui.label(
                        RichText::new("Scanning local network interfaces...")
                            .font(font_ui(12.0))
                            .color(pal.accent),
                    );
                });
            }

            ui.add_space(10.0);
            section_eyebrow(ui, &pal, "Discovered Devices");
            ui.add_space(4.0);

            egui::Frame::new()
                .fill(pal.bg_input)
                .stroke(Stroke::new(1.0, pal.border_subtle))
                .corner_radius(CornerRadius::same(9))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(list_max_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 5.0;
                            if state.discovery.discovered.is_empty() && !state.discovery.scanning {
                                ui.add_space(10.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new(
                                            "No devices found yet. Enable Subnet Scan or add manually below.",
                                        )
                                        .font(font_ui(11.5))
                                        .color(pal.text_muted),
                                    );
                                });
                                ui.add_space(10.0);
                            }

                            let discovered = state.discovery.discovered.clone();
                            for dev in discovered {
                                egui::Frame::new()
                                    .fill(pal.bg_card)
                                    .stroke(Stroke::new(1.0, pal.border_subtle))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(10, 7))
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(
                                                RichText::new(
                                                    dev.name.as_deref().unwrap_or(&dev.host),
                                                )
                                                .font(font_semibold(12.5))
                                                .color(pal.text_primary),
                                            );
                                            pill_badge(
                                                ui,
                                                &dev.host,
                                                pal.text_secondary,
                                                pal.bg_elevated,
                                            );
                                            pill_badge(
                                                ui,
                                                dev.vendor.display_name(),
                                                pal.accent,
                                                pal.accent_soft,
                                            );
                                            pill_badge(
                                                ui,
                                                dev.discovery_method.display_name(),
                                                pal.text_muted,
                                                pal.bg_input,
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if primary_button(
                                                        ui,
                                                        &pal,
                                                        Some(Icon::Plus),
                                                        "Add",
                                                    )
                                                    .clicked()
                                                    {
                                                        let target = dev
                                                            .onvif_xaddr
                                                            .clone()
                                                            .unwrap_or_else(|| dev.host.clone());
                                                        backend.spawn_onboard_device(
                                                            target,
                                                            dev.name.clone(),
                                                            Some(dev.vendor),
                                                            Some(dev.http_port),
                                                            Some(dev.rtsp_port),
                                                            !is_local_lan_host(&dev.host),
                                                            state.settings.default_transport,
                                                            None,
                                                            true,
                                                            state.settings.connection_timeout_ms,
                                                        );
                                                    }
                                                },
                                            );
                                        });
                                    });
                            }
                        });
                });

            ui.add_space(12.0);
            section_eyebrow(ui, &pal, "Add Manually (IP, Hostname, ONVIF URL, or RTSP URL)");
            ui.add_space(6.0);

            egui::Grid::new("manual_add_grid")
                .num_columns(2)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Host / URL")
                            .font(font_ui(12.0))
                            .color(pal.text_secondary),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut state.discovery.manual_target)
                            .hint_text("192.168.1.50 or rtsp://192.168.1.50:554/stream1")
                            .font(font_ui(11.5))
                            .desired_width(field_w),
                    );
                    ui.end_row();

                    ui.label(
                        RichText::new("Display Name")
                            .font(font_ui(12.0))
                            .color(pal.text_secondary),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut state.discovery.manual_name)
                            .hint_text("Optional camera / DVR name")
                            .desired_width(field_w),
                    );
                    ui.end_row();

                    ui.label(
                        RichText::new("Vendor / Protocol")
                            .font(font_ui(12.0))
                            .color(pal.text_secondary),
                    );
                    egui::ComboBox::from_id_salt("manual_vendor_cb")
                        .selected_text(state.discovery.manual_vendor.display_name())
                        .width(field_w.min(250.0))
                        .show_ui(ui, |ui| {
                            for v in VendorKind::all() {
                                ui.selectable_value(
                                    &mut state.discovery.manual_vendor,
                                    *v,
                                    v.display_name(),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label(
                        RichText::new("Ports (HTTP / RTSP)")
                            .font(font_ui(12.0))
                            .color(pal.text_secondary),
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut state.discovery.manual_http_port)
                                .hint_text("80")
                                .font(font_ui(11.5))
                                .desired_width(72.0),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut state.discovery.manual_rtsp_port)
                                .hint_text("554")
                                .font(font_ui(11.5))
                                .desired_width(72.0),
                        );
                        ui.add_space(6.0);
                        ui.checkbox(&mut state.discovery.manual_verify_tls, "Verify HTTPS TLS");
                    });
                    ui.end_row();

                    ui.label(
                        RichText::new("Transport")
                            .font(font_ui(12.0))
                            .color(pal.text_secondary),
                    );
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
                                        state.discovery.manual_transport == t,
                                        t.display_name(),
                                    )
                                    .clicked()
                                    {
                                        state.discovery.manual_transport = t;
                                    }
                                }
                            });
                        });
                    ui.end_row();
                });

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if primary_button(ui, &pal, Some(Icon::Plus), "Connect & Add Device").clicked() {
                    let target = state.discovery.manual_target.trim().to_string();
                    if !target.is_empty() {
                        let name = (!state.discovery.manual_name.trim().is_empty())
                            .then(|| state.discovery.manual_name.trim().to_string());
                        let http_port = state.discovery.manual_http_port.trim().parse().ok();
                        let rtsp_port = state.discovery.manual_rtsp_port.trim().parse().ok();
                        backend.spawn_onboard_device(
                            target,
                            name,
                            Some(state.discovery.manual_vendor),
                            http_port,
                            rtsp_port,
                            state.discovery.manual_verify_tls,
                            state.discovery.manual_transport,
                            None,
                            true,
                            state.settings.connection_timeout_ms,
                        );
                    }
                }
                if secondary_button(ui, &pal, None, "Close").clicked() {
                    open = false;
                }
            });
        });
    state.discovery.open = open;
}

fn show_auth_prompt_modal(ctx: &egui::Context, state: &mut UiState, backend: &mut AppBackend) {
    if !state.auth_prompt.open {
        return;
    }
    let pal = palette(state.is_dark);
    let modal_w = (ctx.content_rect().width() - 48.0).clamp(300.0, 420.0);
    let input_w = (modal_w - 140.0).clamp(150.0, 260.0);
    let mut open = state.auth_prompt.open;
    egui::Window::new("Device Authentication Required")
        .id(egui::Id::unique("rc_modal_auth"))
        .title_bar(false)
        .frame(modal_frame(&pal))
        .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .collapsible(false)
        .resizable(false)
        .fixed_size(vec2(modal_w, 0.0))
        .show(ctx, |ui| {
            if modal_header(
                ui,
                &pal,
                Icon::Lock,
                pal.accent,
                pal.accent_soft,
                "Authentication Required",
                "Enter device credentials to verify access and probe channels.",
                true,
            ) {
                open = false;
            }

            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Target")
                        .font(font_ui(11.5))
                        .color(pal.text_muted),
                );
                pill_badge(
                    ui,
                    &state.auth_prompt.target,
                    pal.text_primary,
                    pal.bg_input,
                );
            });

            if let Some(ref err) = state.auth_prompt.error_message {
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(pal.danger_soft)
                    .stroke(Stroke::new(1.0, pal.danger.linear_multiply(0.5)))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.label(RichText::new(err).font(font_ui(11.5)).color(pal.danger));
                    });
            }

            ui.add_space(10.0);
            egui::Grid::new("auth_prompt_grid")
                .num_columns(2)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Username")
                            .font(font_ui(12.0))
                            .color(pal.text_secondary),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut state.auth_prompt.username)
                            .desired_width(input_w),
                    );
                    ui.end_row();

                    ui.label(
                        RichText::new("Password")
                            .font(font_ui(12.0))
                            .color(pal.text_secondary),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut state.auth_prompt.password)
                            .password(true)
                            .hint_text("Enter password")
                            .desired_width(input_w),
                    );
                    ui.end_row();
                });

            ui.add_space(8.0);
            ui.checkbox(
                &mut state.auth_prompt.save_credentials,
                "Save credentials securely in OS keyring (with encrypted fallback)",
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if primary_button(ui, &pal, Some(Icon::Shield), "Authenticate & Test").clicked() {
                    let creds = DeviceCredentials::new(
                        state.auth_prompt.username.trim(),
                        state.auth_prompt.password.clone(),
                    );
                    backend.spawn_onboard_device(
                        state.auth_prompt.target.clone(),
                        state.auth_prompt.display_name.clone(),
                        state.auth_prompt.vendor_hint,
                        state.auth_prompt.http_port,
                        state.auth_prompt.rtsp_port,
                        state.auth_prompt.verify_tls,
                        state.auth_prompt.transport,
                        Some(creds),
                        state.auth_prompt.save_credentials,
                        state.settings.connection_timeout_ms,
                    );
                    state.auth_prompt.password.clear();
                    state.auth_prompt.open = false;
                }
                if secondary_button(ui, &pal, None, "Cancel").clicked() {
                    state.auth_prompt.password.clear();
                    state.auth_prompt.open = false;
                }
            });
        });
    if !open {
        state.auth_prompt.password.clear();
        state.auth_prompt.open = false;
    }
}

fn show_reboot_confirm_modal(ctx: &egui::Context, state: &mut UiState, backend: &mut AppBackend) {
    let Some(dev_id) = state.confirm_reboot_device else {
        return;
    };
    let Some(dev) = state.find_device(dev_id).cloned() else {
        state.confirm_reboot_device = None;
        return;
    };
    let pal = palette(state.is_dark);
    let modal_w = (ctx.content_rect().width() - 48.0).clamp(300.0, 410.0);
    egui::Window::new("Confirm Device Reboot")
        .id(egui::Id::unique("rc_modal_reboot"))
        .title_bar(false)
        .frame(modal_frame(&pal))
        .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .collapsible(false)
        .resizable(false)
        .fixed_size(vec2(modal_w, 0.0))
        .show(ctx, |ui| {
            if modal_header(
                ui,
                &pal,
                Icon::Refresh,
                pal.danger,
                pal.danger_soft,
                "Confirm Device Reboot",
                "This action will interrupt live monitoring briefly.",
                true,
            ) {
                state.confirm_reboot_device = None;
                return;
            }

            egui::Frame::new()
                .fill(pal.warn_soft)
                .stroke(Stroke::new(1.0, pal.warn.linear_multiply(0.5)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("Reboot '{}' ({})?", dev.name, dev.host))
                            .font(font_semibold(13.0))
                            .color(pal.warn),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(
                            "Live streams and local recordings from this device will pause until it comes back online.",
                        )
                        .font(font_ui(11.5))
                        .color(pal.text_secondary),
                    );
                });

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if danger_button(ui, &pal, Some(Icon::Refresh), "Confirm Reboot").clicked() {
                    backend.spawn_reboot_device(dev, state.settings.connection_timeout_ms);
                    state.confirm_reboot_device = None;
                }
                if secondary_button(ui, &pal, None, "Cancel").clicked() {
                    state.confirm_reboot_device = None;
                }
            });
        });
}

fn show_rename_channel_modal(ctx: &egui::Context, state: &mut UiState, backend: &mut AppBackend) {
    let Some(ch_id) = state.rename_channel_id else {
        return;
    };
    let pal = palette(state.is_dark);
    let modal_w = (ctx.content_rect().width() - 48.0).clamp(280.0, 350.0);
    egui::Window::new("Rename Camera Channel")
        .id(egui::Id::unique("rc_modal_rename_ch"))
        .title_bar(false)
        .frame(modal_frame(&pal))
        .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .collapsible(false)
        .resizable(false)
        .fixed_size(vec2(modal_w, 0.0))
        .show(ctx, |ui| {
            if modal_header(
                ui,
                &pal,
                Icon::Edit,
                pal.accent,
                pal.accent_soft,
                "Rename Camera Channel",
                "Update the display label shown across the drawer and video HUD.",
                true,
            ) {
                state.rename_channel_id = None;
                return;
            }

            ui.add(
                egui::TextEdit::singleline(&mut state.rename_channel_buf)
                    .hint_text("Channel display name")
                    .desired_width(ui.available_width().max(160.0)),
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if primary_button(ui, &pal, None, "Save Name").clicked() {
                    let trimmed = state.rename_channel_buf.trim().to_string();
                    if !trimmed.is_empty() && backend.repo.rename_channel(ch_id, &trimmed).is_ok() {
                        state.devices = backend.repo.list_devices().unwrap_or_default();
                    }
                    state.rename_channel_id = None;
                }
                if secondary_button(ui, &pal, None, "Cancel").clicked() {
                    state.rename_channel_id = None;
                }
            });
        });
}
