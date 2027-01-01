pub mod adapters;
pub mod http_auth;

pub use adapters::{
    VendorClient, VendorProbeResult, build_vendor_default_channel, default_capabilities_for_vendor,
    parse_dahua_channel_titles,
};
pub use http_auth::{build_digest_header, md5_hex, send_authenticated};

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use rc_vision_core::{Device, DeviceCapabilities, DeviceKind, StreamTransport, VendorKind};
    use uuid::Uuid;

    #[test]
    fn digest_auth_matches_rfc_vectors_and_builds_header() {
        // RFC 1321 test vector: md5("abc") = 900150983cd24fb0d6963f7d28e17f72
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        let hdr = build_digest_header(
            "GET",
            "/ISAPI/System/deviceInfo",
            "admin",
            "pass",
            r#"Digest realm="IPCamera", nonce="dcd98b7102dd2f0e8b11d0f600bfb0c093", qop="auth""#,
        )
        .expect("build digest");
        assert!(hdr.contains(r#"username="admin""#));
        assert!(hdr.contains(r#"realm="IPCamera""#));
        assert!(hdr.contains("qop=auth"));
    }

    #[test]
    fn generic_rtsp_explicitly_reports_no_remote_playback() {
        let caps = default_capabilities_for_vendor(VendorKind::GenericRtsp);
        assert!(!caps.supports_remote_playback);
        assert!(caps.remote_playback_note.is_some());
    }

    #[test]
    fn vendor_default_channels_generate_valid_rtsp_uris() {
        let dev = Device {
            id: Uuid::new_v4(),
            name: "NVR".into(),
            host: "10.0.0.20".into(),
            http_port: 80,
            rtsp_port: 554,
            use_https: false,
            verify_tls: true,
            vendor: VendorKind::CpPlus,
            kind: DeviceKind::Nvr,
            manufacturer: None,
            model: None,
            firmware_version: None,
            serial_number: None,
            mac_address: None,
            onvif_xaddr: None,
            transport: StreamTransport::Tcp,
            building: None,
            location: None,
            department: None,
            capabilities: DeviceCapabilities::default(),
            channels: Vec::new(),
            has_saved_credentials: false,
            last_seen_at: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        let ch = build_vendor_default_channel(&dev, 3);
        assert_eq!(ch.profiles.len(), 2);
        assert_eq!(
            ch.profiles[0].rtsp_uri,
            "rtsp://10.0.0.20:554/cam/realmonitor?channel=3&subtype=0"
        );
    }

    #[test]
    fn parses_dahua_and_cp_plus_multi_channel_dvr_titles() {
        let cgi_out = "\
table.ChannelTitle[0].Name=Gate\n\
table.ChannelTitle[1].Name=Lobby\n\
table.ChannelTitle[2].Name=Backyard\n\
table.ChannelTitle[3].Name=CAM4\n";
        let map = parse_dahua_channel_titles(cgi_out);
        assert_eq!(map.len(), 4);
        assert_eq!(map.get(&1).map(String::as_str), Some("Gate"));
        assert_eq!(map.get(&3).map(String::as_str), Some("Backyard"));
    }
}
