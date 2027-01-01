use crate::interfaces::enumerate_local_subnets;
use crate::mdns::discover_mdns_devices;
use crate::ws_discovery::discover_ws_devices;
use chrono::Utc;
use rc_vision_core::{
    Channel, Device, DeviceCapabilities, DeviceCredentials, DeviceKind, DiscoveredDevice,
    DiscoveryMethod, RcError, RcResult, StreamKind, StreamProfile, StreamTransport, VendorKind,
    VideoCodec,
};
use rc_vision_onvif::OnvifClient;
use rc_vision_vendors::{
    VendorClient, build_vendor_default_channel, default_capabilities_for_vendor,
};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use tracing::debug;
use url::Url;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct DiscoveryOptions {
    pub enable_ws_discovery: bool,
    pub enable_mdns: bool,
    pub enable_subnet_scan: bool,
    pub rate_limit_pps: u32,
    pub timeout_ms: u64,
    pub custom_cidrs: Vec<String>,
}

impl Default for DiscoveryOptions {
    fn default() -> Self {
        Self {
            enable_ws_discovery: true,
            enable_mdns: true,
            enable_subnet_scan: false,
            rate_limit_pps: 120,
            timeout_ms: 1_500,
            custom_cidrs: Vec::new(),
        }
    }
}

/// Run combined non-blocking network discovery (WS-Discovery + mDNS + optional rate-limited subnet probe).
pub async fn run_discovery(options: DiscoveryOptions) -> Vec<DiscoveredDevice> {
    let window = Duration::from_millis(options.timeout_ms.max(800));
    let ws_fut = async {
        if options.enable_ws_discovery {
            discover_ws_devices(window).await
        } else {
            Vec::new()
        }
    };
    let mdns_fut = async {
        if options.enable_mdns {
            discover_mdns_devices(window).await
        } else {
            Vec::new()
        }
    };
    let scan_fut = async {
        if options.enable_subnet_scan {
            scan_local_subnets(&options).await
        } else {
            Vec::new()
        }
    };

    let (ws_list, mdns_list, scan_list) = tokio::join!(ws_fut, mdns_fut, scan_fut);

    let mut merged: HashMap<String, DiscoveredDevice> = HashMap::new();
    for dev in scan_list.into_iter().chain(mdns_list).chain(ws_list) {
        merged
            .entry(dev.host.clone())
            .and_modify(|existing| {
                if existing.onvif_xaddr.is_none() {
                    existing.onvif_xaddr = dev.onvif_xaddr.clone();
                    existing.discovery_method = dev.discovery_method;
                }
                if existing.name.is_none() {
                    existing.name = dev.name.clone();
                }
                if existing.manufacturer.is_none() {
                    existing.manufacturer = dev.manufacturer.clone();
                }
                if existing.model.is_none() {
                    existing.model = dev.model.clone();
                }
                if existing.vendor == VendorKind::GenericOnvif
                    && dev.vendor != VendorKind::GenericOnvif
                {
                    existing.vendor = dev.vendor;
                }
            })
            .or_insert(dev);
    }

    let mut list: Vec<DiscoveredDevice> = merged.into_values().collect();
    list.sort_by(|a, b| a.host.cmp(&b.host));
    list
}

/// Rate-limited TCP port probe across local IPv4 subnets (ports 80, 554, 8000, 8080, 8554).
pub async fn scan_local_subnets(options: &DiscoveryOptions) -> Vec<DiscoveredDevice> {
    let mut targets: Vec<IpAddr> = Vec::new();
    if options.custom_cidrs.is_empty() {
        for sub in enumerate_local_subnets() {
            for ip in sub.network.hosts() {
                if ip != sub.local_ip {
                    targets.push(IpAddr::V4(ip));
                }
            }
        }
    } else {
        for cidr in &options.custom_cidrs {
            if let Ok(net) = cidr.parse::<ipnet::Ipv4Net>() {
                for ip in net.hosts() {
                    targets.push(IpAddr::V4(ip));
                }
            }
        }
    }

    let pps = options.rate_limit_pps.clamp(10, 1000);
    let interval = Duration::from_micros(1_000_000 / u64::from(pps));
    let sem = Arc::new(Semaphore::new(32));
    let timeout = Duration::from_millis(options.timeout_ms.clamp(200, 3000));

    let mut handles = Vec::with_capacity(targets.len());
    for ip in targets {
        tokio::time::sleep(interval).await;
        let sem_cloned = Arc::clone(&sem);
        handles.push(tokio::spawn(async move {
            let Ok(_permit) = sem_cloned.acquire().await else {
                return None;
            };
            probe_host_ports(ip, timeout).await
        }));
    }

    let mut found = Vec::new();
    for h in handles {
        if let Ok(Some(dev)) = h.await {
            found.push(dev);
        }
    }
    found
}

