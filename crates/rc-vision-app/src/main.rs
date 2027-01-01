#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod backend;
mod state;
mod theme;
mod ui;
mod video_renderer;

use app::RcVisionApp;
use backend::AppBackend;
use theme::build_app_icon;
use tracing_subscriber::EnvFilter;

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,wgpu_core=warn,wgpu_hal=warn,naga=warn")),
        )
        .init();

    let backend = AppBackend::bootstrap()?;

    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration {
        surface: eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY,
        ..Default::default()
    };
    wgpu_options.on_surface_status = std::sync::Arc::new(|status| match status {
        eframe::egui_wgpu::wgpu::CurrentSurfaceTexture::Outdated => {
            eframe::egui_wgpu::SurfaceErrorAction::Reconfigure
        }
        eframe::egui_wgpu::wgpu::CurrentSurfaceTexture::Lost
        | eframe::egui_wgpu::wgpu::CurrentSurfaceTexture::Validation => {
            tracing::warn!(?status, "recreating wgpu surface after compositor status");
            eframe::egui_wgpu::SurfaceErrorAction::RecreateSurface
        }
        eframe::egui_wgpu::wgpu::CurrentSurfaceTexture::Occluded => {
            eframe::egui_wgpu::SurfaceErrorAction::SkipFrame
        }
        other => {
            tracing::warn!(?other, "dropped wgpu frame");
            eframe::egui_wgpu::SurfaceErrorAction::SkipFrame
        }
    });

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RCVision — CCTV Surveillance")
            .with_app_id("org.rcvision.RCVision")
            .with_inner_size([1360.0, 820.0])
            .with_min_inner_size([920.0, 600.0])
            .with_icon(build_app_icon()),
        wgpu_options,
        ..Default::default()
    };

    eframe::run_native(
        "RCVision",
        native_options,
        Box::new(move |cc| Ok(Box::new(RcVisionApp::new(cc, backend)))),
    )
    .map_err(|e| anyhow::anyhow!("eframe error: {e}"))
}

#[cfg(test)]
mod tests {
    use crate::ui::live_view::compute_layout_rects;
    use crate::video_renderer::compute_video_rect;
    use rc_vision_core::{AspectRatioMode, LayoutPreset};

    #[test]
    fn layout_grid_computes_exact_panel_counts_up_to_16() {
        let area = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1600.0, 900.0));
        assert_eq!(compute_layout_rects(area, LayoutPreset::Single1x1).len(), 1);
        assert_eq!(compute_layout_rects(area, LayoutPreset::Grid2x2).len(), 4);
        assert_eq!(compute_layout_rects(area, LayoutPreset::Grid3x3).len(), 9);
        assert_eq!(compute_layout_rects(area, LayoutPreset::Grid4x4).len(), 16);
        assert_eq!(
            compute_layout_rects(area, LayoutPreset::Focus1Plus5).len(),
            6
        );
        assert_eq!(
            compute_layout_rects(area, LayoutPreset::Focus1Plus7).len(),
            8
        );
    }

    #[test]
    fn aspect_ratio_math_preserves_video_proportions() {
        let panel = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 800.0));
        let fit = compute_video_rect(panel, 1920, 1080, AspectRatioMode::Preserve);
        assert!((fit.width() - 800.0).abs() < 1.0);
        assert!((fit.height() - 450.0).abs() < 1.0);

        let stretch = compute_video_rect(panel, 1920, 1080, AspectRatioMode::Stretch);
        assert_eq!(stretch, panel);
    }

    #[test]
    fn inter_fonts_load_into_egui_context() {
        let ctx = egui::Context::default();
        crate::theme::configure_fonts(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.label(egui::RichText::new("Inter Regular 123").font(crate::theme::font_ui(12.5)));
            ui.label(egui::RichText::new("Inter Medium 456").font(crate::theme::font_medium(12.5)));
            ui.label(
                egui::RichText::new("Inter SemiBold 789").font(crate::theme::font_semibold(14.0)),
            );
        });
        assert!(!output.textures_delta.set.is_empty());
        output.textures_delta.clear();
    }

    #[test]
    fn ui_pages_produce_bounded_valid_meshes() {
        let dir = std::env::temp_dir().join(format!("rc_vis_ui_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let repo = rc_vision_storage::StorageRepository::open(&dir.join("db.sqlite")).unwrap();
        let creds_store = std::sync::Arc::new(rc_vision_platform::HybridCredentialStore::new(
            dir.join("vault.bin"),
            dir.join("vault.key"),
        ));
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let mut backend = crate::backend::AppBackend {
            runtime,
            repo,
            creds_store,
            decoder_caps: rc_vision_media::DecoderCapabilities::probe(),
            live_slots: std::collections::HashMap::new(),
            preview_stream: None,
            tx,
            rx,
            egui_ctx: None,
            live_ui_active: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
            last_video_repaint_ms: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            started_at: std::time::Instant::now(),
        };
        let mut state = crate::state::UiState {
            page: crate::state::ActivePage::Settings,
            sidebar_collapsed: false,
            favorites_only: false,
            selected_group_id: None,
            system_theme: rc_vision_core::ThemeMode::Dark,
            is_dark: true,
            is_fullscreen: false,
            devices: Vec::new(),
            groups: Vec::new(),
            favorites: Vec::new(),
            saved_layouts: Vec::new(),
            active_layout: rc_vision_core::LayoutConfig::new(
                "2x2",
                rc_vision_core::LayoutPreset::Grid2x2,
            ),
            maximized_slot: None,
            selected_slot: 0,
            custom_rows: 2,
            custom_cols: 3,
            new_layout_name: String::new(),
            hover_preview_channel: None,
            settings: rc_vision_core::AppSettings::default(),
            discovery: crate::state::DiscoveryModalState::default(),
            auth_prompt: crate::state::AuthPromptState::default(),
            selected_device_id: None,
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

        let ctx = egui::Context::default();
        crate::theme::configure_fonts(&ctx);
        crate::theme::apply_theme(&ctx, state.settings.theme, state.system_theme);

        for name in ["Settings", "Devices", "LiveView"] {
            state.page = match name {
                "Settings" => crate::state::ActivePage::Settings,
                "Devices" => crate::state::ActivePage::Devices,
                _ => crate::state::ActivePage::LiveView,
            };
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1360.0, 820.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| match state.page {
                    crate::state::ActivePage::LiveView => {
                        crate::ui::live_view::show_live_view(ui, &mut state, &mut backend);
                    }
                    crate::state::ActivePage::Devices => {
                        crate::ui::devices_view::show_devices_view(ui, &mut state, &mut backend);
                    }
                    crate::state::ActivePage::Settings => {
                        crate::ui::settings_view::show_settings_view(ui, &mut state, &mut backend);
                    }
                });
            });
            let primitives = ctx.tessellate(output.shapes, 1.0);
            output.textures_delta.clear();
            let mut idx_count = 0usize;
            let mut vtx_count = 0usize;
            for p in &primitives {
                if let egui::epaint::Primitive::Mesh(m) = &p.primitive {
                    idx_count += m.indices.len();
                    vtx_count += m.vertices.len();
                    for v in &m.vertices {
                        assert!(v.pos.x.is_finite() && v.pos.y.is_finite());
                    }
                }
            }
            eprintln!("UI_MESH {name}: vertices={vtx_count}, indices={idx_count}");
            assert!(
                idx_count < 120_000,
                "{name} index count too high: {idx_count}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
