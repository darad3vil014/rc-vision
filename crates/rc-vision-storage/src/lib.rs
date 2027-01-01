pub mod export;
pub mod repo;
pub mod schema;

pub use export::DeviceExportBundle;
pub use repo::StorageRepository;

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use rc_vision_core::{
        CameraGroup, Channel, Device, DeviceCapabilities, DeviceKind, LayoutConfig, LayoutPreset,
        StreamKind, StreamProfile, StreamTransport, VendorKind, VideoCodec,
    };
    use uuid::Uuid;

    fn sample_device() -> Device {
        let dev_id = Uuid::new_v4();
        let ch_id = Uuid::new_v4();
        Device {
            id: dev_id,
            name: "Front Gate Cam".into(),
            host: "192.168.1.55".into(),
            http_port: 80,
            rtsp_port: 554,
            use_https: false,
            verify_tls: true,
            vendor: VendorKind::Hikvision,
            kind: DeviceKind::IpCamera,
            manufacturer: Some("Hikvision".into()),
            model: Some("DS-2CD2143G2-I".into()),
            firmware_version: Some("V5.7.1".into()),
            serial_number: Some("SN12345".into()),
            mac_address: Some("00:11:22:33:44:55".into()),
            onvif_xaddr: Some("http://192.168.1.55/onvif/device_service".into()),
            transport: StreamTransport::Tcp,
            building: Some("HQ".into()),
            location: Some("Entrance".into()),
            department: Some("Security".into()),
            capabilities: DeviceCapabilities {
                supports_onvif: true,
                supports_remote_playback: true,
                ..Default::default()
            },
            channels: vec![Channel {
                id: ch_id,
                device_id: dev_id,
                channel_number: 1,
                name: "Gate 1".into(),
                enabled: true,
                profiles: vec![StreamProfile {
                    id: Uuid::new_v4(),
                    token: "Profile_1".into(),
                    name: "MainStream".into(),
                    kind: StreamKind::Main,
                    rtsp_uri: "rtsp://admin:secret@192.168.1.55:554/Streaming/Channels/101".into(),
                    codec: VideoCodec::H265,
                    width: 2560,
                    height: 1440,
                    fps: 25.0,
                    bitrate_kbps: 4096,
                    audio_enabled: true,
                }],
            }],
            has_saved_credentials: true,
            last_seen_at: Some(Utc::now()),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn device_crud_groups_favorites_and_sanitized_export() {
        let repo = StorageRepository::open_in_memory().expect("open memory db");
        let dev = sample_device();
        let ch_id = dev.channels[0].id;
        repo.upsert_device(&dev).expect("upsert");

        let found = repo.search_devices("entrance").expect("search");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].channels[0].profiles[0].codec, VideoCodec::H265);

        repo.set_favorite(ch_id, true).expect("favorite");
        assert_eq!(repo.list_favorites().expect("list favs"), vec![ch_id]);

        let grp = CameraGroup {
            id: Uuid::new_v4(),
            name: "Perimeter".into(),
            description: None,
            building: Some("HQ".into()),
            location: None,
            department: Some("Security".into()),
            channel_ids: vec![ch_id],
        };
        repo.upsert_group(&grp).expect("group");
        assert_eq!(repo.list_groups().expect("groups").len(), 1);

        let mut layout = LayoutConfig::new("Ops 2x2", LayoutPreset::Grid2x2);
        layout.slots[0].device_id = Some(dev.id);
        layout.slots[0].channel_id = Some(ch_id);
        repo.save_layout(&layout).expect("save layout");

        let bundle = repo.export_bundle().expect("export");
        let json = bundle.to_pretty_json().expect("json");
        assert!(!json.contains("secret"));
        assert!(!bundle.devices[0].has_saved_credentials);

        let imported = DeviceExportBundle::from_json(&json).expect("parse import");
        assert_eq!(imported.devices.len(), 1);
        assert_eq!(imported.layouts.len(), 1);
    }
}