async fn probe_host_ports(ip: IpAddr, timeout: Duration) -> Option<DiscoveredDevice> {
    let ports = [554u16, 80, 8000, 8080, 8554];
    let mut open_ports = Vec::new();
    for port in ports {
        let addr = SocketAddr::new(ip, port);
        if matches!(
            tokio::time::timeout(timeout, TcpStream::connect(addr)).await,
            Ok(Ok(_))
        ) {
            open_ports.push(port);
        }
    }
    if open_ports.is_empty() {
        return None;
    }

    let rtsp_port = if open_ports.contains(&554) {
        554
    } else if open_ports.contains(&8554) {
        8554
    } else {
        554
    };
    let http_port = if open_ports.contains(&80) {
        80
    } else if open_ports.contains(&8080) {
        8080
    } else if open_ports.contains(&8000) {
        8000
    } else {
        80
    };

    let host = ip.to_string();
    Some(DiscoveredDevice {
        host: host.clone(),
        http_port,
        rtsp_port,
        vendor: VendorKind::GenericOnvif,
        kind: DeviceKind::IpCamera,
        manufacturer: None,
        model: None,
        name: Some(format!("Camera {host}")),
        onvif_xaddr: (open_ports.contains(&80) || open_ports.contains(&8080))
            .then(|| format!("http://{host}:{http_port}/onvif/device_service")),
        rtsp_urls: if open_ports.contains(&rtsp_port) {
            vec![format!("rtsp://{host}:{rtsp_port}/")]
        } else {
            Default::default()
        },
        mac_address: None,
        discovery_method: DiscoveryMethod::SubnetScan,
        requires_auth: true,
        discovered_at: Utc::now(),
    })
}

/// Probe and onboard a manually entered target (IP, hostname, HTTP/ONVIF URL, or RTSP URL),
/// returning both the `Device` and any credentials extracted from an `rtsp://user:pass@...` URL.
#[allow(clippy::too_many_arguments)]
pub async fn probe_and_build_device_with_creds(
    target_input: &str,
    display_name: Option<String>,
    vendor_hint: Option<VendorKind>,
    http_port_override: Option<u16>,
    rtsp_port_override: Option<u16>,
    verify_tls: bool,
    transport: StreamTransport,
    creds: Option<&DeviceCredentials>,
    timeout_ms: u64,
) -> RcResult<(Device, Option<DeviceCredentials>)> {
    let trimmed = target_input.trim();
    if trimmed.is_empty() {
        return Err(RcError::InvalidInput(
            "target host or URL cannot be empty".into(),
        ));
    }

    // Direct RTSP URL onboarding path.
    if trimmed.to_ascii_lowercase().starts_with("rtsp://") {
        let parsed = Url::parse(trimmed)
            .map_err(|e| RcError::InvalidInput(format!("invalid RTSP URL: {e}")))?;
        let host = parsed
            .host_str()
            .ok_or_else(|| RcError::InvalidInput("RTSP URL missing host".into()))?
            .to_string();
        let rtsp_port = parsed.port().unwrap_or(554);
        let device_id = Uuid::new_v4();
        let vendor = vendor_hint.unwrap_or(VendorKind::GenericRtsp);
        let now = Utc::now();
        let extracted_creds = extract_rtsp_credentials(trimmed);
        let effective_creds = creds.cloned().or(extracted_creds);
        let clean_uri = strip_rtsp_userinfo(trimmed);
        let channel = Channel {
            id: Uuid::new_v4(),
            device_id,
            channel_number: 1,
            name: display_name
                .clone()
                .unwrap_or_else(|| format!("RTSP Stream ({host})")),
            enabled: true,
            profiles: vec![StreamProfile {
                id: Uuid::new_v4(),
                token: "rtsp_direct".into(),
                name: "Primary RTSP".into(),
                kind: StreamKind::Main,
                rtsp_uri: clean_uri,
                codec: VideoCodec::H264,
                width: 0,
                height: 0,
                fps: 25.0,
                bitrate_kbps: 0,
                audio_enabled: true,
            }],
        };
        let dev = Device {
            id: device_id,
            name: display_name.unwrap_or_else(|| format!("RTSP Camera {host}")),
            host,
            http_port: http_port_override.unwrap_or(80),
            rtsp_port,
            use_https: false,
            verify_tls,
            vendor,
            kind: DeviceKind::IpCamera,
            manufacturer: None,
            model: None,
            firmware_version: None,
            serial_number: None,
            mac_address: None,
            onvif_xaddr: None,
            transport,
            building: None,
            location: None,
            department: None,
            capabilities: default_capabilities_for_vendor(vendor),
            channels: vec![channel],
            has_saved_credentials: effective_creds.is_some(),
            last_seen_at: Some(now),
            created_at: now,
            updated_at: now,
        };
        return Ok((dev, effective_creds));
    }

    let dev = probe_and_build_device(
        target_input,
        display_name,
        vendor_hint,
        http_port_override,
        rtsp_port_override,
        verify_tls,
        transport,
        creds,
        timeout_ms,
    )
    .await?;
    Ok((dev, creds.cloned()))
}

