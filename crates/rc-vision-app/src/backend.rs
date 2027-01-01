use chrono::{DateTime, Utc};
use rc_vision_core::{
    AppSettings, Device, DeviceCredentials, DiscoveredDevice, HardwareDecoderBackend, RcError,
    RecordingSegment, RecordingSource, RemoteDeviceConfig, StreamKind, StreamTransport, ThemeMode,
    VendorKind,
};
use rc_vision_discovery::{
    DiscoveryOptions, match_rediscovered_ip, probe_and_build_device_with_creds,
    reprobe_existing_device, run_discovery,
};
use rc_vision_media::{
    DecoderCapabilities, FrameSlot, MediaStream, StreamConfig, StreamStats, StreamStatus,
    configure_decoder_ranks,
};
use rc_vision_onvif::OnvifClient;
use rc_vision_platform::{
    CredentialStore, HybridCredentialStore, PlatformPaths, detect_system_theme_async,
};
use rc_vision_storage::StorageRepository;
use rc_vision_vendors::VendorClient;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Instant;
use uuid::Uuid;

#[derive(Debug)]
pub enum BackendEvent {
    SystemThemeDetected(ThemeMode),
    DiscoveryFinished(Vec<DiscoveredDevice>),
    DeviceOnboarded {
        device: Device,
        creds: Option<DeviceCredentials>,
        save_creds: bool,
    },
    DeviceReprobed(Device),
    AuthPromptRequired {
        target: String,
        display_name: Option<String>,
        vendor_hint: Option<VendorKind>,
        http_port: Option<u16>,
        rtsp_port: Option<u16>,
        verify_tls: bool,
        transport: StreamTransport,
        error_message: Option<String>,
    },
    RemoteConfigLoaded {
        device_id: Uuid,
        config: RemoteDeviceConfig,
    },
    RemoteConfigApplied(String),
    RebootResult(String),
    StatusToast {
        is_error: bool,
        message: String,
    },
}

pub struct LiveSlotHandle {
    pub stream: MediaStream,
    pub device_id: Uuid,
    pub channel_id: Uuid,
    pub stream_kind: StreamKind,
    pub active_recording_id: Option<Uuid>,
    pub active_recording_started: Option<DateTime<Utc>>,
}

pub struct AppBackend {
    pub runtime: tokio::runtime::Runtime,
    pub repo: StorageRepository,
    pub creds_store: Arc<HybridCredentialStore>,
    pub decoder_caps: DecoderCapabilities,
    pub live_slots: HashMap<usize, LiveSlotHandle>,
    pub preview_stream: Option<(Uuid, MediaStream)>,
    pub tx: mpsc::Sender<BackendEvent>,
    pub rx: mpsc::Receiver<BackendEvent>,
    pub egui_ctx: Option<egui::Context>,
    pub live_ui_active: Arc<AtomicBool>,
    pub last_video_repaint_ms: Arc<AtomicU64>,
    pub started_at: Instant,
}

impl AppBackend {
    pub fn bootstrap() -> anyhow::Result<Self> {
        let paths = PlatformPaths::discover()?;
        paths.ensure_dirs()?;

        let repo = StorageRepository::open(&paths.database_path)?;
        let creds_store = Arc::new(HybridCredentialStore::new(
            &paths.fallback_vault_path,
            &paths.fallback_key_path,
        ));
        let mut settings = repo.load_settings()?;
        if settings.local_recording_dir.is_empty() {
            settings.local_recording_dir = paths.recordings_dir.to_string_lossy().to_string();
        }
        if settings.snapshot_dir.is_empty() {
            settings.snapshot_dir = paths.snapshots_dir.to_string_lossy().to_string();
        }
        let _ = repo.save_settings(&settings);

        let decoder_caps = DecoderCapabilities::probe();
        configure_decoder_ranks(settings.hw_decoder);

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("rc-vision-async")
            .build()?;

        let (tx, rx) = mpsc::channel();

        // Detect system dark/light theme asynchronously via XDG Desktop Portal.
        {
            let tx_t = tx.clone();
            runtime.spawn(async move {
                let mode = detect_system_theme_async().await;
                let _ = tx_t.send(BackendEvent::SystemThemeDetected(mode));
            });
        }

        Ok(Self {
            runtime,
            repo,
            creds_store,
            decoder_caps,
            live_slots: HashMap::new(),
            preview_stream: None,
            tx,
            rx,
            egui_ctx: None,
            live_ui_active: Arc::new(AtomicBool::new(true)),
            last_video_repaint_ms: Arc::new(AtomicU64::new(0)),
            started_at: Instant::now(),
        })
    }

