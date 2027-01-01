use crate::http_auth::send_authenticated;
use chrono::{DateTime, Utc};
use quick_xml::{Reader, XmlVersion, events::Event};
use rc_vision_core::{
    Channel, Device, DeviceCapabilities, DeviceCredentials, DeviceKind, DiskHealth, RcError,
    RcResult, RecordingSegment, RecordingSource, StreamKind, StreamProfile, VendorKind, VideoCodec,
};
use reqwest::{Client, Method};
use serde_json::json;
use std::time::Duration;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct VendorProbeResult {
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub firmware: Option<String>,
    pub serial: Option<String>,
    pub kind: DeviceKind,
    pub capabilities: DeviceCapabilities,
    pub channels: Vec<Channel>,
}

/// Unified vendor API client covering Hikvision/HiLook ISAPI, Dahua/CP Plus CGI,
/// Uniview LAPI, Axis VAPIX, Reolink JSON API, and Bosch RCP+.
#[derive(Clone)]
pub struct VendorClient {
    http: Client,
}

impl VendorClient {
    pub fn new(timeout_ms: u64, verify_tls: bool) -> RcResult<Self> {
        let http = Client::builder()
            .timeout(Duration::from_millis(timeout_ms.max(500)))
            .danger_accept_invalid_certs(!verify_tls)
            .build()
            .map_err(|e| RcError::Network(format!("failed to create vendor HTTP client: {e}")))?;
        Ok(Self { http })
    }

