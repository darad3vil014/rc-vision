use crate::backend::{AppBackend, BackendEvent};
use crate::state::{ActivePage, AuthPromptState, DiscoveryModalState, UiState};
use crate::theme::{
    Palette, apply_theme, configure_fonts, font_medium, font_semibold, font_ui, palette,
};
use crate::ui::{
    devices_view::show_devices_view,
    icons::{Icon, draw_icon, draw_layout_glyph},
    live_view::{show_live_view, sync_all_active_streams},
    modals::show_modals,
    settings_view::show_settings_view,
    sidebar::{assign_all_device_channels, show_sidebar},
    widgets::{icon_button, pill_badge},
};
use crate::video_renderer::GpuVideoRenderer;
use egui::{CornerRadius, Margin, Rect, RichText, Sense, Stroke, pos2, vec2};
use rc_vision_core::{LayoutConfig, LayoutPreset, SessionState, ThemeMode};
use std::time::{Duration, Instant};

pub struct RcVisionApp {
    backend: AppBackend,
    state: UiState,
    last_session_save: Instant,
    last_applied_theme: (ThemeMode, ThemeMode),
}

impl RcVisionApp {
    pub fn new(cc: &eframe::CreationContext<'_>, mut backend: AppBackend) -> Self {
        configure_fonts(&cc.egui_ctx);

        if let Some(render_state) = cc.wgpu_render_state.as_ref() {
            render_state.device.set_device_lost_callback(|reason, msg| {
                tracing::error!(?reason, message = %msg, "wgpu device lost");
            });
            GpuVideoRenderer::init(render_state);
        }
        backend.set_egui_ctx(cc.egui_ctx.clone());

        let settings = backend.repo.load_settings().unwrap_or_default();
        let devices = backend.repo.list_devices().unwrap_or_default();
        let groups = backend.repo.list_groups().unwrap_or_default();
        let favorites = backend.repo.list_favorites().unwrap_or_default();
        let saved_layouts = backend.repo.list_layouts().unwrap_or_default();
        let session = backend.repo.load_session().unwrap_or_default();

        let active_layout = session
            .active_layout_id
            .and_then(|id| saved_layouts.iter().find(|l| l.id == id).cloned())
            .or_else(|| saved_layouts.first().cloned())
            .unwrap_or_else(|| LayoutConfig::new("Default 2×2", LayoutPreset::Grid2x2));

        let mut state = UiState {
            page: ActivePage::from_str_or_default(&session.active_page),
            sidebar_collapsed: session.sidebar_collapsed,
            favorites_only: false,
            selected_group_id: None,
            system_theme: ThemeMode::Dark,
            is_dark: true,
            is_fullscreen: false,
            devices: devices.clone(),
            groups,
            favorites,
            saved_layouts,
            active_layout,
            maximized_slot: None,
            selected_slot: 0,
            custom_rows: 2,
            custom_cols: 3,
            new_layout_name: String::new(),
            hover_preview_channel: None,
            settings,
            discovery: DiscoveryModalState::default(),
            auth_prompt: AuthPromptState::default(),
            selected_device_id: devices.first().map(|d| d.id),
            editing_creds: None,
            remote_config: None,
            confirm_reboot_device: None,
            rename_channel_id: None,
            rename_channel_buf: String::new(),
            new_group_name: String::new(),
            new_group_building: String::new(),
            new_group_location: String::new(),
            new_group_department: String::new(),
            toasts: Vec::new(),
        };

        state.is_dark = apply_theme(&cc.egui_ctx, state.settings.theme, state.system_theme);
        let last_applied_theme = (state.settings.theme, state.system_theme);

        Self {
            backend,
            state,
            last_session_save: Instant::now(),
            last_applied_theme,
        }
    }

