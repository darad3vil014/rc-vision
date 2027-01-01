use chrono::{DateTime, Utc};
use rc_vision_core::{CameraGroup, Device, LayoutConfig, RcError, RcResult};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Portable JSON export format for sharing or backing up RC Vision topologies.
/// Credentials are NEVER included in exported configurations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceExportBundle {
    pub schema_version: u32,
    pub exported_at: DateTime<Utc>,
    pub devices: Vec<Device>,
    pub groups: Vec<CameraGroup>,
    pub favorite_channel_ids: Vec<Uuid>,
    pub layouts: Vec<LayoutConfig>,
}

impl DeviceExportBundle {
    pub fn new(
        mut devices: Vec<Device>,
        groups: Vec<CameraGroup>,
        favorite_channel_ids: Vec<Uuid>,
        layouts: Vec<LayoutConfig>,
    ) -> Self {
        // Strip credential flags and any embedded userinfo from RTSP URIs before export.
        for dev in &mut devices {
            dev.has_saved_credentials = false;
            for ch in &mut dev.channels {
                for prof in &mut ch.profiles {
                    prof.rtsp_uri = strip_uri_credentials(&prof.rtsp_uri);
                }
            }
        }
        Self {
            schema_version: 1,
            exported_at: Utc::now(),
            devices,
            groups,
            favorite_channel_ids,
            layouts,
        }
    }

    pub fn to_pretty_json(&self) -> RcResult<String> {
        serde_json::to_string_pretty(self)
            .map_err(|e| RcError::Storage(format!("export serialization error: {e}")))
    }

    pub fn from_json(raw: &str) -> RcResult<Self> {
        let mut bundle: Self = serde_json::from_str(raw)
            .map_err(|e| RcError::Storage(format!("invalid import bundle JSON: {e}")))?;
        for dev in &mut bundle.devices {
            dev.has_saved_credentials = false;
        }
        Ok(bundle)
    }
}

fn strip_uri_credentials(uri: &str) -> String {
    if let Ok(mut parsed) = url::Url::parse(uri)
        && (!parsed.username().is_empty() || parsed.password().is_some())
    {
        let _ = parsed.set_username("");
        let _ = parsed.set_password(None);
        return parsed.to_string();
    }
    uri.to_string()
}
