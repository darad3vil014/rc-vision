pub mod device;
pub mod digest;
pub mod error;
pub mod layout;
pub mod media;
pub mod security;

pub use device::*;
pub use digest::{build_digest_header, md5_hex, sha256_hex};
pub use error::*;
pub use layout::*;
pub use media::*;
pub use security::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_text_is_redacted_in_debug_and_display() {
        let secret = SecretText::new("SuperSecret123!");
        assert_eq!(format!("{secret:?}"), "<redacted>");
        assert_eq!(format!("{secret}"), "<redacted>");
        let creds = DeviceCredentials::new("admin", "SuperSecret123!");
        let dbg = format!("{creds:?}");
        assert!(dbg.contains("admin"));
        assert!(!dbg.contains("SuperSecret123!"));
    }

    #[test]
    fn vendor_inference_recognizes_supported_brands() {
        assert_eq!(
            VendorKind::infer_from_text("HIKVISION DS-2CD2143"),
            VendorKind::Hikvision
        );
        assert_eq!(
            VendorKind::infer_from_text("Dahua DH-IPC-HDW"),
            VendorKind::Dahua
        );
        assert_eq!(
            VendorKind::infer_from_text("CP PLUS CP-UNC"),
            VendorKind::CpPlus
        );
        assert_eq!(
            VendorKind::infer_from_text("HiLook IPC-T220"),
            VendorKind::HiLook
        );
        assert_eq!(
            VendorKind::infer_from_text("Uniview IPC2124"),
            VendorKind::Uniview
        );
        assert_eq!(
            VendorKind::infer_from_text("AXIS P3265-LVE"),
            VendorKind::Axis
        );
        assert_eq!(
            VendorKind::infer_from_text("Reolink RLC-810A"),
            VendorKind::Reolink
        );
        assert_eq!(
            VendorKind::infer_from_text("BOSCH FLEXIDOME"),
            VendorKind::Bosch
        );
    }

    #[test]
    fn layout_resize_and_adaptive_stream_selection() {
        let mut layout = LayoutConfig::new("Default", LayoutPreset::Grid2x2);
        assert_eq!(layout.slots.len(), 4);
        assert_eq!(
            layout.slots[0].effective_stream_kind(false),
            StreamKind::Sub
        );
        assert_eq!(
            layout.slots[0].effective_stream_kind(true),
            StreamKind::Main
        );

        layout.slots[0].stream_override = Some(StreamKind::Main);
        assert_eq!(
            layout.slots[0].effective_stream_kind(false),
            StreamKind::Main
        );

        layout.resize_for_preset(LayoutPreset::Grid4x4);
        assert_eq!(layout.slots.len(), 16);
    }
}