/// Probe and onboard a manually entered target (IP, hostname, HTTP/ONVIF URL, or RTSP URL)
/// using ONVIF + vendor adapters. Never guesses passwords; returns `AuthRequired` or `AuthFailed`
/// when authentication is needed or invalid.
#[allow(clippy::too_many_arguments)]
pub async fn probe_and_build_device(
    target_input: &str,
    display_name: Option<String>,
    vendor_hint: Option<VendorKind>,
    http_port_override: Option<u16>,
    rtsp_port_override: Option<u16>,
    verify_tls: bool,
    transport: StreamTransport,
    creds: Option<&DeviceCredentials>,
    timeout_ms: u64,
) -> RcResult<Device> {
    let trimmed = target_input.trim();
    if trimmed.is_empty() {
        return Err(RcError::InvalidInput(
            "target host or URL cannot be empty".into(),
        ));
    }

    // Direct RTSP URL onboarding path.
    if trimmed.to_ascii_lowercase().starts_with("rtsp://") {
        let parsed = Url::parse(trimmed)
            .map_err(|e| RcError::InvalidInput(format!("invalid RTSP URL: {e}")))?;
        let host = parsed
            .host_str()
            .ok_or_else(|| RcError::InvalidInput("RTSP URL missing host".into()))?
            .to_string();
        let rtsp_port = parsed.port().unwrap_or(554);
        let device_id = Uuid::new_v4();
        let vendor = vendor_hint.unwrap_or(VendorKind::GenericRtsp);
        let now = Utc::now();
        let has_creds = creds.is_some() || extract_rtsp_credentials(trimmed).is_some();
        let clean_uri = strip_rtsp_userinfo(trimmed);
        let channel = Channel {
            id: Uuid::new_v4(),
            device_id,
            channel_number: 1,
            name: display_name
                .clone()
                .unwrap_or_else(|| format!("RTSP Stream ({host})")),
            enabled: true,
            profiles: vec![StreamProfile {
                id: Uuid::new_v4(),
                token: "rtsp_direct".into(),
                name: "Primary RTSP".into(),
                kind: StreamKind::Main,
                rtsp_uri: clean_uri,
                codec: VideoCodec::H264,
                width: 0,
                height: 0,
                fps: 25.0,
                bitrate_kbps: 0,
                audio_enabled: true,
            }],
        };
        return Ok(Device {
            id: device_id,
            name: display_name.unwrap_or_else(|| format!("RTSP Camera {host}")),
            host,
            http_port: http_port_override.unwrap_or(80),
            rtsp_port,
            use_https: false,
            verify_tls,
            vendor,
            kind: DeviceKind::IpCamera,
            manufacturer: None,
            model: None,
            firmware_version: None,
            serial_number: None,
            mac_address: None,
            onvif_xaddr: None,
            transport,
            building: None,
            location: None,
            department: None,
            capabilities: default_capabilities_for_vendor(vendor),
            channels: vec![channel],
            has_saved_credentials: has_creds,
            last_seen_at: Some(now),
            created_at: now,
            updated_at: now,
        });
    }

    // Parse host/http_port/onvif_xaddr from IP, hostname, or http(s) URL.
    let (host, http_port, use_https, explicit_xaddr) = if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
    {
        let u =
            Url::parse(trimmed).map_err(|e| RcError::InvalidInput(format!("invalid URL: {e}")))?;
        let host = u
            .host_str()
            .ok_or_else(|| RcError::InvalidInput("URL missing host".into()))?
            .to_string();
        let use_https = u.scheme() == "https";
        let port = http_port_override.unwrap_or_else(|| u.port_or_known_default().unwrap_or(80));
        let xaddr = if u.path().contains("onvif") {
            Some(trimmed.to_string())
        } else {
            None
        };
        (host, port, use_https, xaddr)
    } else {
        let (host_part, port_part) = split_host_port(trimmed);
        (
            host_part,
            http_port_override.or(port_part).unwrap_or(80),
            false,
            None,
        )
    };

    let rtsp_port = rtsp_port_override.unwrap_or(554);
    let scheme = if use_https { "https" } else { "http" };
    let xaddr = explicit_xaddr
        .unwrap_or_else(|| format!("{scheme}://{host}:{http_port}/onvif/device_service"));

    let device_id = Uuid::new_v4();
    let now = Utc::now();
    let mut device = Device {
        id: device_id,
        name: display_name.clone().unwrap_or_else(|| host.clone()),
        host: host.clone(),
        http_port,
        rtsp_port,
        use_https,
        verify_tls,
        vendor: vendor_hint.unwrap_or(VendorKind::GenericOnvif),
        kind: DeviceKind::IpCamera,
        manufacturer: None,
        model: None,
        firmware_version: None,
        serial_number: None,
        mac_address: None,
        onvif_xaddr: Some(xaddr.clone()),
        transport,
        building: None,
        location: None,
        department: None,
        capabilities: DeviceCapabilities::default(),
        channels: Vec::new(),
        has_saved_credentials: creds.is_some(),
        last_seen_at: Some(now),
        created_at: now,
        updated_at: now,
    };

    // 1. Try ONVIF Services + DeviceInformation + Media Profiles.
    // On private LAN IPs, DVRs frequently ship self-signed HTTPS certs or redirect HTTP->HTTPS;
    // automatically retry with verify_tls=false if strict TLS verification fails.
    let mut onvif = OnvifClient::new(timeout_ms, verify_tls)?;
    let services_res = match onvif.get_services(&xaddr, creds).await {
        Err(RcError::Network(_)) if verify_tls && is_local_lan_host(&host) => {
            device.verify_tls = false;
            onvif = OnvifClient::new(timeout_ms, false)?;
            onvif.get_services(&xaddr, creds).await
        }
        other => other,
    };

    match services_res {
        Ok((endpoints, caps)) => {
            device.capabilities = caps;
            if let Ok(info) = onvif.get_device_information(&xaddr, creds).await {
                if !info.manufacturer.is_empty() {
                    device.manufacturer = Some(info.manufacturer.clone());
                }
                if !info.model.is_empty() {
                    device.model = Some(info.model.clone());
                }
                if !info.firmware_version.is_empty() {
                    device.firmware_version = Some(info.firmware_version);
                }
                if !info.serial_number.is_empty() {
                    device.serial_number = Some(info.serial_number);
                }
                if vendor_hint.is_none() {
                    device.vendor = VendorKind::infer_from_text(&format!(
                        "{} {}",
                        info.manufacturer, info.model
                    ));
                }
                if display_name.is_none() && !info.model.is_empty() {
                    device.name = format!("{} ({host})", info.model);
                }
            }

            if let Some(media_xaddr) = &endpoints.media_xaddr
                && let Ok(profs) = onvif
                    .get_profiles_and_streams(media_xaddr, transport, creds)
                    .await
                && !profs.is_empty()
            {
                device.channels = group_onvif_profiles_into_channels(device_id, profs);
            }
            if device.channels.len() <= 1
                && let Some(media2_xaddr) = &endpoints.media2_xaddr
                && let Ok(profs2) = onvif
                    .get_media2_profiles_and_streams(media2_xaddr, transport, creds)
                    .await
            {
                let ch2 = group_onvif_profiles_into_channels(device_id, profs2);
                if ch2.len() > device.channels.len() {
                    device.channels = ch2;
                }
            }
        }
        Err(err @ (RcError::AuthRequired { .. } | RcError::AuthFailed { .. })) => {
            return Err(err);
        }
        Err(err) => {
            debug!(%host, error = %err, "ONVIF probe failed, falling back to vendor HTTP / RTSP");
        }
    }

    // 2. Enrich with Vendor API if available (e.g., Hikvision ISAPI / Dahua CGI / Reolink / Axis).
    if device.vendor != VendorKind::GenericRtsp {
        let mut vendor_client = VendorClient::new(timeout_ms, device.verify_tls)?;
        let v_probe = match vendor_client.probe_device(&device, creds).await {
            Err(RcError::Network(_)) if device.verify_tls && is_local_lan_host(&host) => {
                device.verify_tls = false;
                vendor_client = VendorClient::new(timeout_ms, false)?;
                vendor_client.probe_device(&device, creds).await
            }
            other => other,
        };
        match v_probe {
            Ok(v_res) => {
                if device.manufacturer.is_none() {
                    device.manufacturer = v_res.manufacturer;
                }
                if device.model.is_none() {
                    device.model = v_res.model;
                }
                if device.firmware_version.is_none() {
                    device.firmware_version = v_res.firmware;
                }
                if device.serial_number.is_none() {
                    device.serial_number = v_res.serial;
                }
                device.kind = v_res.kind;
                device.capabilities.vendor_api_available |= v_res.capabilities.vendor_api_available;
                device.capabilities.supports_storage_info |=
                    v_res.capabilities.supports_storage_info;
                device.capabilities.supports_remote_playback |=
                    v_res.capabilities.supports_remote_playback;
                device.capabilities.supports_two_way_audio |=
                    v_res.capabilities.supports_two_way_audio;
                if v_res.channels.len() > device.channels.len()
                    || (device.channels.is_empty() && !v_res.channels.is_empty())
                {
                    device.channels = v_res.channels;
                }
            }
            Err(err @ (RcError::AuthRequired { .. } | RcError::AuthFailed { .. })) => {
                return Err(err);
            }
            Err(err) => {
                debug!(%host, error = %err, "vendor probe failed");
            }
        }
    }

    if device.channels.is_empty() {
        device
            .channels
            .push(build_vendor_default_channel(&device, 1));
    }
    if device.channels.len() > 1 && device.kind == DeviceKind::IpCamera {
        device.kind = DeviceKind::Dvr;
    }

    Ok(device)
}