    fn process_backend_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.backend.rx.try_recv() {
            match ev {
                BackendEvent::SystemThemeDetected(mode) => {
                    self.state.system_theme = mode;
                    self.state.is_dark = apply_theme(ctx, self.state.settings.theme, mode);
                }
                BackendEvent::DiscoveryFinished(list) => {
                    self.state.discovery.scanning = false;
                    self.state.discovery.discovered = list;
                    self.state.devices = self.backend.repo.list_devices().unwrap_or_default();
                }
                BackendEvent::DeviceOnboarded {
                    device,
                    creds,
                    save_creds,
                } => {
                    if save_creds && let Some(ref c) = creds {
                        self.backend.persist_credentials_sync(device.id, c);
                    }
                    if self.backend.repo.upsert_device(&device).is_ok() {
                        self.state.devices = self.backend.repo.list_devices().unwrap_or_default();
                        self.state.selected_device_id = Some(device.id);
                        assign_all_device_channels(&mut self.state, &device);
                        sync_all_active_streams(&self.state, &mut self.backend);
                        self.state.push_toast(
                            false,
                            format!(
                                "Added '{}' ({} channel(s))",
                                device.name,
                                device.channels.len()
                            ),
                        );
                    }
                }
                BackendEvent::DeviceReprobed(device) => {
                    if self.backend.repo.upsert_device(&device).is_ok() {
                        self.state.devices = self.backend.repo.list_devices().unwrap_or_default();
                        assign_all_device_channels(&mut self.state, &device);
                        sync_all_active_streams(&self.state, &mut self.backend);
                        self.state.push_toast(
                            false,
                            format!(
                                "Detected {} channel(s) on '{}'",
                                device.channels.len(),
                                device.name
                            ),
                        );
                    }
                }
                BackendEvent::AuthPromptRequired {
                    target,
                    display_name,
                    vendor_hint,
                    http_port,
                    rtsp_port,
                    verify_tls,
                    transport,
                    error_message,
                } => {
                    self.state.auth_prompt = AuthPromptState {
                        open: true,
                        target,
                        display_name,
                        vendor_hint,
                        http_port,
                        rtsp_port,
                        verify_tls,
                        transport,
                        username: "admin".into(),
                        password: String::new(),
                        save_credentials: true,
                        error_message,
                    };
                }
                BackendEvent::RemoteConfigLoaded { device_id, config } => {
                    self.state.remote_config = Some((device_id, config));
                    self.state
                        .push_toast(false, "Loaded remote device configuration");
                }
                BackendEvent::RemoteConfigApplied(msg) | BackendEvent::RebootResult(msg) => {
                    self.state.push_toast(false, msg);
                }
                BackendEvent::StatusToast { is_error, message } => {
                    self.state.push_toast(is_error, message);
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let wants_text = ctx.egui_wants_keyboard_input();

        if ctx.input(|i| i.key_pressed(egui::Key::F11)) {
            self.state.is_fullscreen = !self.state.is_fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.state.is_fullscreen));
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.state.maximized_slot.is_some() {
                self.state.maximized_slot = None;
                sync_all_active_streams(&self.state, &mut self.backend);
            } else if self.state.is_fullscreen {
                self.state.is_fullscreen = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::D)) {
            self.state.discovery.open = true;
        }

        if !wants_text && self.state.page == ActivePage::LiveView {
            for (key, preset) in [
                (egui::Key::Num1, LayoutPreset::Single1x1),
                (egui::Key::Num2, LayoutPreset::Grid2x2),
                (egui::Key::Num3, LayoutPreset::Grid3x3),
                (egui::Key::Num4, LayoutPreset::Grid4x4),
            ] {
                if ctx.input(|i| i.key_pressed(key)) {
                    self.state.maximized_slot = None;
                    self.state.active_layout.resize_for_preset(preset);
                    sync_all_active_streams(&self.state, &mut self.backend);
                }
            }
        }
    }

    fn save_session_now(&self) {
        let _ = self.backend.repo.save_layout(&self.state.active_layout);
        let _ = self.backend.repo.save_session(&SessionState {
            active_layout_id: Some(self.state.active_layout.id),
            active_page: self.state.page.as_str().to_string(),
            sidebar_collapsed: self.state.sidebar_collapsed,
            search_query: String::new(),
        });
    }
}