    pub async fn probe_device(
        &self,
        device: &Device,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<VendorProbeResult> {
        match device.vendor {
            VendorKind::Hikvision | VendorKind::HiLook => {
                self.probe_hikvision_isapi(device, creds).await
            }
            VendorKind::Dahua | VendorKind::CpPlus => self.probe_dahua_cgi(device, creds).await,
            VendorKind::Uniview => self.probe_uniview_lapi(device, creds).await,
            VendorKind::Axis => self.probe_axis_vapix(device, creds).await,
            VendorKind::Reolink => self.probe_reolink_api(device, creds).await,
            VendorKind::Bosch => self.probe_bosch_rcp(device, creds).await,
            VendorKind::GenericOnvif | VendorKind::GenericRtsp => Ok(VendorProbeResult {
                manufacturer: device.manufacturer.clone(),
                model: device.model.clone(),
                firmware: device.firmware_version.clone(),
                serial: device.serial_number.clone(),
                kind: device.kind,
                capabilities: default_capabilities_for_vendor(device.vendor),
                channels: device.channels.clone(),
            }),
        }
    }

    pub async fn fetch_storage_health(
        &self,
        device: &Device,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<Vec<DiskHealth>> {
        let base = device.base_http_url();
        match device.vendor {
            VendorKind::Hikvision | VendorKind::HiLook => {
                let url = format!("{base}/ISAPI/ContentMgmt/Storage/hdd");
                let resp =
                    send_authenticated(&self.http, Method::GET, &url, None, None, creds).await?;
                if !resp.status().is_success() {
                    return Ok(Vec::new());
                }
                let xml = resp.text().await.unwrap_or_default();
                Ok(parse_hikvision_hdd_xml(&xml))
            }
            VendorKind::Dahua | VendorKind::CpPlus => {
                let url = format!("{base}/cgi-bin/storageDevice.cgi?action=getDeviceAllInfo");
                let resp =
                    send_authenticated(&self.http, Method::GET, &url, None, None, creds).await?;
                if !resp.status().is_success() {
                    return Ok(Vec::new());
                }
                let text = resp.text().await.unwrap_or_default();
                Ok(parse_dahua_storage_kv(&text))
            }
            VendorKind::Reolink => {
                let url = format!("{base}/cgi-bin/api.cgi?cmd=GetHddInfo");
                let body = reolink_cmd_body("GetHddInfo", serde_json::Map::new(), creds);
                let resp = send_authenticated(
                    &self.http,
                    Method::POST,
                    &url,
                    Some(body),
                    Some("application/json"),
                    creds,
                )
                .await?;
                if !resp.status().is_success() {
                    return Ok(Vec::new());
                }
                let json: serde_json::Value = resp.json().await.unwrap_or_default();
                Ok(parse_reolink_hdd(&json))
            }
            _ => Ok(Vec::new()),
        }
    }

    pub async fn search_remote_recordings(
        &self,
        device: &Device,
        channel_number: u32,
        channel_id: Uuid,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<Vec<RecordingSegment>> {
        let base = device.base_http_url();
        match device.vendor {
            VendorKind::Hikvision | VendorKind::HiLook => {
                let track_id = channel_number * 100 + 1;
                let url = format!("{base}/ISAPI/ContentMgmt/search");
                let search_id = Uuid::new_v4();
                let body = format!(
                    r#"<?xml version="1.0" encoding="utf-8"?><CMSearchDescription><searchID>{search_id}</searchID><trackIDList><trackID>{track_id}</trackID></trackIDList><timeSpanList><timeSpan><startTime>{}</startTime><endTime>{}</endTime></timeSpan></timeSpanList><maxResults>100</maxResults><searchResultPostion>0</searchResultPostion></CMSearchDescription>"#,
                    start.format("%Y-%m-%dT%H:%M:%SZ"),
                    end.format("%Y-%m-%dT%H:%M:%SZ")
                );
                let resp = send_authenticated(
                    &self.http,
                    Method::POST,
                    &url,
                    Some(body),
                    Some("application/xml"),
                    creds,
                )
                .await?;
                if !resp.status().is_success() {
                    return Ok(Vec::new());
                }
                let xml = resp.text().await.unwrap_or_default();
                Ok(parse_hikvision_search_xml(&xml, device.id, channel_id))
            }
            VendorKind::Reolink => {
                let url = format!("{base}/cgi-bin/api.cgi?cmd=Search");
                let mut param = serde_json::Map::new();
                param.insert(
                    "Search".into(),
                    json!({
                        "channel": channel_number.saturating_sub(1),
                        "onlyStatus": 0,
                        "streamType": "main",
                        "StartTime": reolink_time_obj(start),
                        "EndTime": reolink_time_obj(end),
                    }),
                );
                let body = reolink_cmd_body("Search", param, creds);
                let resp = send_authenticated(
                    &self.http,
                    Method::POST,
                    &url,
                    Some(body),
                    Some("application/json"),
                    creds,
                )
                .await?;
                if !resp.status().is_success() {
                    return Ok(Vec::new());
                }
                let val: serde_json::Value = resp.json().await.unwrap_or_default();
                Ok(parse_reolink_search(&val, device, channel_id, start, end))
            }
            _ => Ok(Vec::new()),
        }
    }

    pub async fn reboot_device(
        &self,
        device: &Device,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<()> {
        let base = device.base_http_url();
        let (method, url) = match device.vendor {
            VendorKind::Hikvision | VendorKind::HiLook => {
                (Method::PUT, format!("{base}/ISAPI/System/reboot"))
            }
            VendorKind::Dahua | VendorKind::CpPlus => (
                Method::GET,
                format!("{base}/cgi-bin/magicBox.cgi?action=reboot"),
            ),
            VendorKind::Uniview => (Method::PUT, format!("{base}/LAPI/V1.0/System/Reboot")),
            VendorKind::Axis => (Method::GET, format!("{base}/axis-cgi/restart.cgi")),
            VendorKind::Reolink => (Method::POST, format!("{base}/cgi-bin/api.cgi?cmd=Reboot")),
            _ => {
                return Err(RcError::Unsupported(
                    "Vendor reboot API not applicable for this device".into(),
                ));
            }
        };
        let resp = send_authenticated(&self.http, method, &url, None, None, creds).await?;
        if !resp.status().is_success() {
            return Err(RcError::Network(format!(
                "reboot failed with HTTP {}",
                resp.status()
            )));
        }
        Ok(())
    }

    async fn probe_hikvision_isapi(
        &self,
        device: &Device,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<VendorProbeResult> {
        let base = device.base_http_url();
        let info_url = format!("{base}/ISAPI/System/deviceInfo");
        let resp =
            send_authenticated(&self.http, Method::GET, &info_url, None, None, creds).await?;
        let xml = resp.text().await.unwrap_or_default();
        let model = extract_xml_tag(&xml, "model");
        let firmware = extract_xml_tag(&xml, "firmwareVersion");
        let serial = extract_xml_tag(&xml, "serialNumber");
        let dev_type = extract_xml_tag(&xml, "deviceType").unwrap_or_default();
        let kind = if dev_type.to_ascii_lowercase().contains("nvr") {
            DeviceKind::Nvr
        } else if dev_type.to_ascii_lowercase().contains("dvr") {
            DeviceKind::Dvr
        } else {
            DeviceKind::IpCamera
        };

        let mut caps = default_capabilities_for_vendor(device.vendor);
        caps.vendor_api_available = true;
        caps.supports_storage_info = true;
        caps.supports_remote_playback = true;
        caps.supports_two_way_audio = true;

        let channels_url = format!("{base}/ISAPI/Streaming/channels");
        let mut channels = Vec::new();
        if let Ok(ch_resp) =
            send_authenticated(&self.http, Method::GET, &channels_url, None, None, creds).await
            && ch_resp.status().is_success()
        {
            let ch_xml = ch_resp.text().await.unwrap_or_default();
            channels = parse_hikvision_channels(&ch_xml, device);
        }

        // Enrich or discover DVR analog channels / NVR proxy channels with real names.
        let mut ch_names: std::collections::BTreeMap<u32, String> =
            std::collections::BTreeMap::new();
        for endpoint in [
            "/ISAPI/System/Video/inputs/channels",
            "/ISAPI/ContentMgmt/InputProxy/channels",
        ] {
            let url = format!("{base}{endpoint}");
            if let Ok(r) =
                send_authenticated(&self.http, Method::GET, &url, None, None, creds).await
                && r.status().is_success()
            {
                let xml = r.text().await.unwrap_or_default();
                for (id, name) in parse_hikvision_input_names(&xml) {
                    ch_names.entry(id).or_insert(name);
                }
            }
        }

        if channels.is_empty() && !ch_names.is_empty() {
            for (ch_num, name) in ch_names {
                let mut ch = build_vendor_default_channel(device, ch_num);
                if !name.is_empty() {
                    ch.name = name;
                }
                channels.push(ch);
            }
        } else {
            for ch in &mut channels {
                if let Some(name) = ch_names.get(&ch.channel_number)
                    && !name.is_empty()
                {
                    ch.name = name.clone();
                }
            }
        }

        if channels.is_empty() {
            channels = vec![build_vendor_default_channel(device, 1)];
        }
        let kind = if channels.len() > 1 && kind == DeviceKind::IpCamera {
            DeviceKind::Dvr
        } else {
            kind
        };

        Ok(VendorProbeResult {
            manufacturer: Some(device.vendor.display_name().to_string()),
            model,
            firmware,
            serial,
            kind,
            capabilities: caps,
            channels,
        })
    }

    async fn probe_dahua_cgi(
        &self,
        device: &Device,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<VendorProbeResult> {
        let base = device.base_http_url();
        let url = format!("{base}/cgi-bin/magicBox.cgi?action=getSystemInfo");
        let resp = send_authenticated(&self.http, Method::GET, &url, None, None, creds).await?;
        let text = resp.text().await.unwrap_or_default();
        let kv = parse_kv_lines(&text);
        let model = kv.get("deviceType").cloned();
        let serial = kv.get("serialNumber").cloned();

        let mut caps = default_capabilities_for_vendor(device.vendor);
        caps.vendor_api_available = true;
        caps.supports_storage_info = true;
        caps.supports_remote_playback = true;

        // Query ChannelTitle (Dahua / CP Plus DVRs/NVRs list table.ChannelTitle[0..N-1].Name=...).
        let mut titles: std::collections::BTreeMap<u32, String> = std::collections::BTreeMap::new();
        let title_url =
            format!("{base}/cgi-bin/configManager.cgi?action=getConfig&name=ChannelTitle");
        if let Ok(tr) =
            send_authenticated(&self.http, Method::GET, &title_url, None, None, creds).await
            && tr.status().is_success()
        {
            let body = tr.text().await.unwrap_or_default();
            titles = parse_dahua_channel_titles(&body);
        }

        // Fallback: query Encode config or VideoColor if ChannelTitle returned nothing.
        if titles.is_empty() {
            let enc_url = format!("{base}/cgi-bin/configManager.cgi?action=getConfig&name=Encode");
            if let Ok(er) =
                send_authenticated(&self.http, Method::GET, &enc_url, None, None, creds).await
                && er.status().is_success()
            {
                let body = er.text().await.unwrap_or_default();
                let count = count_dahua_table_indices(&body, "Encode");
                for i in 1..=count {
                    titles.insert(i, format!("Channel {i}"));
                }
            }
        }

        let channels: Vec<Channel> = if titles.is_empty() {
            vec![build_vendor_default_channel(device, 1)]
        } else {
            titles
                .into_iter()
                .map(|(ch_num, name)| {
                    let mut ch = build_vendor_default_channel(device, ch_num);
                    if !name.is_empty() {
                        ch.name = name;
                    }
                    ch
                })
                .collect()
        };

        let dt_lower = model.as_deref().unwrap_or_default().to_ascii_lowercase();
        let kind = if dt_lower.contains("nvr") {
            DeviceKind::Nvr
        } else if dt_lower.contains("dvr")
            || dt_lower.contains("xvr")
            || dt_lower.contains("hcvr")
            || channels.len() > 1
        {
            DeviceKind::Dvr
        } else {
            device.kind
        };

        Ok(VendorProbeResult {
            manufacturer: Some(device.vendor.display_name().to_string()),
            model,
            firmware: None,
            serial,
            kind,
            capabilities: caps,
            channels,
        })
    }

    async fn probe_uniview_lapi(
        &self,
        device: &Device,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<VendorProbeResult> {
        let base = device.base_http_url();
        let url = format!("{base}/LAPI/V1.0/System/DeviceBasicInfo");
        let resp = send_authenticated(&self.http, Method::GET, &url, None, None, creds).await?;
        let val: serde_json::Value = resp.json().await.unwrap_or_default();
        let data = val.pointer("/Response/Data").unwrap_or(&val);
        let model = data
            .get("DeviceModel")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let serial = data
            .get("SerialNumber")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let firmware = data
            .get("FirmwareVersion")
            .and_then(|v| v.as_str())
            .map(str::to_string);

        let mut caps = default_capabilities_for_vendor(device.vendor);
        caps.vendor_api_available = true;
        caps.supports_storage_info = true;
        caps.supports_remote_playback = true;

        let mut channels = Vec::new();
        let ch_url = format!("{base}/LAPI/V1.0/Channels/System/ChannelDetailInfos");
        if let Ok(ch_resp) =
            send_authenticated(&self.http, Method::GET, &ch_url, None, None, creds).await
            && ch_resp.status().is_success()
        {
            let ch_val: serde_json::Value = ch_resp.json().await.unwrap_or_default();
            if let Some(arr) = ch_val
                .pointer("/Response/Data/DetailInfos")
                .or_else(|| ch_val.pointer("/Response/Data/ChannelInfoList"))
                .and_then(|v| v.as_array())
            {
                for (idx, item) in arr.iter().enumerate() {
                    let ch_num = item
                        .get("ID")
                        .and_then(|v| v.as_u64())
                        .map(|n| n as u32)
                        .unwrap_or((idx + 1) as u32);
                    let mut ch = build_vendor_default_channel(device, ch_num);
                    if let Some(name) = item.get("Name").and_then(|v| v.as_str())
                        && !name.is_empty()
                    {
                        ch.name = name.to_string();
                    }
                    channels.push(ch);
                }
            }
        }
        if channels.is_empty() {
            channels = vec![build_vendor_default_channel(device, 1)];
        }

        let kind = if channels.len() > 1 {
            DeviceKind::Nvr
        } else {
            device.kind
        };

        Ok(VendorProbeResult {
            manufacturer: Some("Uniview".into()),
            model,
            firmware,
            serial,
            kind,
            capabilities: caps,
            channels,
        })
    }

    async fn probe_axis_vapix(
        &self,
        device: &Device,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<VendorProbeResult> {
        let base = device.base_http_url();
        let url = format!("{base}/axis-cgi/param.cgi?action=list&group=Properties.System");
        let resp = send_authenticated(&self.http, Method::GET, &url, None, None, creds).await?;
        let text = resp.text().await.unwrap_or_default();
        let kv = parse_kv_lines(&text);
        let model = kv.get("Properties.System.ProdNbr").cloned();
        let serial = kv.get("Properties.System.SerialNumber").cloned();

        let mut num_sources = 1u32;
        let img_url =
            format!("{base}/axis-cgi/param.cgi?action=list&group=Properties.Image.NbrOfSources");
        if let Ok(ir) =
            send_authenticated(&self.http, Method::GET, &img_url, None, None, creds).await
            && ir.status().is_success()
        {
            let body = ir.text().await.unwrap_or_default();
            let ikv = parse_kv_lines(&body);
            if let Some(n) = ikv
                .get("Properties.Image.NbrOfSources")
                .and_then(|v| v.parse::<u32>().ok())
                && n > 1
            {
                num_sources = n;
            }
        }

        let mut caps = default_capabilities_for_vendor(device.vendor);
        caps.vendor_api_available = true;
        caps.supports_remote_playback = true;
        caps.supports_two_way_audio = true;

        let channels = (1..=num_sources)
            .map(|n| build_vendor_default_channel(device, n))
            .collect();

        Ok(VendorProbeResult {
            manufacturer: Some("Axis".into()),
            model,
            firmware: None,
            serial,
            kind: if num_sources > 1 {
                DeviceKind::VideoEncoder
            } else {
                DeviceKind::IpCamera
            },
            capabilities: caps,
            channels,
        })
    }

    async fn probe_reolink_api(
        &self,
        device: &Device,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<VendorProbeResult> {
        let base = device.base_http_url();
        let url = format!("{base}/cgi-bin/api.cgi?cmd=GetDevInfo");
        let body = reolink_cmd_body("GetDevInfo", serde_json::Map::new(), creds);
        let resp = send_authenticated(
            &self.http,
            Method::POST,
            &url,
            Some(body),
            Some("application/json"),
            creds,
        )
        .await?;
        let val: serde_json::Value = resp.json().await.unwrap_or_default();
        let dev_info = val
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|item| item.pointer("/value/DevInfo"));
        let model = dev_info
            .and_then(|d| d.get("model"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let firmware = dev_info
            .and_then(|d| d.get("firmVer"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let serial = dev_info
            .and_then(|d| d.get("serial"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let ch_num = dev_info
            .and_then(|d| d.get("channelNum"))
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as u32;

        let mut caps = default_capabilities_for_vendor(device.vendor);
        caps.vendor_api_available = true;
        caps.supports_storage_info = true;
        caps.supports_remote_playback = true;

        let channels = (1..=ch_num.max(1))
            .map(|n| build_vendor_default_channel(device, n))
            .collect();

        Ok(VendorProbeResult {
            manufacturer: Some("Reolink".into()),
            model,
            firmware,
            serial,
            kind: if ch_num > 1 {
                DeviceKind::Nvr
            } else {
                DeviceKind::IpCamera
            },
            capabilities: caps,
            channels,
        })
    }

    async fn probe_bosch_rcp(
        &self,
        device: &Device,
        creds: Option<&DeviceCredentials>,
    ) -> RcResult<VendorProbeResult> {
        let base = device.base_http_url();
        let url = format!("{base}/rcp.xml?command=0x09a5&type=P_OCTET&direction=READ");
        let resp = send_authenticated(&self.http, Method::GET, &url, None, None, creds).await?;
        let text = resp.text().await.unwrap_or_default();
        let model = extract_xml_tag(&text, "str");

        let mut caps = default_capabilities_for_vendor(device.vendor);
        caps.vendor_api_available = true;

        Ok(VendorProbeResult {
            manufacturer: Some("Bosch".into()),
            model,
            firmware: None,
            serial: None,
            kind: device.kind,
            capabilities: caps,
            channels: vec![build_vendor_default_channel(device, 1)],
        })
    }
}

/// Baseline vendor capability expectations before live probing.
pub fn default_capabilities_for_vendor(vendor: VendorKind) -> DeviceCapabilities {
    match vendor {
        VendorKind::GenericRtsp => DeviceCapabilities {
            supports_onvif: false,
            supports_profile_g: false,
            supports_remote_playback: false,
            remote_playback_note: Some(
                "Generic RTSP streams do not provide remote NVR/SD recording retrieval; local recording and instant replay remain available.".into(),
            ),
            ..Default::default()
        },
        VendorKind::GenericOnvif => DeviceCapabilities {
            supports_onvif: true,
            remote_playback_note: Some(
                "Remote recording playback requires ONVIF Profile G support on the device.".into(),
            ),
            ..Default::default()
        },
        _ => DeviceCapabilities {
            supports_onvif: true,
            vendor_api_available: true,
            supports_remote_playback: true,
            supports_storage_info: true,
            supports_encoder_config: true,
            supports_network_config: true,
            supports_ntp: true,
            supports_reboot: true,
            ..Default::default()
        },
    }
}

/// Build standard vendor RTSP Main/Sub URIs when ONVIF Media discovery is unavailable.
pub fn build_vendor_default_channel(device: &Device, channel_number: u32) -> Channel {
    let host = &device.host;
    let port = device.rtsp_port;
    let (main_uri, sub_uri) = match device.vendor {
        VendorKind::Hikvision | VendorKind::HiLook => (
            format!("rtsp://{host}:{port}/Streaming/Channels/{channel_number}01"),
            format!("rtsp://{host}:{port}/Streaming/Channels/{channel_number}02"),
        ),
        VendorKind::Dahua | VendorKind::CpPlus => (
            format!("rtsp://{host}:{port}/cam/realmonitor?channel={channel_number}&subtype=0"),
            format!("rtsp://{host}:{port}/cam/realmonitor?channel={channel_number}&subtype=1"),
        ),
        VendorKind::Uniview => (
            format!("rtsp://{host}:{port}/unicast/c{channel_number}/s0/live"),
            format!("rtsp://{host}:{port}/unicast/c{channel_number}/s1/live"),
        ),
        VendorKind::Axis => (
            format!("rtsp://{host}:{port}/axis-media/media.amp?camera={channel_number}"),
            format!(
                "rtsp://{host}:{port}/axis-media/media.amp?camera={channel_number}&resolution=640x360"
            ),
        ),
        VendorKind::Reolink => (
            format!("rtsp://{host}:{port}/h264Preview_{channel_number:02}_main"),
            format!("rtsp://{host}:{port}/h264Preview_{channel_number:02}_sub"),
        ),
        VendorKind::Bosch => (
            format!("rtsp://{host}:{port}/rtsp_tunnel?h26x=4&line={channel_number}&inst=1"),
            format!("rtsp://{host}:{port}/rtsp_tunnel?h26x=4&line={channel_number}&inst=2"),
        ),
        VendorKind::GenericOnvif | VendorKind::GenericRtsp => (
            format!("rtsp://{host}:{port}/stream1"),
            format!("rtsp://{host}:{port}/stream2"),
        ),
    };

    Channel {
        id: Uuid::new_v4(),
        device_id: device.id,
        channel_number,
        name: format!("Channel {channel_number}"),
        enabled: true,
        profiles: vec![
            StreamProfile {
                id: Uuid::new_v4(),
                token: format!("ch{channel_number}_main"),
                name: "Main Stream".into(),
                kind: StreamKind::Main,
                rtsp_uri: main_uri,
                codec: VideoCodec::H264,
                width: 1920,
                height: 1080,
                fps: 25.0,
                bitrate_kbps: 4096,
                audio_enabled: true,
            },
            StreamProfile {
                id: Uuid::new_v4(),
                token: format!("ch{channel_number}_sub"),
                name: "Sub Stream".into(),
                kind: StreamKind::Sub,
                rtsp_uri: sub_uri,
                codec: VideoCodec::H264,
                width: 640,
                height: 480,
                fps: 15.0,
                bitrate_kbps: 512,
                audio_enabled: false,
            },
        ],
    }
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut inside = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = e.name();
                let local = name.as_ref().rsplit(':').next().unwrap_or(name.as_ref());
                if local == tag {
                    inside = true;
                }
            }
            Ok(Event::End(_)) if inside => inside = false,
            Ok(Event::Text(t)) if inside => {
                let trimmed = t.xml_content(XmlVersion::Implicit1_0).trim().to_string();
                if !trimmed.is_empty() {
                    return Some(trimmed);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    None
}

fn parse_kv_lines(text: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    map
}

fn parse_hikvision_channels(xml: &str, device: &Device) -> Vec<Channel> {
    let mut by_ch: std::collections::BTreeMap<u32, Vec<StreamProfile>> =
        std::collections::BTreeMap::new();
    for chunk in xml.split("<StreamingChannel").skip(1) {
        // Ignore the outer <StreamingChannelList ...> wrapper element.
        if chunk.starts_with("List") {
            continue;
        }
        let Some(id_num) = extract_xml_tag(chunk, "id").and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        let ch_num = if id_num >= 100 { id_num / 100 } else { id_num }.max(1);
        let sub_idx = if id_num >= 100 { id_num % 100 } else { 1 };
        let kind = if sub_idx <= 1 {
            StreamKind::Main
        } else if sub_idx == 2 {
            StreamKind::Sub
        } else {
            StreamKind::Third
        };
        let width = extract_xml_tag(chunk, "videoResolutionWidth")
            .and_then(|s| s.parse().ok())
            .unwrap_or(1920);
        let height = extract_xml_tag(chunk, "videoResolutionHeight")
            .and_then(|s| s.parse().ok())
            .unwrap_or(1080);
        let codec_s = extract_xml_tag(chunk, "videoCodecType").unwrap_or_else(|| "H.264".into());
        by_ch.entry(ch_num).or_default().push(StreamProfile {
            id: Uuid::new_v4(),
            token: id_num.to_string(),
            name: format!("{:?} {}", kind, id_num),
            kind,
            rtsp_uri: format!(
                "rtsp://{}:{}/Streaming/Channels/{}",
                device.host, device.rtsp_port, id_num
            ),
            codec: VideoCodec::from_encoding_str(&codec_s),
            width,
            height,
            fps: 25.0,
            bitrate_kbps: 2048,
            audio_enabled: true,
        });
    }

    by_ch
        .into_iter()
        .map(|(channel_number, profiles)| Channel {
            id: Uuid::new_v4(),
            device_id: device.id,
            channel_number,
            name: format!("Channel {channel_number}"),
            enabled: true,
            profiles,
        })
        .collect()
}

fn parse_hikvision_input_names(xml: &str) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    for tag in ["<VideoInputChannel", "<InputProxyChannel"] {
        for chunk in xml.split(tag).skip(1) {
            if chunk.starts_with("List") {
                continue;
            }
            if let Some(id) = extract_xml_tag(chunk, "id").and_then(|s| s.parse::<u32>().ok()) {
                let name = extract_xml_tag(chunk, "name").unwrap_or_default();
                out.push((id, name));
            }
        }
    }
    out
}

pub fn parse_dahua_channel_titles(text: &str) -> std::collections::BTreeMap<u32, String> {
    let mut map = std::collections::BTreeMap::new();
    for line in text.lines() {
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        if let Some(rest) = key.trim().strip_prefix("table.ChannelTitle[")
            && let Some((idx_str, field)) = rest.split_once("].")
            && field.trim() == "Name"
            && let Ok(idx) = idx_str.parse::<u32>()
        {
            map.insert(idx + 1, val.trim().to_string());
        }
    }
    map
}

fn count_dahua_table_indices(text: &str, table_name: &str) -> u32 {
    let prefix = format!("table.{table_name}[");
    let mut max_idx: Option<u32> = None;
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix(&prefix)
            && let Some((idx_str, _)) = rest.split_once(']')
            && let Ok(idx) = idx_str.parse::<u32>()
        {
            max_idx = Some(max_idx.map_or(idx, |m| m.max(idx)));
        }
    }
    max_idx.map(|m| m + 1).unwrap_or(0)
}

fn parse_hikvision_hdd_xml(xml: &str) -> Vec<DiskHealth> {
    let mut disks = Vec::new();
    for block in xml.split("<hdd>").skip(1) {
        let name = extract_xml_tag(block, "hddName").unwrap_or_else(|| "HDD".into());
        let status = extract_xml_tag(block, "status").unwrap_or_else(|| "ok".into());
        let cap_mb = extract_xml_tag(block, "capacity")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let free_mb = extract_xml_tag(block, "freeSpace")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let total_bytes = cap_mb * 1024 * 1024;
        let used_bytes = cap_mb.saturating_sub(free_mb) * 1024 * 1024;
        disks.push(DiskHealth {
            slot_name: name,
            status: status.clone(),
            total_bytes,
            used_bytes,
            temperature_c: None,
            smart_ok: Some(!status.to_ascii_lowercase().contains("error")),
        });
    }
    disks
}

fn parse_hikvision_search_xml(
    xml: &str,
    device_id: Uuid,
    channel_id: Uuid,
) -> Vec<RecordingSegment> {
    let mut segments = Vec::new();
    for item in xml.split("<searchMatchItem>").skip(1) {
        let start = extract_xml_tag(item, "startTime")
            .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
            .map(|dt| dt.with_timezone(&Utc));
        let end = extract_xml_tag(item, "endTime")
            .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
            .map(|dt| dt.with_timezone(&Utc));
        let playback_uri = extract_xml_tag(item, "playbackURI");
        if let (Some(start_time), Some(end_time), Some(uri)) = (start, end, playback_uri) {
            segments.push(RecordingSegment {
                id: Uuid::new_v4(),
                device_id,
                channel_id,
                source: RecordingSource::RemoteVendorApi,
                start_time,
                end_time,
                file_path: None,
                remote_uri: Some(uri),
                codec: "H.264/H.265".into(),
                size_bytes: 0,
                has_motion: false,
            });
        }
    }
    segments
}

fn parse_dahua_storage_kv(text: &str) -> Vec<DiskHealth> {
    let kv = parse_kv_lines(text);
    let total = kv
        .iter()
        .find(|(k, _)| k.contains("TotalBytes"))
        .and_then(|(_, v)| v.parse::<u64>().ok())
        .unwrap_or(0);
    let used = kv
        .iter()
        .find(|(k, _)| k.contains("UsedBytes"))
        .and_then(|(_, v)| v.parse::<u64>().ok())
        .unwrap_or(0);
    if total == 0 {
        return Vec::new();
    }
    vec![DiskHealth {
        slot_name: "Dahua Storage".into(),
        status: kv
            .get("list[0].Detail[0].Type")
            .cloned()
            .unwrap_or_else(|| "Normal".into()),
        total_bytes: total,
        used_bytes: used,
        temperature_c: None,
        smart_ok: Some(true),
    }]
}

fn reolink_cmd_body(
    cmd: &str,
    mut param: serde_json::Map<String, serde_json::Value>,
    creds: Option<&DeviceCredentials>,
) -> String {
    if let Some(c) = creds {
        param.insert(
            "User".into(),
            json!({ "userName": c.username, "password": c.password.expose() }),
        );
    }
    json!([{
        "cmd": cmd,
        "action": 1,
        "param": param
    }])
    .to_string()
}

fn reolink_time_obj(dt: DateTime<Utc>) -> serde_json::Value {
    use chrono::Datelike;
    use chrono::Timelike;
    json!({
        "year": dt.year(),
        "mon": dt.month(),
        "day": dt.day(),
        "hour": dt.hour(),
        "min": dt.minute(),
        "sec": dt.second(),
    })
}

fn parse_reolink_hdd(val: &serde_json::Value) -> Vec<DiskHealth> {
    let mut disks = Vec::new();
    if let Some(arr) = val
        .as_array()
        .and_then(|a| a.first())
        .and_then(|item| item.pointer("/value/HddInfo"))
        .and_then(|h| h.as_array())
    {
        for (idx, h) in arr.iter().enumerate() {
            let cap_mb = h.get("capacity").and_then(|v| v.as_u64()).unwrap_or(0);
            let size_mb = h.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            disks.push(DiskHealth {
                slot_name: format!("Disk {}", idx + 1),
                status: if h.get("format").and_then(|v| v.as_u64()) == Some(1) {
                    "Mounted".into()
                } else {
                    "Unformatted".into()
                },
                total_bytes: cap_mb * 1024 * 1024,
                used_bytes: cap_mb.saturating_sub(size_mb) * 1024 * 1024,
                temperature_c: None,
                smart_ok: Some(true),
            });
        }
    }
    disks
}

fn parse_reolink_search(
    val: &serde_json::Value,
    device: &Device,
    channel_id: Uuid,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Vec<RecordingSegment> {
    let mut segments = Vec::new();
    if let Some(files) = val
        .as_array()
        .and_then(|a| a.first())
        .and_then(|item| item.pointer("/value/SearchResult/File"))
        .and_then(|f| f.as_array())
    {
        for f in files {
            let name = f.get("name").and_then(|v| v.as_str()).unwrap_or_default();
            let size_bytes = f.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            if !name.is_empty() {
                segments.push(RecordingSegment {
                    id: Uuid::new_v4(),
                    device_id: device.id,
                    channel_id,
                    source: RecordingSource::RemoteVendorApi,
                    start_time: start,
                    end_time: end,
                    file_path: None,
                    remote_uri: Some(format!(
                        "rtsp://{}:{}/Vod?file={name}",
                        device.host, device.rtsp_port
                    )),
                    codec: "H.264/H.265".into(),
                    size_bytes,
                    has_motion: false,
                });
            }
        }
    }
    segments
}
