use rc_vision_core::{
    AppSettings, CameraGroup, Device, DiscoveredDevice, LayoutConfig, RemoteDeviceConfig,
    StreamTransport, ThemeMode, VendorKind,
};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivePage {
    LiveView,
    Devices,
    Settings,
}

impl ActivePage {
    pub fn from_str_or_default(s: &str) -> Self {
        match s {
            "Devices" => Self::Devices,
            "Settings" => Self::Settings,
            _ => Self::LiveView,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::LiveView => "LiveView",
            Self::Devices => "Devices",
            Self::Settings => "Settings",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DragCameraPayload {
    pub device_id: Uuid,
    pub channel_id: Uuid,
    pub source_slot: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct DiscoveryModalState {
    pub open: bool,
    pub scanning: bool,
    pub use_ws_discovery: bool,
    pub use_mdns: bool,
    pub use_subnet_scan: bool,
    pub custom_cidr: String,
    pub discovered: Vec<DiscoveredDevice>,
    pub manual_target: String,
    pub manual_name: String,
    pub manual_vendor: VendorKind,
    pub manual_http_port: String,
    pub manual_rtsp_port: String,
    pub manual_verify_tls: bool,
    pub manual_transport: StreamTransport,
}

impl Default for DiscoveryModalState {
    fn default() -> Self {
        Self {
            open: false,
            scanning: false,
            use_ws_discovery: true,
            use_mdns: true,
            use_subnet_scan: false,
            custom_cidr: String::new(),
            discovered: Vec::new(),
            manual_target: String::new(),
            manual_name: String::new(),
            manual_vendor: VendorKind::GenericOnvif,
            manual_http_port: String::new(),
            manual_rtsp_port: String::new(),
            manual_verify_tls: false,
            manual_transport: StreamTransport::Auto,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AuthPromptState {
    pub open: bool,
    pub target: String,
    pub display_name: Option<String>,
    pub vendor_hint: Option<VendorKind>,
    pub http_port: Option<u16>,
    pub rtsp_port: Option<u16>,
    pub verify_tls: bool,
    pub transport: StreamTransport,
    pub username: String,
    pub password: String,
    pub save_credentials: bool,
    pub error_message: Option<String>,
}

impl Default for AuthPromptState {
    fn default() -> Self {
        Self {
            open: false,
            target: String::new(),
            display_name: None,
            vendor_hint: None,
            http_port: None,
            rtsp_port: None,
            verify_tls: true,
            transport: StreamTransport::Auto,
            username: "admin".into(),
            password: String::new(),
            save_credentials: true,
            error_message: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ToastMessage {
    pub is_error: bool,
    pub text: String,
    pub expires_at: std::time::Instant,
}

pub struct UiState {
    pub page: ActivePage,
    pub sidebar_collapsed: bool,
    pub favorites_only: bool,
    pub selected_group_id: Option<Uuid>,
    pub system_theme: ThemeMode,
    pub is_dark: bool,
    pub is_fullscreen: bool,

    pub devices: Vec<Device>,
    pub groups: Vec<CameraGroup>,
    pub favorites: Vec<Uuid>,
    pub saved_layouts: Vec<LayoutConfig>,
    pub active_layout: LayoutConfig,
    pub maximized_slot: Option<usize>,
    pub selected_slot: usize,
    pub custom_rows: u8,
    pub custom_cols: u8,
    pub new_layout_name: String,

    pub hover_preview_channel: Option<(Uuid, Uuid, String)>,

    pub settings: AppSettings,
    pub discovery: DiscoveryModalState,
    pub auth_prompt: AuthPromptState,

    // Devices / Remote Config state
    pub selected_device_id: Option<Uuid>,
    pub editing_creds: Option<(Uuid, String, String)>,
    pub remote_config: Option<(Uuid, RemoteDeviceConfig)>,
    pub confirm_reboot_device: Option<Uuid>,
    pub rename_channel_id: Option<Uuid>,
    pub rename_channel_buf: String,
    pub new_group_name: String,
    pub new_group_building: String,
    pub new_group_location: String,
    pub new_group_department: String,

    pub toasts: Vec<ToastMessage>,
}

impl UiState {
    pub fn find_device(&self, id: Uuid) -> Option<&Device> {
        self.devices.iter().find(|d| d.id == id)
    }

    pub fn push_toast(&mut self, is_error: bool, text: impl Into<String>) {
        self.toasts.push(ToastMessage {
            is_error,
            text: text.into(),
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(5),
        });
    }

    pub fn selected_device_channel_label(&self, device_id: Uuid, channel_id: Uuid) -> String {
        if let Some(d) = self.find_device(device_id) {
            if let Some(ch) = d.channels.iter().find(|c| c.id == channel_id) {
                if d.channels.len() > 1 {
                    return format!("{} · {}", d.name, ch.name);
                }
                return ch.name.clone();
            }
            return d.name.clone();
        }
        "Unknown Camera".into()
    }
}
