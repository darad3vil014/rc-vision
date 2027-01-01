use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Supported camera, DVR, NVR, and encoder vendor families.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum VendorKind {
    #[default]
    GenericOnvif,
    GenericRtsp,
    Hikvision,
    HiLook,
    Dahua,
    CpPlus,
    Uniview,
    Axis,
    Reolink,
    Bosch,
}

impl VendorKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::GenericOnvif => "Generic ONVIF",
            Self::GenericRtsp => "Generic RTSP",
            Self::Hikvision => "Hikvision",
            Self::HiLook => "HiLook",
            Self::Dahua => "Dahua",
            Self::CpPlus => "CP Plus",
            Self::Uniview => "Uniview",
            Self::Axis => "Axis",
            Self::Reolink => "Reolink",
            Self::Bosch => "Bosch",
        }
    }

    pub fn all() -> &'static [VendorKind] {
        &[
            Self::GenericOnvif,
            Self::GenericRtsp,
            Self::Hikvision,
            Self::HiLook,
            Self::Dahua,
            Self::CpPlus,
            Self::Uniview,
            Self::Axis,
            Self::Reolink,
            Self::Bosch,
        ]
    }

    /// Infer vendor from ONVIF manufacturer/model/scopes strings.
    pub fn infer_from_text(text: &str) -> Self {
        let lower = text.to_ascii_lowercase();
        if lower.contains("hikvision") || lower.contains("ds-") {
            Self::Hikvision
        } else if lower.contains("hilook") || lower.contains("ipc-") && lower.contains("hl") {
            Self::HiLook
        } else if lower.contains("dahua") || lower.contains("dh-") {
            Self::Dahua
        } else if lower.contains("cp plus") || lower.contains("cpplus") || lower.contains("cp-") {
            Self::CpPlus
        } else if lower.contains("uniview") || lower.contains("unv") {
            Self::Uniview
        } else if lower.contains("axis") {
            Self::Axis
        } else if lower.contains("reolink") {
            Self::Reolink
        } else if lower.contains("bosch") {
            Self::Bosch
        } else {
            Self::GenericOnvif
        }
    }
}

/// Surveillance hardware classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DeviceKind {
    #[default]
    IpCamera,
    Nvr,
    Dvr,
    VideoEncoder,
}

impl DeviceKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::IpCamera => "IP Camera",
            Self::Nvr => "NVR",
            Self::Dvr => "DVR",
            Self::VideoEncoder => "Video Encoder",
        }
    }
}

/// RTSP transport preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum StreamTransport {
    #[default]
    Auto,
    Tcp,
    Udp,
}

impl StreamTransport {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Tcp => "RTSP over TCP",
            Self::Udp => "RTSP over UDP",
        }
    }
}

/// Stream quality tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum StreamKind {
    #[default]
    Main,
    Sub,
    Third,
}

impl StreamKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Main => "Main Stream",
            Self::Sub => "Sub Stream",
            Self::Third => "Third Stream",
        }
    }
}

/// Video codec identifier.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum VideoCodec {
    #[default]
    H264,
    H265,
    Mjpeg,
    Mpeg4,
    Other(String),
}

impl VideoCodec {
    pub fn from_encoding_str(s: &str) -> Self {
        let lower = s.trim().to_ascii_lowercase();
        if lower.contains("265") || lower.contains("hevc") {
            Self::H265
        } else if lower.contains("264") || lower.contains("avc") {
            Self::H264
        } else if lower.contains("mjpeg") || lower.contains("jpeg") {
            Self::Mjpeg
        } else if lower.contains("mpeg4") || lower.contains("mp4v") {
            Self::Mpeg4
        } else if lower.is_empty() {
            Self::H264
        } else {
            Self::Other(s.trim().to_string())
        }
    }

    pub fn display_name(&self) -> &str {
        match self {
            Self::H264 => "H.264",
            Self::H265 => "H.265 / HEVC",
            Self::Mjpeg => "MJPEG",
            Self::Mpeg4 => "MPEG-4",
            Self::Other(s) => s.as_str(),
        }
    }
}

/// Explicit capabilities discovered on a device so unsupported UI controls are hidden or disabled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DeviceCapabilities {
    pub supports_onvif: bool,
    pub supports_profile_g: bool,
    pub supports_remote_playback: bool,
    pub supports_ptz: bool,
    pub supports_audio_in: bool,
    pub supports_two_way_audio: bool,
    pub supports_imaging: bool,
    pub supports_network_config: bool,
    pub supports_encoder_config: bool,
    pub supports_motion_config: bool,
    pub supports_recording_config: bool,
    pub supports_ntp: bool,
    pub supports_storage_info: bool,
    pub supports_reboot: bool,
    pub vendor_api_available: bool,
    pub remote_playback_note: Option<String>,
}

/// A single media profile (e.g. Main Stream 4K H.265 or Sub Stream 640x480 H.264).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamProfile {
    pub id: Uuid,
    pub token: String,
    pub name: String,
    pub kind: StreamKind,
    pub rtsp_uri: String,
    pub codec: VideoCodec,
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub bitrate_kbps: u32,
    pub audio_enabled: bool,
}