/// Re-probe an existing device to refresh all connected DVR/NVR channels while preserving IDs.
pub async fn reprobe_existing_device(
    existing: &Device,
    creds: Option<&DeviceCredentials>,
    timeout_ms: u64,
) -> RcResult<Device> {
    let target = existing
        .onvif_xaddr
        .clone()
        .unwrap_or_else(|| existing.base_http_url());
    let vendor_hint = if existing.vendor == VendorKind::GenericOnvif {
        None
    } else {
        Some(existing.vendor)
    };
    let mut probed = probe_and_build_device(
        &target,
        Some(existing.name.clone()),
        vendor_hint,
        Some(existing.http_port),
        Some(existing.rtsp_port),
        existing.verify_tls,
        existing.transport,
        creds,
        timeout_ms,
    )
    .await?;

    probed.id = existing.id;
    probed.created_at = existing.created_at;
    probed.building = existing.building.clone();
    probed.location = existing.location.clone();
    probed.department = existing.department.clone();
    for ch in &mut probed.channels {
        ch.device_id = existing.id;
        if let Some(old_ch) = existing
            .channels
            .iter()
            .find(|c| c.channel_number == ch.channel_number)
        {
            ch.id = old_ch.id;
            if old_ch.name != format!("Channel {}", old_ch.channel_number) {
                ch.name = old_ch.name.clone();
            }
        }
    }
    Ok(probed)
}

