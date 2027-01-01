pub mod interfaces;
pub mod mdns;
pub mod scanner;
pub mod simulator;
pub mod ws_discovery;

pub use interfaces::{LocalSubnet, enumerate_local_subnets};
pub use scanner::{
    DiscoveryOptions, is_local_lan_host, match_rediscovered_ip, probe_and_build_device,
    probe_and_build_device_with_creds, reprobe_existing_device, resize_device_channels,
    run_discovery, scan_local_subnets,
};
pub use simulator::SimulatedOnvifCamera;
pub use ws_discovery::parse_probe_match_xml;

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use rc_vision_core::{DeviceCredentials, RcError, StreamTransport, VendorKind};
    use rc_vision_onvif::OnvifClient;
    use std::net::{IpAddr, Ipv4Addr};
    use uuid::Uuid;

    #[test]
    fn parses_ws_discovery_probe_match() {
        let xml = r#"
        <e:Envelope xmlns:e="http://www.w3.org/2003/05/soap-envelope" xmlns:d="http://schemas.xmlsoap.org/ws/2005/04/discovery">
          <e:Body>
            <d:ProbeMatches>
              <d:ProbeMatch>
                <d:Types>dn:NetworkVideoTransmitter</d:Types>
                <d:Scopes>onvif://www.onvif.org/name/FrontDoor onvif://www.onvif.org/hardware/DH-IPC-HFW onvif://www.onvif.org/manufacturer/Dahua</d:Scopes>
                <d:XAddrs>http://192.168.10.22:8080/onvif/device_service</d:XAddrs>
              </d:ProbeMatch>
            </d:ProbeMatches>
          </e:Body>
        </e:Envelope>"#;

        let dev = parse_probe_match_xml(xml, IpAddr::V4(Ipv4Addr::new(192, 168, 10, 22)))
            .expect("parsed");
        assert_eq!(dev.host, "192.168.10.22");
        assert_eq!(dev.http_port, 8080);
        assert_eq!(dev.vendor, VendorKind::Dahua);
        assert_eq!(dev.name.as_deref(), Some("FrontDoor"));
    }

    #[tokio::test]
    async fn simulated_onvif_camera_enforces_auth_and_exposes_profiles_and_profile_g() {
        let sim = SimulatedOnvifCamera::start("admin", "CamPass99", 8554)
            .await
            .expect("start simulator");

        // 1. Unauthenticated request must return AuthRequired (never guesses passwords).
        let unauth_err = probe_and_build_device(
            &sim.xaddr(),
            None,
            None,
            None,
            Some(8554),
            true,
            StreamTransport::Tcp,
            None,
            2000,
        )
        .await
        .expect_err("must require auth");
        assert!(matches!(unauth_err, RcError::AuthRequired { .. }));

        // 2. Wrong credentials must return AuthFailed.
        let bad_creds = DeviceCredentials::new("admin", "wrong");
        let bad_err = probe_and_build_device(
            &sim.xaddr(),
            None,
            None,
            None,
            Some(8554),
            true,
            StreamTransport::Tcp,
            Some(&bad_creds),
            2000,
        )
        .await
        .expect_err("must reject bad creds");
        assert!(matches!(bad_err, RcError::AuthFailed { .. }));

        // 3. Valid credentials onboard device, profiles, and Profile G playback capability.
        let good_creds = DeviceCredentials::new("admin", "CamPass99");
        let device = probe_and_build_device(
            &sim.xaddr(),
            None,
            None,
            None,
            Some(8554),
            true,
            StreamTransport::Tcp,
            Some(&good_creds),
            2000,
        )
        .await
        .expect("onboard camera");

        assert_eq!(device.vendor, VendorKind::Hikvision);
        assert_eq!(device.model.as_deref(), Some("DS-2CD2143-SIM"));
        assert!(device.capabilities.supports_profile_g);
        assert!(device.capabilities.supports_remote_playback);
        assert_eq!(device.channels.len(), 1);
        assert_eq!(device.channels[0].profiles.len(), 2);
        assert_eq!(
            device.channels[0].profiles[0].rtsp_uri,
            "rtsp://127.0.0.1:8554/main"
        );

        // 4. Profile G recording search returns replay URI.
        let client = OnvifClient::new(2000, true).expect("client");
        let base = sim.base_url();
        let segs = client
            .search_profile_g_recordings(
                &format!("{base}/onvif/search_service"),
                &format!("{base}/onvif/replay_service"),
                device.id,
                Uuid::new_v4(),
                Utc.with_ymd_and_hms(2026, 12, 29, 9, 0, 0).unwrap(),
                Utc.with_ymd_and_hms(2026, 12, 29, 11, 0, 0).unwrap(),
                Some(&good_creds),
            )
            .await
            .expect("search profile g");
        assert_eq!(segs.len(), 1);
        assert_eq!(
            segs[0].remote_uri.as_deref(),
            Some("rtsp://127.0.0.1:8554/replay/rec_001")
        );
    }

    #[test]
    fn resize_device_channels_expands_dvr_to_multi_channel() {
        let mut dev = rc_vision_core::Device {
            id: Uuid::new_v4(),
            name: "4ch DVR".into(),
            host: "192.168.1.200".into(),
            http_port: 80,
            rtsp_port: 554,
            use_https: false,
            verify_tls: true,
            vendor: VendorKind::CpPlus,
            kind: rc_vision_core::DeviceKind::IpCamera,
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
            capabilities: rc_vision_core::DeviceCapabilities::default(),
            channels: Vec::new(),
            has_saved_credentials: false,
            last_seen_at: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        resize_device_channels(&mut dev, 4);
        assert_eq!(dev.channels.len(), 4);
        assert_eq!(dev.kind, rc_vision_core::DeviceKind::Dvr);
        assert_eq!(
            dev.channels[2].profiles[0].rtsp_uri,
            "rtsp://192.168.1.200:554/cam/realmonitor?channel=3&subtype=0"
        );
    }

    #[tokio::test]
    async fn onvif_handles_http_401_digest_challenge_with_valid_credentials() {
        let sim = SimulatedOnvifCamera::start_with_http_digest("admin", "DvrPass42", 8554)
            .await
            .expect("start digest simulator");

        let creds = DeviceCredentials::new("admin", "DvrPass42");
        let dev = probe_and_build_device(
            &sim.xaddr(),
            None,
            None,
            None,
            Some(8554),
            true,
            StreamTransport::Tcp,
            Some(&creds),
            2000,
        )
        .await
        .expect("must succeed after answering HTTP 401 Digest challenge");

        assert_eq!(dev.model.as_deref(), Some("DS-2CD2143-SIM"));
        assert_eq!(dev.channels.len(), 1);
    }
}
