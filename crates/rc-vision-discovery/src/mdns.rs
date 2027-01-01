use chrono::Utc;
use mdns_sd::{ServiceDaemon, ServiceEvent};
use rc_vision_core::{DeviceKind, DiscoveredDevice, DiscoveryMethod, VendorKind};
use std::collections::HashMap;
use std::time::Duration;
use tracing::debug;

const SERVICE_TYPES: &[&str] = &[
    "_rtsp._tcp.local.",
    "_onvif._tcp.local.",
    "_http._tcp.local.",
];

/// Discover devices advertising RTSP/ONVIF/HTTP via mDNS (`_rtsp._tcp`, `_onvif._tcp`).
pub async fn discover_mdns_devices(listen_window: Duration) -> Vec<DiscoveredDevice> {
    tokio::task::spawn_blocking(move || discover_mdns_blocking(listen_window))
        .await
        .unwrap_or_default()
}

fn discover_mdns_blocking(listen_window: Duration) -> Vec<DiscoveredDevice> {
    let Ok(daemon) = ServiceDaemon::new() else {
        debug!("mDNS daemon failed to start");
        return Vec::new();
    };

    let mut receivers = Vec::new();
    for st in SERVICE_TYPES {
        if let Ok(rx) = daemon.browse(st) {
            receivers.push((*st, rx));
        }
    }

    let deadline = std::time::Instant::now() + listen_window;
    let mut found: HashMap<String, DiscoveredDevice> = HashMap::new();

    while std::time::Instant::now() < deadline {
        for (st, rx) in &receivers {
            while let Ok(ev) = rx.try_recv() {
                if let ServiceEvent::ServiceResolved(info) = ev {
                    let Some(ip) = info.get_addresses_v4().into_iter().next() else {
                        continue;
                    };
                    let host = ip.to_string();
                    let port = info.get_port();
                    let fullname = info.get_fullname().to_string();
                    let vendor = VendorKind::infer_from_text(&fullname);
                    let is_rtsp = st.contains("rtsp");

                    let entry = found
                        .entry(host.clone())
                        .or_insert_with(|| DiscoveredDevice {
                            host: host.clone(),
                            http_port: if is_rtsp { 80 } else { port },
                            rtsp_port: if is_rtsp { port } else { 554 },
                            vendor,
                            kind: DeviceKind::IpCamera,
                            manufacturer: None,
                            model: None,
                            name: Some(info.get_hostname().trim_end_matches('.').to_string()),
                            onvif_xaddr: st
                                .contains("onvif")
                                .then(|| format!("http://{host}:{port}/onvif/device_service")),
                            rtsp_urls: Vec::new(),
                            mac_address: None,
                            discovery_method: DiscoveryMethod::Mdns,
                            requires_auth: true,
                            discovered_at: Utc::now(),
                        });

                    if is_rtsp {
                        entry.rtsp_port = port;
                        entry.rtsp_urls.push(format!("rtsp://{host}:{port}/"));
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    let _ = daemon.shutdown();
    found.into_values().collect()
}