/// Manually expand or trim channels on a DVR/NVR while keeping existing channel IDs and URIs.
pub fn resize_device_channels(device: &mut Device, target_count: u32) {
    let count = target_count.clamp(1, 32);
    device.channels.sort_by_key(|c| c.channel_number);
    if (device.channels.len() as u32) > count {
        device.channels.truncate(count as usize);
        return;
    }
    for ch_num in 1..=count {
        if !device.channels.iter().any(|c| c.channel_number == ch_num) {
            device
                .channels
                .push(build_vendor_default_channel(device, ch_num));
        }
    }
    device.channels.sort_by_key(|c| c.channel_number);
    if count > 1 && device.kind == DeviceKind::IpCamera {
        device.kind = DeviceKind::Dvr;
    }
}

/// Rediscover an existing device whose DHCP IP address changed by matching serial/MAC/name.
pub fn match_rediscovered_ip<'a>(
    device: &Device,
    discovered: &'a [DiscoveredDevice],
) -> Option<&'a DiscoveredDevice> {
    if let Some(mac) = &device.mac_address
        && let Some(hit) = discovered
            .iter()
            .find(|d| d.mac_address.as_deref() == Some(mac.as_str()))
    {
        return Some(hit);
    }
    if let Some(model) = &device.model {
        let same_model: Vec<&DiscoveredDevice> = discovered
            .iter()
            .filter(|d| d.model.as_deref() == Some(model.as_str()))
            .collect();
        if same_model.len() == 1 {
            return Some(same_model[0]);
        }
    }
    None
}

