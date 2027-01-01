use gstreamer as gst;
use gstreamer::prelude::*;
use rc_vision_core::HardwareDecoderBackend;
use std::sync::Once;
use tracing::info;

static GST_INIT: Once = Once::new();

/// Initialize GStreamer once per process.
pub fn init_gstreamer() {
    GST_INIT.call_once(|| {
        if let Err(err) = gst::init() {
            tracing::error!(error = %err, "failed to initialize GStreamer");
            return;
        }
        // Support self-contained portable bundles (e.g. Windows ZIP) where plugins
        // reside in `<exe_dir>/lib/gstreamer-1.0` alongside the executable.
        if let Ok(exe_path) = std::env::current_exe()
            && let Some(exe_dir) = exe_path.parent()
        {
            let bundled_plugins = exe_dir.join("lib").join("gstreamer-1.0");
            if bundled_plugins.is_dir() {
                gst::Registry::get().scan_path(&bundled_plugins);
            }
        }
    });
}

#[derive(Debug, Clone, Default)]
pub struct DecoderCapabilities {
    pub has_va_h264: bool,
    pub has_va_h265: bool,
    pub has_vaapi_h264: bool,
    pub has_vaapi_h265: bool,
    pub has_nv_h264: bool,
    pub has_nv_h265: bool,
    pub has_sw_h264: bool,
    pub has_sw_h265: bool,
    pub has_jpeg: bool,
}

impl DecoderCapabilities {
    pub fn probe() -> Self {
        init_gstreamer();
        let has = |name: &str| gst::ElementFactory::find(name).is_some();
        Self {
            has_va_h264: has("vah264dec"),
            has_va_h265: has("vah265dec"),
            has_vaapi_h264: has("vaapih264dec"),
            has_vaapi_h265: has("vaapih265dec"),
            has_nv_h264: has("nvh264dec"),
            has_nv_h265: has("nvh265dec"),
            has_sw_h264: has("avdec_h264") || has("openh264dec"),
            has_sw_h265: has("avdec_h265"),
            has_jpeg: has("jpegdec") || has("vajpegdec"),
        }
    }

    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.has_va_h264 || self.has_vaapi_h264 {
            parts.push("VA-API (H.264/H.265)");
        }
        if self.has_nv_h264 || self.has_nv_h265 {
            parts.push("NVDEC");
        }
        if self.has_sw_h264 {
            parts.push("Software (libav/OpenH264)");
        }
        if parts.is_empty() {
            "No decoders found".to_string()
        } else {
            parts.join(", ")
        }
    }
}

/// Apply GStreamer element rank overrides matching the selected hardware backend preference.
pub fn configure_decoder_ranks(backend: HardwareDecoderBackend) {
    init_gstreamer();
    let set_rank = |name: &str, rank: gst::Rank| {
        if let Some(factory) = gst::ElementFactory::find(name) {
            factory.set_rank(rank);
        }
    };

    match backend {
        HardwareDecoderBackend::Auto => {
            set_rank("vah264dec", gst::Rank::PRIMARY + 20);
            set_rank("vah265dec", gst::Rank::PRIMARY + 20);
            set_rank("vaapih264dec", gst::Rank::PRIMARY + 10);
            set_rank("vaapih265dec", gst::Rank::PRIMARY + 10);
            set_rank("nvh264dec", gst::Rank::PRIMARY + 20);
            set_rank("nvh265dec", gst::Rank::PRIMARY + 20);
            set_rank("avdec_h264", gst::Rank::SECONDARY);
            set_rank("avdec_h265", gst::Rank::SECONDARY);
        }
        HardwareDecoderBackend::VaApi => {
            set_rank("vah264dec", gst::Rank::PRIMARY + 50);
            set_rank("vah265dec", gst::Rank::PRIMARY + 50);
            set_rank("vaapih264dec", gst::Rank::PRIMARY + 40);
            set_rank("vaapih265dec", gst::Rank::PRIMARY + 40);
            set_rank("nvh264dec", gst::Rank::MARGINAL);
            set_rank("nvh265dec", gst::Rank::MARGINAL);
        }
        HardwareDecoderBackend::Nvdec => {
            set_rank("nvh264dec", gst::Rank::PRIMARY + 50);
            set_rank("nvh265dec", gst::Rank::PRIMARY + 50);
            set_rank("vah264dec", gst::Rank::MARGINAL);
            set_rank("vah265dec", gst::Rank::MARGINAL);
        }
        HardwareDecoderBackend::Software => {
            set_rank("vah264dec", gst::Rank::NONE);
            set_rank("vah265dec", gst::Rank::NONE);
            set_rank("vaapih264dec", gst::Rank::NONE);
            set_rank("vaapih265dec", gst::Rank::NONE);
            set_rank("nvh264dec", gst::Rank::NONE);
            set_rank("nvh265dec", gst::Rank::NONE);
            set_rank("avdec_h264", gst::Rank::PRIMARY + 30);
            set_rank("avdec_h265", gst::Rank::PRIMARY + 30);
            set_rank("openh264dec", gst::Rank::PRIMARY + 10);
        }
    }
    info!(?backend, "configured GStreamer decoder priority ranks");
}
