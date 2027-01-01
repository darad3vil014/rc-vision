use chrono::Utc;
use quick_xml::{Reader, XmlVersion, events::Event};
use rc_vision_core::{DeviceKind, DiscoveredDevice, DiscoveryMethod, VendorKind};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;
use tokio::net::UdpSocket;
use tracing::debug;
use url::Url;
use uuid::Uuid;

const WS_DISCOVERY_MULTICAST: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const WS_DISCOVERY_PORT: u16 = 3702;

pub fn build_probe_message(msg_id: Uuid) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><e:Envelope xmlns:e="http://www.w3.org/2003/05/soap-envelope" xmlns:w="http://schemas.xmlsoap.org/ws/2004/08/addressing" xmlns:d="http://schemas.xmlsoap.org/ws/2005/04/discovery" xmlns:dn="http://www.onvif.org/ver10/network/wsdl"><e:Header><w:MessageID>uuid:{msg_id}</w:MessageID><w:To e:mustUnderstand="true">urn:schemas-xmlsoap-org:ws:2005:04:discovery</w:To><w:Action a:mustUnderstand="true" xmlns:a="http://schemas.xmlsoap.org/ws/2004/08/addressing">http://schemas.xmlsoap.org/ws/2005/04/discovery/Probe</w:Action></e:Header><e:Body><d:Probe><d:Types>dn:NetworkVideoTransmitter</d:Types></d:Probe></e:Body></e:Envelope>"#
    )
}

/// Send ONVIF WS-Discovery multicast probes and collect `ProbeMatches` within `listen_window`.
pub async fn discover_ws_devices(listen_window: Duration) -> Vec<DiscoveredDevice> {
    let Ok(socket) = UdpSocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)).await
    else {
        return Vec::new();
    };
    let _ = socket.set_broadcast(true);

    let target = SocketAddr::V4(SocketAddrV4::new(WS_DISCOVERY_MULTICAST, WS_DISCOVERY_PORT));
    let probe = build_probe_message(Uuid::new_v4());
    if let Err(err) = socket.send_to(probe.as_bytes(), target).await {
        debug!(error = %err, "WS-Discovery multicast send failed");
        return Vec::new();
    }

    collect_ws_responses(&socket, listen_window).await
}

pub async fn collect_ws_responses(socket: &UdpSocket, window: Duration) -> Vec<DiscoveredDevice> {
    let mut found: HashMap<String, DiscoveredDevice> = HashMap::new();
    let mut buf = vec![0u8; 8192];
    let deadline = tokio::time::Instant::now() + window;

    while let Ok(Ok((len, peer))) =
        tokio::time::timeout_at(deadline, socket.recv_from(&mut buf)).await
    {
        let Ok(xml) = std::str::from_utf8(&buf[..len]) else {
            continue;
        };
        if let Some(dev) = parse_probe_match_xml(xml, peer.ip()) {
            found.insert(dev.host.clone(), dev);
        }
    }
    found.into_values().collect()
}

pub fn parse_probe_match_xml(xml: &str, peer_ip: IpAddr) -> Option<DiscoveredDevice> {
    let xaddrs = extract_tag_text(xml, "XAddrs")?;
    let scopes = extract_tag_text(xml, "Scopes").unwrap_or_default();
    let types = extract_tag_text(xml, "Types").unwrap_or_default();

    let first_xaddr = xaddrs.split_whitespace().next()?.to_string();
    let parsed_url = Url::parse(&first_xaddr).ok();
    let host = parsed_url
        .as_ref()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_else(|| peer_ip.to_string());
    let http_port = parsed_url
        .as_ref()
        .and_then(|u| u.port_or_known_default())
        .unwrap_or(80);

    let mut name = None;
    let mut model = None;
    let mut manufacturer = None;
    for scope in scopes.split_whitespace() {
        let decoded = urlencoding_decode(scope);
        if let Some(val) = decoded.strip_prefix("onvif://www.onvif.org/name/") {
            name = Some(val.to_string());
        } else if let Some(val) = decoded.strip_prefix("onvif://www.onvif.org/hardware/") {
            model = Some(val.to_string());
        } else if let Some(val) = decoded.strip_prefix("onvif://www.onvif.org/manufacturer/") {
            manufacturer = Some(val.to_string());
        }
    }

    let combined_text = format!(
        "{} {} {} {}",
        manufacturer.as_deref().unwrap_or_default(),
        model.as_deref().unwrap_or_default(),
        name.as_deref().unwrap_or_default(),
        scopes
    );
    let vendor = VendorKind::infer_from_text(&combined_text);
    let kind = if combined_text.to_ascii_lowercase().contains("nvr")
        || types.to_ascii_lowercase().contains("nvr")
    {
        DeviceKind::Nvr
    } else if combined_text.to_ascii_lowercase().contains("dvr") {
        DeviceKind::Dvr
    } else {
        DeviceKind::IpCamera
    };

    Some(DiscoveredDevice {
        host,
        http_port,
        rtsp_port: 554,
        vendor,
        kind,
        manufacturer,
        model,
        name,
        onvif_xaddr: Some(first_xaddr),
        rtsp_urls: Vec::new(),
        mac_address: None,
        discovery_method: DiscoveryMethod::WsDiscovery,
        requires_auth: true,
        discovered_at: Utc::now(),
    })
}

fn extract_tag_text(xml: &str, target: &str) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut inside = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let raw = e.name();
                let local = raw.as_ref().rsplit(':').next().unwrap_or(raw.as_ref());
                if local == target {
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

fn urlencoding_decode(input: &str) -> String {
    input
        .replace("%20", " ")
        .replace("%2F", "/")
        .replace("%3A", ":")
}