fn group_onvif_profiles_into_channels(
    device_id: Uuid,
    profs: Vec<(String, StreamProfile)>,
) -> Vec<Channel> {
    let mut by_source: std::collections::BTreeMap<String, Vec<StreamProfile>> =
        std::collections::BTreeMap::new();
    for (src_token, prof) in profs {
        by_source.entry(src_token).or_default().push(prof);
    }

    by_source
        .into_iter()
        .enumerate()
        .map(|(idx, (src_token, mut profiles))| {
            // Sort Main before Sub before Third; use pixel area as tiebreaker when available.
            profiles.sort_by_key(|p| {
                let kind_rank = match p.kind {
                    StreamKind::Main => 0u8,
                    StreamKind::Sub => 1,
                    StreamKind::Third => 2,
                };
                let pixels = u64::from(p.width) * u64::from(p.height);
                (kind_rank, std::cmp::Reverse(pixels))
            });
            let ch_num = (idx + 1) as u32;
            let friendly = if src_token.is_empty() || src_token.starts_with("ch_") {
                format!("Channel {ch_num}")
            } else {
                format!("Channel {ch_num} ({src_token})")
            };
            Channel {
                id: Uuid::new_v4(),
                device_id,
                channel_number: ch_num,
                name: friendly,
                enabled: true,
                profiles,
            }
        })
        .collect()
}

fn split_host_port(input: &str) -> (String, Option<u16>) {
    if let Some((h, p)) = input.rsplit_once(':')
        && !h.contains(':')
        && let Ok(port) = p.parse::<u16>()
    {
        return (h.to_string(), Some(port));
    }
    (input.to_string(), None)
}

pub fn is_local_lan_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") || host.ends_with(".local") {
        return true;
    }
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        return ip.is_private() || ip.is_loopback() || ip.is_link_local();
    }
    false
}

fn extract_rtsp_credentials(uri: &str) -> Option<DeviceCredentials> {
    let u = Url::parse(uri).ok()?;
    let user = u.username();
    if user.is_empty() && u.password().is_none() {
        return None;
    }
    Some(DeviceCredentials::new(
        user,
        u.password().unwrap_or_default(),
    ))
}

fn strip_rtsp_userinfo(uri: &str) -> String {
    if let Ok(mut u) = Url::parse(uri)
        && (!u.username().is_empty() || u.password().is_some())
    {
        let _ = u.set_username("");
        let _ = u.set_password(None);
        return u.to_string();
    }
    uri.to_string()
}