impl StreamProfile {
    pub fn resolution_label(&self) -> String {
        if self.width > 0 && self.height > 0 {
            format!("{}x{}", self.width, self.height)
        } else {
            "Auto".to_string()
        }
    }
}

/// A logical camera channel on an IP camera (1 channel) or DVR/NVR (N channels).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    pub id: Uuid,
    pub device_id: Uuid,
    pub channel_number: u32,
    pub name: String,
    pub enabled: bool,
    pub profiles: Vec<StreamProfile>,
}

impl Channel {
    pub fn select_profile(&self, preferred: StreamKind) -> Option<&StreamProfile> {
        self.profiles
            .iter()
            .find(|p| p.kind == preferred)
            .or_else(|| match preferred {
                StreamKind::Sub => self.profiles.iter().find(|p| p.kind == StreamKind::Main),
                StreamKind::Main => self.profiles.iter().find(|p| p.kind == StreamKind::Sub),
                StreamKind::Third => self
                    .profiles
                    .iter()
                    .find(|p| p.kind == StreamKind::Sub)
                    .or_else(|| self.profiles.iter().find(|p| p.kind == StreamKind::Main)),
            })
            .or_else(|| self.profiles.first())
    }

    pub fn highest_quality_profile(&self) -> Option<&StreamProfile> {
        self.profiles
            .iter()
            .max_by_key(|p| (u64::from(p.width) * u64::from(p.height), p.bitrate_kbps))
    }
}

/// Managed surveillance device (IP Camera, NVR, DVR, or Encoder).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub id: Uuid,
    pub name: String,
    pub host: String,
    pub http_port: u16,
    pub rtsp_port: u16,
    pub use_https: bool,
    pub verify_tls: bool,
    pub vendor: VendorKind,
    pub kind: DeviceKind,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub firmware_version: Option<String>,
    pub serial_number: Option<String>,
    pub mac_address: Option<String>,
    pub onvif_xaddr: Option<String>,
    pub transport: StreamTransport,
    pub building: Option<String>,
    pub location: Option<String>,
    pub department: Option<String>,
    pub capabilities: DeviceCapabilities,
    pub channels: Vec<Channel>,
    pub has_saved_credentials: bool,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Device {
    pub fn base_http_url(&self) -> String {
        let scheme = if self.use_https { "https" } else { "http" };
        format!("{scheme}://{}:{}", self.host, self.http_port)
    }

    pub fn supports_remote_recordings(&self) -> bool {
        self.capabilities.supports_remote_playback
            || self.capabilities.supports_profile_g
            || (self.capabilities.vendor_api_available
                && !matches!(self.vendor, VendorKind::GenericRtsp))
    }
}

/// Discovery source mechanism.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DiscoveryMethod {
    WsDiscovery,
    Mdns,
    SubnetScan,
    Manual,
}

impl DiscoveryMethod {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::WsDiscovery => "ONVIF WS-Discovery",
            Self::Mdns => "mDNS",
            Self::SubnetScan => "Subnet Probe",
            Self::Manual => "Manual",
        }
    }
}

/// Candidate device found on the network before/during onboarding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredDevice {
    pub host: String,
    pub http_port: u16,
    pub rtsp_port: u16,
    pub vendor: VendorKind,
    pub kind: DeviceKind,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub name: Option<String>,
    pub onvif_xaddr: Option<String>,
    pub rtsp_urls: Vec<String>,
    pub mac_address: Option<String>,
    pub discovery_method: DiscoveryMethod,
    pub requires_auth: bool,
    pub discovered_at: DateTime<Utc>,
}

/// Editable remote device configuration fetched from a live device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RemoteDeviceConfig {
    pub device_name: String,
    pub manufacturer: String,
    pub model: String,
    pub firmware: String,
    pub serial: String,
    pub dhcp_enabled: Option<bool>,
    pub ip_address: Option<String>,
    pub prefix_length: Option<u8>,
    pub gateway: Option<String>,
    pub dns_primary: Option<String>,
    pub dns_secondary: Option<String>,
    pub ntp_enabled: Option<bool>,
    pub ntp_server: Option<String>,
    pub device_time_utc: Option<DateTime<Utc>>,
    pub brightness: Option<f32>,
    pub contrast: Option<f32>,
    pub saturation: Option<f32>,
    pub motion_detection_enabled: Option<bool>,
    pub motion_sensitivity: Option<u8>,
    pub recording_enabled: Option<bool>,
    pub main_width: Option<u32>,
    pub main_height: Option<u32>,
    pub main_fps: Option<f32>,
    pub main_bitrate_kbps: Option<u32>,
    pub main_codec: Option<VideoCodec>,
    pub sub_width: Option<u32>,
    pub sub_height: Option<u32>,
    pub sub_fps: Option<f32>,
    pub sub_bitrate_kbps: Option<u32>,
    pub sub_codec: Option<VideoCodec>,
}