    pub fn set_egui_ctx(&mut self, ctx: egui::Context) {
        self.egui_ctx = Some(ctx);
    }

    pub fn set_live_ui_active(&self, active: bool) {
        self.live_ui_active.store(active, Ordering::Relaxed);
    }

    fn make_video_repaint_callback(&self) -> Option<Arc<dyn Fn() + Send + Sync>> {
        let ctx = self.egui_ctx.as_ref()?.clone();
        let active = Arc::clone(&self.live_ui_active);
        let last_ms = Arc::clone(&self.last_video_repaint_ms);
        let started_at = self.started_at;
        Some(Arc::new(move || {
            if !active.load(Ordering::Relaxed) {
                return;
            }
            let now_ms = started_at.elapsed().as_millis() as u64;
            let prev = last_ms.load(Ordering::Relaxed);
            if now_ms.saturating_sub(prev) >= 16
                && last_ms
                    .compare_exchange(prev, now_ms, Ordering::Relaxed, Ordering::Relaxed)
                    .is_ok()
            {
                ctx.request_repaint();
            }
        }))
    }

    fn wake_ui(&self) {
        if let Some(ctx) = &self.egui_ctx {
            ctx.request_repaint();
        }
    }

    pub fn spawn_discovery(&self, options: DiscoveryOptions, existing_devices: Vec<Device>) {
        let tx = self.tx.clone();
        let repo = self.repo.clone();
        let ctx = self.egui_ctx.clone();
        self.runtime.spawn(async move {
            let discovered = run_discovery(options).await;
            for mut dev in existing_devices {
                if let Some(hit) = match_rediscovered_ip(&dev, &discovered)
                    && hit.host != dev.host
                {
                    dev.host = hit.host.clone();
                    dev.http_port = hit.http_port;
                    dev.onvif_xaddr = hit.onvif_xaddr.clone();
                    dev.updated_at = Utc::now();
                    let _ = repo.upsert_device(&dev);
                }
            }
            let _ = tx.send(BackendEvent::DiscoveryFinished(discovered));
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn_onboard_device(
        &self,
        target: String,
        display_name: Option<String>,
        vendor_hint: Option<VendorKind>,
        http_port: Option<u16>,
        rtsp_port: Option<u16>,
        verify_tls: bool,
        transport: StreamTransport,
        creds: Option<DeviceCredentials>,
        save_creds: bool,
        timeout_ms: u64,
    ) {
        let tx = self.tx.clone();
        let ctx = self.egui_ctx.clone();
        self.runtime.spawn(async move {
            match probe_and_build_device_with_creds(
                &target,
                display_name.clone(),
                vendor_hint,
                http_port,
                rtsp_port,
                verify_tls,
                transport,
                creds.as_ref(),
                timeout_ms,
            )
            .await
            {
                Ok((device, effective_creds)) => {
                    let _ = tx.send(BackendEvent::DeviceOnboarded {
                        device,
                        creds: effective_creds,
                        save_creds,
                    });
                }
                Err(RcError::AuthRequired { .. }) => {
                    let _ = tx.send(BackendEvent::AuthPromptRequired {
                        target,
                        display_name,
                        vendor_hint,
                        http_port,
                        rtsp_port,
                        verify_tls,
                        transport,
                        error_message: None,
                    });
                }
                Err(RcError::AuthFailed { reason, .. }) => {
                    let _ = tx.send(BackendEvent::AuthPromptRequired {
                        target,
                        display_name,
                        vendor_hint,
                        http_port,
                        rtsp_port,
                        verify_tls,
                        transport,
                        error_message: Some(format!("Authentication failed: {reason}")),
                    });
                }
                Err(err) => {
                    let _ = tx.send(BackendEvent::StatusToast {
                        is_error: true,
                        message: format!("Failed to add device '{target}': {err}"),
                    });
                }
            }
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
    }

    pub fn spawn_reprobe_device(&self, existing: Device, timeout_ms: u64) {
        let tx = self.tx.clone();
        let store = Arc::clone(&self.creds_store);
        let ctx = self.egui_ctx.clone();
        self.runtime.spawn(async move {
            let creds = if existing.has_saved_credentials {
                store.load_credentials(existing.id).await.ok().flatten()
            } else {
                None
            };
            match reprobe_existing_device(&existing, creds.as_ref(), timeout_ms).await {
                Ok(updated) => {
                    let _ = tx.send(BackendEvent::DeviceReprobed(updated));
                }
                Err(e) => {
                    let _ = tx.send(BackendEvent::StatusToast {
                        is_error: true,
                        message: format!("Re-detect channels failed: {e}"),
                    });
                }
            }
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
    }

    pub fn persist_credentials_sync(&self, device_id: Uuid, creds: &DeviceCredentials) {
        let store = Arc::clone(&self.creds_store);
        let creds_clone = creds.clone();
        let _ = self
            .runtime
            .block_on(async move { store.save_credentials(device_id, &creds_clone).await });
    }

    pub fn load_credentials_sync(&self, device_id: Uuid) -> Option<DeviceCredentials> {
        let store = Arc::clone(&self.creds_store);
        self.runtime
            .block_on(async move { store.load_credentials(device_id).await.ok().flatten() })
    }

    pub fn delete_credentials_sync(&self, device_id: Uuid) {
        let store = Arc::clone(&self.creds_store);
        let _ = self
            .runtime
            .block_on(async move { store.delete_credentials(device_id).await });
    }

    pub fn ensure_live_stream(
        &mut self,
        slot_index: usize,
        device: &Device,
        channel_id: Uuid,
        stream_kind: StreamKind,
        audio_enabled: bool,
        settings: &AppSettings,
    ) {
        let Some(channel) = device.channels.iter().find(|c| c.id == channel_id) else {
            return;
        };
        let Some(profile) = channel.select_profile(stream_kind) else {
            return;
        };

        let target_uri = profile.rtsp_uri.clone();
        if let Some(existing) = self.live_slots.get_mut(&slot_index)
            && existing.device_id == device.id
            && existing.channel_id == channel_id
        {
            existing.stream.set_audio_enabled(audio_enabled);
            if existing.stream_kind != profile.kind || existing.stream.current_uri() != target_uri {
                existing.stream_kind = profile.kind;
                existing.stream.switch_uri(target_uri, device.transport);
            }
            return;
        }

        self.live_slots.remove(&slot_index);

        let frame_slot = FrameSlot::new();
        if let Some(cb) = self.make_video_repaint_callback() {
            frame_slot.set_repaint_callback(cb);
        }

        let creds = if device.has_saved_credentials {
            self.load_credentials_sync(device.id)
        } else {
            None
        };

        let stream = MediaStream::start(
            StreamConfig {
                uri: target_uri,
                credentials: creds,
                transport: match device.transport {
                    StreamTransport::Auto => settings.default_transport,
                    other => other,
                },
                hw_backend: settings.hw_decoder,
                adaptive_jitter_ms: settings.adaptive_jitter_ms,
                audio_enabled,
                connection_timeout_ms: settings.connection_timeout_ms,
                max_reconnect_backoff_secs: settings.max_reconnect_backoff_secs,
                instant_replay_secs: 5,
                startup_delay_ms: (slot_index as u64) * 250,
            },
            frame_slot,
        );

        self.live_slots.insert(
            slot_index,
            LiveSlotHandle {
                stream,
                device_id: device.id,
                channel_id,
                stream_kind: profile.kind,
                active_recording_id: None,
                active_recording_started: None,
            },
        );
    }

    pub fn stop_live_slot(&mut self, slot_index: usize) {
        self.live_slots.remove(&slot_index);
    }

    /// Force active streams belonging to `device_id` to restart (e.g., after credential or URI update).
    pub fn restart_device_streams(&mut self, device_id: Uuid) {
        let slots: Vec<usize> = self
            .live_slots
            .iter()
            .filter(|(_, h)| h.device_id == device_id)
            .map(|(idx, _)| *idx)
            .collect();
        for idx in slots {
            self.live_slots.remove(&idx);
        }
    }

    pub fn start_instant_preview(
        &mut self,
        device: &Device,
        channel_id: Uuid,
        settings: &AppSettings,
    ) {
        if let Some((cur_ch, _)) = &self.preview_stream
            && *cur_ch == channel_id
        {
            return;
        }
        let Some(ch) = device.channels.iter().find(|c| c.id == channel_id) else {
            return;
        };
        let Some(prof) = ch.select_profile(StreamKind::Sub) else {
            return;
        };
        let frame_slot = FrameSlot::new();
        if let Some(cb) = self.make_video_repaint_callback() {
            frame_slot.set_repaint_callback(cb);
        }
        let creds = if device.has_saved_credentials {
            self.load_credentials_sync(device.id)
        } else {
            None
        };
        let stream = MediaStream::start(
            StreamConfig {
                uri: prof.rtsp_uri.clone(),
                credentials: creds,
                transport: device.transport,
                hw_backend: settings.hw_decoder,
                adaptive_jitter_ms: settings.adaptive_jitter_ms,
                audio_enabled: false,
                connection_timeout_ms: settings.connection_timeout_ms,
                max_reconnect_backoff_secs: settings.max_reconnect_backoff_secs,
                instant_replay_secs: 5,
                startup_delay_ms: 0,
            },
            frame_slot,
        );
        self.preview_stream = Some((channel_id, stream));
    }

    pub fn stop_instant_preview(&mut self) {
        self.preview_stream = None;
    }

    pub fn toggle_slot_recording(&mut self, slot_index: usize, recordings_dir: &str) {
        let Some(handle) = self.live_slots.get_mut(&slot_index) else {
            return;
        };
        let stats = handle.stream.stats();
        if stats.recording_active {
            handle.stream.stop_recording();
            if let (Some(rec_id), Some(started), Some(path)) = (
                handle.active_recording_id.take(),
                handle.active_recording_started.take(),
                stats.recording_path,
            ) {
                let size_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                let _ = self.repo.record_local_segment(&RecordingSegment {
                    id: rec_id,
                    device_id: handle.device_id,
                    channel_id: handle.channel_id,
                    source: RecordingSource::Local,
                    start_time: started,
                    end_time: Utc::now(),
                    file_path: Some(path.to_string_lossy().to_string()),
                    remote_uri: None,
                    codec: if stats.codec.is_empty() {
                        "H.264".into()
                    } else {
                        stats.codec
                    },
                    size_bytes,
                    has_motion: false,
                });
            }
        } else {
            let now = Utc::now();
            let filename = format!(
                "rec_{}_{}.mp4",
                handle
                    .channel_id
                    .to_string()
                    .chars()
                    .take(8)
                    .collect::<String>(),
                now.format("%Y%m%d_%H%M%S")
            );
            let path = PathBuf::from(recordings_dir).join(filename);
            handle.active_recording_id = Some(Uuid::new_v4());
            handle.active_recording_started = Some(now);
            handle.stream.start_recording(path);
        }
        self.wake_ui();
    }

    pub fn spawn_load_remote_config(&self, device: Device, timeout_ms: u64) {
        let tx = self.tx.clone();
        let store = Arc::clone(&self.creds_store);
        let ctx = self.egui_ctx.clone();
        self.runtime.spawn(async move {
            let creds = if device.has_saved_credentials {
                store.load_credentials(device.id).await.ok().flatten()
            } else {
                None
            };
            let Some(xaddr) = device.onvif_xaddr.as_deref() else {
                let _ = tx.send(BackendEvent::StatusToast {
                    is_error: true,
                    message: "Device has no ONVIF management endpoint".into(),
                });
                return;
            };
            match OnvifClient::new(timeout_ms, device.verify_tls) {
                Ok(client) => match client.get_services(xaddr, creds.as_ref()).await {
                    Ok((endpoints, _)) => {
                        match client.fetch_remote_config(&endpoints, creds.as_ref()).await {
                            Ok(config) => {
                                let _ = tx.send(BackendEvent::RemoteConfigLoaded {
                                    device_id: device.id,
                                    config,
                                });
                            }
                            Err(e) => {
                                let _ = tx.send(BackendEvent::StatusToast {
                                    is_error: true,
                                    message: format!("Failed to fetch config: {e}"),
                                });
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendEvent::StatusToast {
                            is_error: true,
                            message: format!("ONVIF services unavailable: {e}"),
                        });
                    }
                },
                Err(e) => {
                    let _ = tx.send(BackendEvent::StatusToast {
                        is_error: true,
                        message: e.to_string(),
                    });
                }
            }
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
    }

    pub fn spawn_apply_remote_config(
        &self,
        device: Device,
        cfg: RemoteDeviceConfig,
        timeout_ms: u64,
    ) {
        let tx = self.tx.clone();
        let store = Arc::clone(&self.creds_store);
        let ctx = self.egui_ctx.clone();
        self.runtime.spawn(async move {
            let creds = if device.has_saved_credentials {
                store.load_credentials(device.id).await.ok().flatten()
            } else {
                None
            };
            let Some(xaddr) = device.onvif_xaddr.as_deref() else {
                let _ = tx.send(BackendEvent::StatusToast {
                    is_error: true,
                    message: "No ONVIF endpoint configured".into(),
                });
                return;
            };
            let Ok(client) = OnvifClient::new(timeout_ms, device.verify_tls) else {
                return;
            };
            let Ok((endpoints, _)) = client.get_services(xaddr, creds.as_ref()).await else {
                let _ = tx.send(BackendEvent::StatusToast {
                    is_error: true,
                    message: "Failed to connect to ONVIF device".into(),
                });
                return;
            };

            if let (Some(img_xaddr), Some(b), Some(c), Some(s)) = (
                endpoints.imaging_xaddr.as_deref(),
                cfg.brightness,
                cfg.contrast,
                cfg.saturation,
            ) && let Err(e) = client
                .set_imaging_settings(img_xaddr, "VideoSource_1", b, c, s, creds.as_ref())
                .await
            {
                let _ = tx.send(BackendEvent::StatusToast {
                    is_error: true,
                    message: format!("Imaging update failed: {e}"),
                });
                return;
            }
            if let Some(ref ntp) = cfg.ntp_server
                && !ntp.trim().is_empty()
                && let Err(e) = client.set_ntp(xaddr, ntp.trim(), creds.as_ref()).await
            {
                let _ = tx.send(BackendEvent::StatusToast {
                    is_error: true,
                    message: format!("NTP update failed: {e}"),
                });
                return;
            }
            let _ = tx.send(BackendEvent::RemoteConfigApplied(format!(
                "Applied configuration to '{}'",
                device.name
            )));
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
    }

    pub fn spawn_reboot_device(&self, device: Device, timeout_ms: u64) {
        let tx = self.tx.clone();
        let store = Arc::clone(&self.creds_store);
        let ctx = self.egui_ctx.clone();
        self.runtime.spawn(async move {
            let creds = if device.has_saved_credentials {
                store.load_credentials(device.id).await.ok().flatten()
            } else {
                None
            };
            let res = if let Some(xaddr) = device.onvif_xaddr.as_deref() {
                match OnvifClient::new(timeout_ms, device.verify_tls) {
                    Ok(c) => c.system_reboot(xaddr, creds.as_ref()).await,
                    Err(e) => Err(e),
                }
            } else {
                match VendorClient::new(timeout_ms, device.verify_tls) {
                    Ok(vc) => vc
                        .reboot_device(&device, creds.as_ref())
                        .await
                        .map(|()| "Reboot initiated".to_string()),
                    Err(e) => Err(e),
                }
            };
            match res {
                Ok(msg) => {
                    let _ = tx.send(BackendEvent::RebootResult(format!(
                        "{}: {msg}",
                        device.name
                    )));
                }
                Err(e) => {
                    let _ = tx.send(BackendEvent::StatusToast {
                        is_error: true,
                        message: format!("Reboot failed: {e}"),
                    });
                }
            }
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
    }

    pub fn get_live_status(&self, slot_index: usize) -> Option<(StreamStatus, StreamStats)> {
        self.live_slots
            .get(&slot_index)
            .map(|h| (h.stream.status(), h.stream.stats()))
    }

    pub fn apply_hw_backend(&self, backend: HardwareDecoderBackend) {
        configure_decoder_ranks(backend);
    }
}
