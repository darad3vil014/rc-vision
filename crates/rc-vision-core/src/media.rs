use crate::device::StreamTransport;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Hardware decoding preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HardwareDecoderBackend {
    #[default]
    Auto,
    VaApi,
    Nvdec,
    Software,
}

impl HardwareDecoderBackend {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Auto => "Auto (VA-API / NVDEC -> Software)",
            Self::VaApi => "VA-API (Intel / AMD)",
            Self::Nvdec => "NVIDIA NVDEC",
            Self::Software => "Software (CPU)",
        }
    }
}

/// UI theme preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    System,
    Dark,
    Light,
}

impl ThemeMode {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }
}

/// Snapshot image format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SnapshotFormat {
    #[default]
    Png,
    Jpeg,
}

/// Origin of a recorded segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
pub enum RecordingSource {
    Local,
    InstantReplay,
    RemoteOnvifProfileG,
    RemoteVendorApi,
}

/// Motion/analytics/alarm marker along a timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MotionEvent {
    pub id: Uuid,
    pub device_id: Uuid,
    pub channel_id: Uuid,
    pub timestamp: DateTime<Utc>,
    pub duration_secs: u32,
    pub label: String,
}

/// Indexed recording clip (local file or remote recorder segment).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordingSegment {
    pub id: Uuid,
    pub device_id: Uuid,
    pub channel_id: Uuid,
    pub source: RecordingSource,
    pub start_time: DateTime<Utc>,
    pub end_time: DateTime<Utc>,
    pub file_path: Option<String>,
    pub remote_uri: Option<String>,
    pub codec: String,
    pub size_bytes: u64,
    pub has_motion: bool,
}

/// Storage drive health reported by an NVR/DVR or camera SD card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiskHealth {
    pub slot_name: String,
    pub status: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub temperature_c: Option<f32>,
    pub smart_ok: Option<bool>,
}

impl DiskHealth {
    pub fn available_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.used_bytes)
    }
}

/// Live connection & stream telemetry for one device/channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HealthSnapshot {
    pub device_id: Uuid,
    pub channel_id: Option<Uuid>,
    pub online: bool,
    pub stream_connected: bool,
    pub video_signal_loss: bool,
    pub recording_active: bool,
    pub last_connected_at: Option<DateTime<Utc>>,
    pub resolution: Option<String>,
    pub fps: Option<f32>,
    pub bitrate_kbps: Option<u32>,
    pub latency_ms: Option<u32>,
    pub packet_loss_pct: Option<f32>,
    pub temperature_c: Option<f32>,
    pub decoder_backend: Option<String>,
    pub disks: Vec<DiskHealth>,
    pub last_error: Option<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AlertSeverity {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthAlert {
    pub id: Uuid,
    pub device_id: Uuid,
    pub device_name: String,
    pub severity: AlertSeverity,
    pub message: String,
    pub created_at: DateTime<Utc>,
}

/// Global application settings persisted via Serde/SQLite.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    pub theme: ThemeMode,
    pub hw_decoder: HardwareDecoderBackend,
    pub default_transport: StreamTransport,
    pub auto_upgrade_main_on_maximize: bool,
    pub adaptive_jitter_ms: u32,
    pub instant_replay_buffer_secs: u32,
    pub connection_timeout_ms: u64,
    pub max_reconnect_backoff_secs: u64,
    pub discovery_rate_limit_pps: u32,
    pub local_recording_dir: String,
    pub snapshot_dir: String,
    pub desktop_notifications_enabled: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            hw_decoder: HardwareDecoderBackend::Auto,
            default_transport: StreamTransport::Auto,
            auto_upgrade_main_on_maximize: true,
            adaptive_jitter_ms: 120,
            instant_replay_buffer_secs: 30,
            connection_timeout_ms: 4_000,
            max_reconnect_backoff_secs: 30,
            discovery_rate_limit_pps: 120,
            local_recording_dir: String::new(),
            snapshot_dir: String::new(),
            desktop_notifications_enabled: true,
        }
    }
}