impl eframe::App for RcVisionApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.process_backend_events(&ctx);
        let theme_key = (self.state.settings.theme, self.state.system_theme);
        if theme_key != self.last_applied_theme {
            self.state.is_dark =
                apply_theme(&ctx, self.state.settings.theme, self.state.system_theme);
            self.last_applied_theme = theme_key;
        }
        self.backend.set_live_ui_active(
            self.state.page == ActivePage::LiveView || self.state.hover_preview_channel.is_some(),
        );
        self.handle_shortcuts(&ctx);

        // Persist session periodically without blocking.
        if self.last_session_save.elapsed() >= Duration::from_secs(5) {
            self.save_session_now();
            self.last_session_save = Instant::now();
        }

        // Expire old toasts.
        let now = Instant::now();
        self.state.toasts.retain(|t| t.expires_at > now);

        let pal = palette(self.state.is_dark);
        let compact_window = ctx.content_rect().width() < 1060.0;

        // 1. Far-left Slim Vertical Navigation Rail (hidden in fullscreen Live View).
        if !self.state.is_fullscreen {
            render_nav_rail(ui, &mut self.state, &mut self.backend, &pal);
        }

        // 2. Sleek Top Command Header (hidden in fullscreen).
        if !self.state.is_fullscreen {
            render_command_bar(ui, &mut self.state, &mut self.backend, &pal, compact_window);
        }

        // 3. Collapsible Camera Drawer (hidden in fullscreen).
        if !self.state.is_fullscreen {
            show_sidebar(ui, &mut self.state, &mut self.backend);
        }

        // 4. Primary Workspace Stage.
        let stage_fill = if self.state.page == ActivePage::LiveView {
            pal.bg_void
        } else {
            pal.bg_panel
        };
        let stage_margin = if self.state.page == ActivePage::LiveView {
            Margin::same(if self.state.is_fullscreen { 4 } else { 10 })
        } else if compact_window {
            Margin::symmetric(14, 14)
        } else {
            Margin::symmetric(22, 18)
        };

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(stage_fill)
                    .inner_margin(stage_margin),
            )
            .show(ui, |ui| match self.state.page {
                ActivePage::LiveView => show_live_view(ui, &mut self.state, &mut self.backend),
                ActivePage::Devices => show_devices_view(ui, &mut self.state, &mut self.backend),
                ActivePage::Settings => show_settings_view(ui, &mut self.state, &mut self.backend),
            });

        // 5. Modals (Discovery, Auth Prompt, Reboot Confirmation, Channel Rename).
        show_modals(&ctx, &mut self.state, &mut self.backend);

        // 6. Modern Floating Pill Toasts.
        render_toasts(ui, &ctx, &mut self.state, &pal);
    }

    fn on_exit(&mut self) {
        self.save_session_now();
        self.backend.live_slots.clear();
    }
}

