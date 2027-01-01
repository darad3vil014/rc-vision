pub mod frame;
pub mod pipeline;
pub mod probe;
pub mod replay_buffer;

pub use frame::{ColorMatrix, ColorRange, FrameSlot, PixelFormat, VideoFrame, save_snapshot};
pub use pipeline::{MediaStream, StreamConfig, StreamStats, StreamStatus};
pub use probe::{DecoderCapabilities, configure_decoder_ranks, init_gstreamer};
pub use replay_buffer::{InstantReplayBuffer, ReplayBufferedFrame};

#[cfg(test)]
mod tests {
    use super::*;
    use rc_vision_core::{HardwareDecoderBackend, SnapshotFormat, StreamTransport};
    use tempfile::TempDir;

    #[test]
    fn gstreamer_decoder_probe_and_videotestsrc_stream_capture() {
        let caps = DecoderCapabilities::probe();
        assert!(caps.has_sw_h264 || caps.has_va_h264 || caps.has_vaapi_h264);

        let slot = FrameSlot::new();
        let stream = MediaStream::start(
            StreamConfig {
                uri: "videotestsrc://smpte".into(),
                credentials: None,
                transport: StreamTransport::Auto,
                hw_backend: HardwareDecoderBackend::Auto,
                adaptive_jitter_ms: 100,
                audio_enabled: false,
                connection_timeout_ms: 3000,
                max_reconnect_backoff_secs: 5,
                instant_replay_secs: 15,
                startup_delay_ms: 0,
            },
            slot.clone(),
        );

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            if slot.snapshot().is_some() && stream.replay_buffer().frame_count() >= 3 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }

        let frame = slot.snapshot().expect("decoded frame from videotestsrc");
        assert_eq!(frame.width, 1280);
        assert_eq!(frame.height, 720);
        assert!(stream.replay_buffer().frame_count() >= 1);

        let dir = TempDir::new().expect("tempdir");
        let png_path = dir.path().join("snap.png");
        let jpg_path = dir.path().join("snap.jpg");
        save_snapshot(&frame, &png_path, SnapshotFormat::Png).expect("save png");
        save_snapshot(&frame, &jpg_path, SnapshotFormat::Jpeg).expect("save jpg");
        assert!(std::fs::metadata(&png_path).unwrap().len() > 100);
        assert!(std::fs::metadata(&jpg_path).unwrap().len() > 100);
    }
}