fn render_nav_rail(
    ui: &mut egui::Ui,
    state: &mut UiState,
    backend: &mut AppBackend,
    pal: &Palette,
) {
    egui::Panel::left("rc_nav_rail")
        .exact_size(64.0)
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(pal.bg_rail)
                .stroke(Stroke::new(1.0, pal.border_subtle))
                .inner_margin(Margin::symmetric(6, 10)),
        )
        .show(ui, |ui| {
            let panel_left = ui.max_rect().min.x - 6.0;
            ui.vertical_centered(|ui| {
                // Brand mark badge
                let (brand_rect, brand_resp) =
                    ui.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
                ui.painter().rect_filled(brand_rect, 10.0, pal.accent_soft);
                ui.painter().rect_stroke(
                    brand_rect,
                    10.0,
                    Stroke::new(1.0, pal.accent_border),
                    egui::StrokeKind::Inside,
                );
                draw_icon(
                    ui.painter(),
                    brand_rect.shrink(7.0),
                    Icon::BrandMark,
                    pal.accent,
                );
                if brand_resp
                    .on_hover_text("RC Vision — Live Monitor")
                    .clicked()
                {
                    state.page = ActivePage::LiveView;
                }

                ui.add_space(16.0);

                // Main route icons
                for (icon, label, page) in [
                    (Icon::Live, "Live", ActivePage::LiveView),
                    (Icon::Devices, "Devices", ActivePage::Devices),
                    (Icon::Settings, "Settings", ActivePage::Settings),
                ] {
                    let active = state.page == page;
                    let (rect, resp) = ui.allocate_exact_size(vec2(50.0, 48.0), Sense::click());
                    if active {
                        ui.painter().rect_filled(rect, 9.0, pal.accent_soft);
                        // Flush active indicator pill along left edge of nav rail
                        let ind = Rect::from_min_size(
                            pos2(panel_left, rect.center().y - 12.0),
                            vec2(3.0, 24.0),
                        );
                        ui.painter().rect_filled(ind, 2.0, pal.accent);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, 9.0, pal.bg_elevated);
                    }

                    let fg = if active {
                        pal.accent
                    } else if resp.hovered() {
                        pal.text_primary
                    } else {
                        pal.text_muted
                    };
                    let icon_rect = Rect::from_center_size(
                        pos2(rect.center().x, rect.min.y + 17.0),
                        vec2(19.0, 19.0),
                    );
                    draw_icon(ui.painter(), icon_rect, icon, fg);
                    ui.painter().text(
                        pos2(rect.center().x, rect.max.y - 10.0),
                        egui::Align2::CENTER_CENTER,
                        label,
                        font_medium(9.5),
                        fg,
                    );
                    if resp.clicked() {
                        state.page = page;
                    }
                    ui.add_space(4.0);
                }

                // Dock bottom utility actions
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    let (theme_icon, theme_tip) = match state.settings.theme {
                        ThemeMode::System => (Icon::Monitor, "Theme: System (click to cycle)"),
                        ThemeMode::Dark => (Icon::Moon, "Theme: Dark (click to cycle)"),
                        ThemeMode::Light => (Icon::Sun, "Theme: Light (click to cycle)"),
                    };
                    if icon_button(
                        ui,
                        36.0,
                        theme_icon,
                        false,
                        pal.text_muted,
                        pal.accent,
                        pal.bg_elevated,
                        pal.accent_soft,
                        theme_tip,
                    )
                    .clicked()
                    {
                        state.settings.theme = match state.settings.theme {
                            ThemeMode::Dark => ThemeMode::Light,
                            ThemeMode::Light => ThemeMode::System,
                            ThemeMode::System => ThemeMode::Dark,
                        };
                        let _ = backend.repo.save_settings(&state.settings);
                    }

                    ui.add_space(4.0);
                    if icon_button(
                        ui,
                        36.0,
                        Icon::Discover,
                        state.discovery.open,
                        pal.text_muted,
                        pal.accent,
                        pal.bg_elevated,
                        pal.accent_soft,
                        "Discover / Add Camera (Ctrl+D)",
                    )
                    .clicked()
                    {
                        state.discovery.open = true;
                    }

                    ui.add_space(4.0);
                    if icon_button(
                        ui,
                        36.0,
                        Icon::SidebarToggle,
                        !state.sidebar_collapsed,
                        pal.text_muted,
                        pal.accent,
                        pal.bg_elevated,
                        pal.accent_soft,
                        "Toggle Camera Drawer",
                    )
                    .clicked()
                    {
                        state.sidebar_collapsed = !state.sidebar_collapsed;
                    }
                });
            });
        });
}

fn render_command_bar(
    ui: &mut egui::Ui,
    state: &mut UiState,
    backend: &mut AppBackend,
    pal: &Palette,
    compact_window: bool,
) {
    egui::Panel::top("rc_command_bar")
        .exact_size(52.0)
        .frame(
            egui::Frame::new()
                .fill(pal.bg_rail)
                .stroke(Stroke::new(1.0, pal.border_subtle))
                .inner_margin(Margin::symmetric(16, 0)),
        )
        .show(ui, |ui| {
            let bar_rect = ui.max_rect();

            let total_channels: usize = state.devices.iter().map(|d| d.channels.len()).sum();
            let (title, subtitle) = match state.page {
                ActivePage::LiveView => (
                    "Live Monitor",
                    format!(
                        "{}  ·  {}",
                        state.active_layout.name,
                        state.active_layout.preset.display_name()
                    ),
                ),
                ActivePage::Devices => (
                    "Device Fleet",
                    format!(
                        "{} device(s)  ·  {} channel(s)",
                        state.devices.len(),
                        total_channels
                    ),
                ),
                ActivePage::Settings => (
                    "Settings",
                    format!("Decoder: {}", backend.decoder_caps.summary()),
                ),
            };

            // Right zone: live status pill + fullscreen action.
            let right_w = if state.page == ActivePage::LiveView {
                160.0
            } else {
                230.0
            };
            let right_rect =
                Rect::from_min_max(pos2(bar_rect.max.x - right_w, bar_rect.min.y), bar_rect.max);

            // Left zone: title + subtitle + left-aligned layout selection boxes (Live View).
            let left_rect = Rect::from_min_max(
                bar_rect.min,
                pos2(
                    (right_rect.min.x - 8.0).max(bar_rect.min.x + 120.0),
                    bar_rect.max.y,
                ),
            );
            let mut left_ui = ui.new_child(egui::UiBuilder::new().max_rect(left_rect));
            left_ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if compact_window {
                    ui.add(
                        egui::Label::new(
                            RichText::new(title)
                                .font(font_semibold(14.5))
                                .color(pal.text_primary),
                        )
                        .truncate(),
                    );
                } else {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        let total_text_h = 31.0;
                        let pad = ((bar_rect.height() - total_text_h) * 0.5).max(0.0);
                        ui.add_space(pad);
                        ui.add(
                            egui::Label::new(
                                RichText::new(title)
                                    .font(font_semibold(14.5))
                                    .color(pal.text_primary),
                            )
                            .truncate(),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(subtitle)
                                    .font(font_ui(10.5))
                                    .color(pal.text_muted),
                            )
                            .truncate(),
                        );
                    });
                }

                if state.page == ActivePage::LiveView {
                    ui.add_space(12.0);
                    let (sep_r, _) = ui.allocate_exact_size(vec2(1.0, 24.0), Sense::hover());
                    ui.painter().line_segment(
                        [
                            pos2(sep_r.center().x, sep_r.min.y),
                            pos2(sep_r.center().x, sep_r.max.y),
                        ],
                        Stroke::new(1.0, pal.border_subtle),
                    );
                    ui.add_space(12.0);

                    egui::Frame::new()
                        .fill(pal.bg_input)
                        .stroke(Stroke::new(1.0, pal.border_subtle))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(4, 3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                for (tip, preset) in [
                                    ("1×1 Single (Key: 1)", LayoutPreset::Single1x1),
                                    ("2×2 Quad (Key: 2)", LayoutPreset::Grid2x2),
                                    ("3×3 Nine (Key: 3)", LayoutPreset::Grid3x3),
                                    ("4×4 Sixteen (Key: 4)", LayoutPreset::Grid4x4),
                                    ("1+5 Focus", LayoutPreset::Focus1Plus5),
                                    ("1+7 Focus", LayoutPreset::Focus1Plus7),
                                ] {
                                    let active = state.active_layout.preset == preset
                                        && state.maximized_slot.is_none();
                                    let (rect, resp) =
                                        ui.allocate_exact_size(vec2(30.0, 24.0), Sense::click());
                                    if active {
                                        ui.painter().rect_filled(rect, 5.0, pal.accent_soft);
                                        ui.painter().rect_stroke(
                                            rect,
                                            5.0,
                                            Stroke::new(1.0, pal.accent_border),
                                            egui::StrokeKind::Inside,
                                        );
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(rect, 5.0, pal.bg_hover);
                                    }
                                    let fg = if active {
                                        pal.accent
                                    } else if resp.hovered() {
                                        pal.text_primary
                                    } else {
                                        pal.text_muted
                                    };
                                    draw_layout_glyph(ui.painter(), rect.shrink(3.0), preset, fg);
                                    if resp.on_hover_text(tip).clicked() {
                                        state.maximized_slot = None;
                                        state.active_layout.resize_for_preset(preset);
                                        sync_all_active_streams(state, backend);
                                    }
                                }
                            });
                        });
                }
            });

            let mut right_ui = ui.new_child(egui::UiBuilder::new().max_rect(right_rect));
            right_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if state.page == ActivePage::LiveView {
                    if icon_button(
                        ui,
                        30.0,
                        if state.is_fullscreen {
                            Icon::ExitFullscreen
                        } else {
                            Icon::Fullscreen
                        },
                        state.is_fullscreen,
                        pal.text_secondary,
                        pal.accent,
                        pal.bg_hover,
                        pal.accent_soft,
                        "Toggle Fullscreen (F11)",
                    )
                    .clicked()
                    {
                        state.is_fullscreen = !state.is_fullscreen;
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Fullscreen(
                                state.is_fullscreen,
                            ));
                    }
                    ui.add_space(6.0);
                }

                let active_streams = backend.live_slots.len();
                let (dot_fg, pill_bg) = if active_streams > 0 {
                    (pal.ok, pal.ok_soft)
                } else {
                    (pal.text_muted, pal.bg_elevated)
                };
                egui::Frame::new()
                    .fill(pill_bg)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(RichText::new("●").font(font_ui(8.5)).color(dot_fg));
                        let label = if active_streams > 0 {
                            format!("{active_streams}/16 LIVE")
                        } else {
                            "0/16 IDLE".to_string()
                        };
                        ui.label(RichText::new(label).font(font_semibold(10.5)).color(dot_fg));
                    });

                if state.page != ActivePage::LiveView && !compact_window {
                    pill_badge(
                        ui,
                        &format!("{} DEVICES", state.devices.len()),
                        pal.text_secondary,
                        pal.bg_elevated,
                    );
                }
            });
        });
}

fn render_toasts(ui: &mut egui::Ui, ctx: &egui::Context, state: &mut UiState, pal: &Palette) {
    if state.toasts.is_empty() {
        return;
    }
    let max_toast_w = (ctx.content_rect().width() - 40.0).clamp(220.0, 460.0);
    let mut dismiss_idx: Option<usize> = None;
    egui::Area::new(ui.make_persistent_id("rc_toast_area"))
        .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-18.0, -18.0))
        .show(ctx, |ui| {
            ui.set_max_width(max_toast_w);
            ui.spacing_mut().item_spacing.y = 8.0;
            for (idx, toast) in state.toasts.iter().enumerate() {
                let accent = if toast.is_error { pal.danger } else { pal.ok };
                egui::Frame::new()
                    .fill(pal.bg_card)
                    .stroke(Stroke::new(
                        1.0,
                        if toast.is_error {
                            pal.danger.linear_multiply(0.6)
                        } else {
                            pal.border_strong
                        },
                    ))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(12, 9))
                    .shadow(egui::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 0,
                        color: pal.shadow_color,
                    })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (bar_rect, _) =
                                ui.allocate_exact_size(vec2(3.0, 18.0), Sense::hover());
                            ui.painter().rect_filled(bar_rect, 2.0, accent);
                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&toast.text)
                                        .font(font_ui(12.0))
                                        .color(pal.text_primary),
                                )
                                .wrap(),
                            );
                            if icon_button(
                                ui,
                                20.0,
                                Icon::Close,
                                false,
                                pal.text_muted,
                                pal.text_primary,
                                pal.bg_hover,
                                pal.bg_hover,
                                "Dismiss",
                            )
                            .clicked()
                            {
                                dismiss_idx = Some(idx);
                            }
                        });
                    });
            }
        });
    if let Some(i) = dismiss_idx {
        state.toasts.remove(i);
    }
}
