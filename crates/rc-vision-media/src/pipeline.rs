use crate::frame::{ColorMatrix, ColorRange, FrameSlot, PixelFormat, VideoFrame};
use crate::probe::init_gstreamer;
use crate::replay_buffer::InstantReplayBuffer;
use chrono::{DateTime, Utc};
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use gstreamer_rtsp::RTSPLowerTrans;
use gstreamer_video as gst_video;
use gstreamer_video::prelude::*;
use rc_vision_core::{
    DeviceCredentials, HardwareDecoderBackend, RcError, RcResult, StreamTransport, VideoCodec,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tracing::{info, warn};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamStatus {
    Idle,
    Connecting,
    Playing,
    Reconnecting { attempt: u32, reason: String },
    Error(String),
}

#[derive(Debug, Clone, Default)]
pub struct StreamStats {
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub bitrate_kbps: u32,
    pub latency_ms: u32,
    pub packet_loss_pct: f32,
    pub decoder_backend: String,
    pub codec: String,
    pub frames_decoded: u64,
    pub recording_active: bool,
    pub recording_path: Option<PathBuf>,
    pub last_connected_at: Option<DateTime<Utc>>,
}

#[derive(Clone)]
pub struct StreamConfig {
    pub uri: String,
    pub credentials: Option<DeviceCredentials>,
    pub transport: StreamTransport,
    pub hw_backend: HardwareDecoderBackend,
    pub adaptive_jitter_ms: u32,
    pub audio_enabled: bool,
    pub connection_timeout_ms: u64,
    pub max_reconnect_backoff_secs: u64,
    pub instant_replay_secs: u64,
    pub startup_delay_ms: u64,
}

/// Manages a live RTSP / videotestsrc / local media GStreamer pipeline on a background thread
/// with automatic reconnection, optional lossless local recording, audio control, and instant replay.
pub struct MediaStream {
    config: Arc<Mutex<StreamConfig>>,
    frame_slot: FrameSlot,
    replay_buffer: InstantReplayBuffer,
    status: Arc<Mutex<StreamStatus>>,
    stats: Arc<Mutex<StreamStats>>,
    stop_flag: Arc<AtomicBool>,
    restart_flag: Arc<AtomicBool>,
    audio_enabled: Arc<AtomicBool>,
    recording_cmd: Arc<Mutex<Option<RecordingCommand>>>,
    worker: Option<JoinHandle<()>>,
}

enum RecordingCommand {
    Start(PathBuf),
    Stop,
}

impl MediaStream {
    pub fn start(config: StreamConfig, frame_slot: FrameSlot) -> Self {
        init_gstreamer();

        let replay_buffer = InstantReplayBuffer::new(config.instant_replay_secs, 64);
        let audio_flag = Arc::new(AtomicBool::new(config.audio_enabled));
        let status = Arc::new(Mutex::new(StreamStatus::Connecting));
        let stats = Arc::new(Mutex::new(StreamStats::default()));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let restart_flag = Arc::new(AtomicBool::new(false));
        let recording_cmd = Arc::new(Mutex::new(None));
        let config_arc = Arc::new(Mutex::new(config));

        let worker = {
            let config_arc = Arc::clone(&config_arc);
            let frame_slot = frame_slot.clone();
            let replay_buffer = replay_buffer.clone();
            let status = Arc::clone(&status);
            let stats = Arc::clone(&stats);
            let stop_flag = Arc::clone(&stop_flag);
            let restart_flag = Arc::clone(&restart_flag);
            let audio_flag = Arc::clone(&audio_flag);
            let recording_cmd = Arc::clone(&recording_cmd);

            std::thread::Builder::new()
                .name("rc-media-stream".into())
                .spawn(move || {
                    stream_worker_loop(
                        config_arc,
                        frame_slot,
                        replay_buffer,
                        status,
                        stats,
                        stop_flag,
                        restart_flag,
                        audio_flag,
                        recording_cmd,
                    );
                })
                .expect("spawn media worker thread")
        };

        Self {
            config: config_arc,
            frame_slot,
            replay_buffer,
            status,
            stats,
            stop_flag,
            restart_flag,
            audio_enabled: audio_flag,
            recording_cmd,
            worker: Some(worker),
        }
    }

    pub fn frame_slot(&self) -> &FrameSlot {
        &self.frame_slot
    }

    pub fn replay_buffer(&self) -> &InstantReplayBuffer {
        &self.replay_buffer
    }

    pub fn status(&self) -> StreamStatus {
        self.status
            .lock()
            .map(|g| g.clone())
            .unwrap_or(StreamStatus::Idle)
    }

    pub fn stats(&self) -> StreamStats {
        self.stats.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn current_uri(&self) -> String {
        self.config
            .lock()
            .map(|g| g.uri.clone())
            .unwrap_or_default()
    }

    pub fn set_audio_enabled(&self, enabled: bool) {
        self.audio_enabled.store(enabled, Ordering::Release);
        if let Ok(mut g) = self.config.lock() {
            g.audio_enabled = enabled;
        }
    }

    /// Dynamically switch stream URI (e.g., Sub <-> Main stream) without tearing down the slot object.
    pub fn switch_uri(&self, new_uri: String, transport: StreamTransport) {
        if let Ok(mut g) = self.config.lock() {
            if g.uri == new_uri && g.transport == transport {
                return;
            }
            g.uri = new_uri;
            g.transport = transport;
        }
        self.restart_flag.store(true, Ordering::Release);
    }

    pub fn start_recording(&self, output_path: PathBuf) {
        if let Ok(mut g) = self.recording_cmd.lock() {
            *g = Some(RecordingCommand::Start(output_path));
        }
    }

    pub fn stop_recording(&self) {
        if let Ok(mut g) = self.recording_cmd.lock() {
            *g = Some(RecordingCommand::Stop);
        }
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for MediaStream {
    fn drop(&mut self) {
        self.stop();
    }
}

#[allow(clippy::too_many_arguments)]
fn stream_worker_loop(
    config_arc: Arc<Mutex<StreamConfig>>,
    frame_slot: FrameSlot,
    replay_buffer: InstantReplayBuffer,
    status: Arc<Mutex<StreamStatus>>,
    stats: Arc<Mutex<StreamStats>>,
    stop_flag: Arc<AtomicBool>,
    restart_flag: Arc<AtomicBool>,
    audio_flag: Arc<AtomicBool>,
    recording_cmd: Arc<Mutex<Option<RecordingCommand>>>,
) {
    let mut attempt: u32 = 0;

    if let Ok(g) = config_arc.lock()
        && g.startup_delay_ms > 0
    {
        let delay = Duration::from_millis(g.startup_delay_ms.min(4000));
        let deadline = Instant::now() + delay;
        while Instant::now() < deadline && !stop_flag.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    while !stop_flag.load(Ordering::Acquire) {
        restart_flag.store(false, Ordering::Release);
        let cfg = match config_arc.lock() {
            Ok(g) => g.clone(),
            Err(_) => break,
        };

        if let Ok(mut st) = status.lock() {
            *st = if attempt == 0 {
                StreamStatus::Connecting
            } else {
                StreamStatus::Reconnecting {
                    attempt,
                    reason: "reconnecting stream".into(),
                }
            };
        }

        let outcome = run_single_pipeline(
            &cfg,
            &frame_slot,
            &replay_buffer,
            &status,
            &stats,
            &stop_flag,
            &restart_flag,
            &audio_flag,
            &recording_cmd,
        );

        if stop_flag.load(Ordering::Acquire) {
            break;
        }
        if restart_flag.load(Ordering::Acquire) {
            attempt = 0;
            continue;
        }

        match outcome {
            Ok(()) => {
                // Clean EOS (e.g., finite clip or camera closed connection) -> reconnect if RTSP.
                attempt = attempt.saturating_add(1);
            }
            Err(err) => {
                attempt = attempt.saturating_add(1);
                if let Ok(mut st) = status.lock() {
                    *st = StreamStatus::Reconnecting {
                        attempt,
                        reason: err.to_string(),
                    };
                }
                if let Ok(mut s) = stats.lock() {
                    s.recording_active = false;
                    s.recording_path = None;
                }
            }
        }

        // Exponential backoff capped at max_reconnect_backoff_secs.
        let exp_secs = 2u64.saturating_pow((attempt.saturating_sub(1)).min(5));
        let wait_secs = exp_secs.min(cfg.max_reconnect_backoff_secs.max(2));
        let sleep_until = Instant::now() + Duration::from_secs(wait_secs);
        while Instant::now() < sleep_until {
            if stop_flag.load(Ordering::Acquire) || restart_flag.load(Ordering::Acquire) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    if let Ok(mut st) = status.lock() {
        *st = StreamStatus::Idle;
    }
}

#[allow(clippy::too_many_arguments)]
fn run_single_pipeline(
    cfg: &StreamConfig,
    frame_slot: &FrameSlot,
    replay_buffer: &InstantReplayBuffer,
    status: &Arc<Mutex<StreamStatus>>,
    stats: &Arc<Mutex<StreamStats>>,
    stop_flag: &AtomicBool,
    restart_flag: &AtomicBool,
    audio_flag: &AtomicBool,
    recording_cmd: &Mutex<Option<RecordingCommand>>,
) -> RcResult<()> {
    let pipeline = gst::Pipeline::new();
    let appsink = gst_app::AppSink::builder()
        .caps(
            &gst_video::VideoCapsBuilder::new()
                .format_list([
                    gst_video::VideoFormat::Nv12,
                    gst_video::VideoFormat::I420,
                    gst_video::VideoFormat::Rgba,
                ])
                .build(),
        )
        .max_buffers(2)
        .drop(true)
        .sync(false)
        .build();

    let seq = Arc::new(AtomicU64::new(0));
    let frame_count_window = Arc::new(AtomicU64::new(0));
    let bytes_window = Arc::new(AtomicU64::new(0));
    let stats_cb = Arc::clone(stats);
    let slot_cb = frame_slot.clone();
    let replay_cb = replay_buffer.clone();
    let status_cb = Arc::clone(status);
    let seq_cb = Arc::clone(&seq);
    let fc_cb = Arc::clone(&frame_count_window);

    appsink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
                let caps = sample.caps().ok_or(gst::FlowError::Error)?;
                let vinfo = gst_video::VideoInfo::from_caps(caps)
                    .map_err(|_| gst::FlowError::NotNegotiated)?;

                let vframe = gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, &vinfo)
                    .map_err(|_| gst::FlowError::Error)?;

                let format = match vinfo.format() {
                    gst_video::VideoFormat::Nv12 => PixelFormat::Nv12,
                    gst_video::VideoFormat::I420 => PixelFormat::I420,
                    _ => PixelFormat::Rgba,
                };

                let width = vinfo.width();
                let height = vinfo.height();
                let colorimetry = vinfo.colorimetry();
                let color_matrix = match colorimetry.matrix() {
                    gst_video::VideoColorMatrix::Bt601
                    | gst_video::VideoColorMatrix::Fcc
                    | gst_video::VideoColorMatrix::Smpte240m => ColorMatrix::Bt601,
                    gst_video::VideoColorMatrix::Bt2020 => ColorMatrix::Bt2020,
                    gst_video::VideoColorMatrix::Bt709 => ColorMatrix::Bt709,
                    _ => {
                        if height >= 720 {
                            ColorMatrix::Bt709
                        } else {
                            ColorMatrix::Bt601
                        }
                    }
                };
                let color_range = match colorimetry.range() {
                    gst_video::VideoColorRange::Range0_255 => ColorRange::Full,
                    _ => ColorRange::Limited,
                };
                let n_planes = vframe.n_planes() as usize;
                let mut plane_strides = [0u32; 3];
                let mut plane_offsets = [0usize; 3];
                let mut packed = Vec::new();

                for p in 0..n_planes.min(3) {
                    let stride = vframe.plane_stride()[p] as usize;
                    let data = vframe
                        .plane_data(p as u32)
                        .map_err(|_| gst::FlowError::Error)?;
                    plane_strides[p] = stride as u32;
                    plane_offsets[p] = packed.len();
                    packed.extend_from_slice(data);
                }

                let cur_seq = seq_cb.fetch_add(1, Ordering::Relaxed) + 1;
                fc_cb.fetch_add(1, Ordering::Relaxed);
                let frame = Arc::new(VideoFrame {
                    width,
                    height,
                    format,
                    color_matrix,
                    color_range,
                    plane_strides,
                    plane_offsets,
                    data: packed,
                    pts_ns: buffer.pts().map(|p| p.nseconds()).unwrap_or(0),
                    sequence: cur_seq,
                });

                slot_cb.publish(Arc::clone(&frame));
                replay_cb.push(frame);

                if let Ok(mut st) = status_cb.lock() {
                    *st = StreamStatus::Playing;
                }
                if let Ok(mut s) = stats_cb.lock() {
                    s.width = width;
                    s.height = height;
                    s.frames_decoded = cur_seq;
                    s.last_connected_at = Some(Utc::now());
                }
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );

    let mut recorder: Option<LosslessRecorder> = None;
    let audio_vol_holder = Arc::new(Mutex::new(None::<gst::Element>));

    if let Some(pattern) = cfg.uri.strip_prefix("videotestsrc://") {
        let src = gst::ElementFactory::make("videotestsrc")
            .property("is-live", true)
            .property_from_str(
                "pattern",
                if pattern.is_empty() { "smpte" } else { pattern },
            )
            .build()
            .map_err(|e| RcError::Media(format!("videotestsrc error: {e}")))?;
        let capsfilter = gst::ElementFactory::make("capsfilter")
            .property(
                "caps",
                gst_video::VideoCapsBuilder::new()
                    .width(1280)
                    .height(720)
                    .framerate(gst::Fraction::new(25, 1))
                    .build(),
            )
            .build()
            .map_err(|e| RcError::Media(format!("capsfilter error: {e}")))?;
        let convert = gst::ElementFactory::make("videoconvert")
            .build()
            .map_err(|e| RcError::Media(format!("videoconvert error: {e}")))?;
        pipeline
            .add_many([&src, &capsfilter, &convert, appsink.upcast_ref()])
            .map_err(|e| RcError::Media(format!("pipeline add error: {e}")))?;
        gst::Element::link_many([&src, &capsfilter, &convert, appsink.upcast_ref()])
            .map_err(|e| RcError::Media(format!("pipeline link error: {e}")))?;
        if let Ok(mut s) = stats.lock() {
            s.decoder_backend = "Simulated Test Pattern".into();
            s.codec = "Raw Video".into();
        }
    } else if cfg.uri.starts_with("rtsp://") {
        let safe_uri = redact_rtsp_uri(&cfg.uri);
        info!(uri = %safe_uri, transport = ?cfg.transport, "connecting RTSP stream");
        let drop_on_latency = matches!(cfg.transport, StreamTransport::Udp);
        let rtspsrc = gst::ElementFactory::make("rtspsrc")
            .property("location", &cfg.uri)
            .property("latency", cfg.adaptive_jitter_ms.max(150))
            .property("timeout", 5_000_000u64)
            .property("tcp-timeout", cfg.connection_timeout_ms.max(15_000) * 1000)
            // Keep compressed TCP GOP packets intact to avoid H.264/H.265 macroblocking;
            // appsink cleanly drops complete decoded frames when behind.
            .property("drop-on-latency", drop_on_latency)
            .build()
            .map_err(|e| RcError::Media(format!("rtspsrc error: {e}")))?;

        match cfg.transport {
            // Default Auto directly to RTSP-over-TCP to avoid UDP->TCP SETUP drops on DVRs.
            StreamTransport::Auto | StreamTransport::Tcp => {
                rtspsrc.set_property("protocols", RTSPLowerTrans::TCP);
            }
            StreamTransport::Udp => {
                rtspsrc.set_property("protocols", RTSPLowerTrans::UDP | RTSPLowerTrans::UDP_MCAST);
            }
        }

        if let Some(creds) = &cfg.credentials {
            rtspsrc.set_property("user-id", &creds.username);
            rtspsrc.set_property("user-pw", creds.password.expose());
        }

        let decodebin = gst::ElementFactory::make("decodebin")
            .build()
            .map_err(|e| RcError::Media(format!("decodebin error: {e}")))?;
        let convert = gst::ElementFactory::make("videoconvert")
            .build()
            .map_err(|e| RcError::Media(format!("videoconvert error: {e}")))?;

        pipeline
            .add_many([&rtspsrc, &decodebin, &convert, appsink.upcast_ref()])
            .map_err(|e| RcError::Media(format!("pipeline add error: {e}")))?;
        convert
            .link(appsink.upcast_ref::<gst::Element>())
            .map_err(|e| RcError::Media(format!("convert->appsink link error: {e}")))?;

        let bytes_cb = Arc::clone(&bytes_window);
        let stats_pad_cb = Arc::clone(stats);
        let pipeline_weak = pipeline.downgrade();
        let decodebin_weak = decodebin.downgrade();
        let convert_weak = convert.downgrade();

        // Optional audio branch elements created lazily when an audio pad appears.
        let audio_vol_cb = Arc::clone(&audio_vol_holder);
        let audio_init_muted = !audio_flag.load(Ordering::Acquire);

        rtspsrc.connect_pad_added(move |_src, src_pad| {
            let Some(caps) = src_pad.current_caps() else {
                return;
            };
            let Some(s) = caps.structure(0) else {
                return;
            };
            let media = s.get::<&str>("media").unwrap_or_default();
            let encoding = s
                .get::<&str>("encoding-name")
                .unwrap_or_default()
                .to_string();

            // Count incoming RTP bytes for live bitrate calculation.
            let bytes_inner = Arc::clone(&bytes_cb);
            src_pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
                if let Some(gst::PadProbeData::Buffer(ref buf)) = info.data {
                    bytes_inner.fetch_add(buf.size() as u64, Ordering::Relaxed);
                }
                gst::PadProbeReturn::Ok
            });

            if media == "video" {
                if let Ok(mut st) = stats_pad_cb.lock() {
                    st.codec = VideoCodec::from_encoding_str(&encoding)
                        .display_name()
                        .to_string();
                }
                if let Some(db) = decodebin_weak.upgrade()
                    && let Some(sink_pad) = db.static_pad("sink")
                    && !sink_pad.is_linked()
                {
                    let _ = src_pad.link(&sink_pad);
                }
            } else if media == "audio"
                && let Some(pl) = pipeline_weak.upgrade()
                && let (Ok(db_a), Ok(ac), Ok(ar), Ok(vol), Ok(asink)) = (
                    gst::ElementFactory::make("decodebin").build(),
                    gst::ElementFactory::make("audioconvert").build(),
                    gst::ElementFactory::make("audioresample").build(),
                    gst::ElementFactory::make("volume")
                        .property("mute", audio_init_muted)
                        .build(),
                    gst::ElementFactory::make("autoaudiosink")
                        .property("sync", false)
                        .build(),
                )
                && pl.add_many([&db_a, &ac, &ar, &vol, &asink]).is_ok()
            {
                let _ = gst::Element::link_many([&ac, &ar, &vol, &asink]);
                let ac_weak = ac.downgrade();
                db_a.connect_pad_added(move |_, apad| {
                    if let Some(ac_el) = ac_weak.upgrade()
                        && let Some(sp) = ac_el.static_pad("sink")
                        && !sp.is_linked()
                    {
                        let _ = apad.link(&sp);
                    }
                });
                for el in [&db_a, &ac, &ar, &vol, &asink] {
                    let _ = el.sync_state_with_parent();
                }
                if let Some(sp) = db_a.static_pad("sink") {
                    let _ = src_pad.link(&sp);
                }
                if let Ok(mut g) = audio_vol_cb.lock() {
                    *g = Some(vol);
                }
            }
        });

        let stats_dec_cb = Arc::clone(stats);
        decodebin.connect_pad_added(move |_db, pad| {
            let Some(conv) = convert_weak.upgrade() else {
                return;
            };
            if let Some(sp) = conv.static_pad("sink")
                && !sp.is_linked()
                && pad.link(&sp).is_ok()
            {
                // Identify actual decoder factory selected by decodebin.
                if let Some(peer) = pad.parent_element() {
                    let name = peer
                        .factory()
                        .map(|f| f.name().to_string())
                        .unwrap_or_else(|| "decodebin".into());
                    if let Ok(mut s) = stats_dec_cb.lock() {
                        s.decoder_backend = name;
                    }
                }
            }
        });
    } else {
        // Local file / playbin URI fallback (playback clips).
        let uridecode = gst::ElementFactory::make("uridecodebin")
            .property("uri", &cfg.uri)
            .build()
            .map_err(|e| RcError::Media(format!("uridecodebin error: {e}")))?;
        let convert = gst::ElementFactory::make("videoconvert")
            .build()
            .map_err(|e| RcError::Media(format!("videoconvert error: {e}")))?;
        pipeline
            .add_many([&uridecode, &convert, appsink.upcast_ref()])
            .map_err(|e| RcError::Media(format!("pipeline add error: {e}")))?;
        convert
            .link(appsink.upcast_ref::<gst::Element>())
            .map_err(|e| RcError::Media(format!("convert->appsink link error: {e}")))?;
        let conv_weak = convert.downgrade();
        uridecode.connect_pad_added(move |_, pad| {
            if let Some(c) = conv_weak.upgrade()
                && let Some(sp) = c.static_pad("sink")
                && !sp.is_linked()
            {
                let _ = pad.link(&sp);
            }
        });
    }

    pipeline
        .set_state(gst::State::Playing)
        .map_err(|e| RcError::Media(format!("failed to start GStreamer pipeline: {e}")))?;

    let bus = pipeline
        .bus()
        .ok_or_else(|| RcError::Media("pipeline missing message bus".into()))?;

    let mut last_rate_tick = Instant::now();
    let connect_started = Instant::now();
    let mut first_frame_seen = false;

    let result: RcResult<()> = loop {
        if stop_flag.load(Ordering::Acquire) || restart_flag.load(Ordering::Acquire) {
            break Ok(());
        }

        // Update live audio mute state if audio pipeline exists.
        if let Ok(g) = audio_vol_holder.lock()
            && let Some(ref vol) = *g
        {
            let muted = !audio_flag.load(Ordering::Acquire);
            vol.set_property("mute", muted);
        }

        // Handle start/stop local recording commands (separate lossless remux pipeline so live view never drops).
        if let Ok(mut cmd_guard) = recording_cmd.lock()
            && let Some(cmd) = cmd_guard.take()
        {
            match cmd {
                RecordingCommand::Start(path) => {
                    if let Some(mut old) = recorder.take() {
                        old.stop();
                    }
                    match LosslessRecorder::start(cfg, path.clone()) {
                        Ok(rec) => {
                            recorder = Some(rec);
                            if let Ok(mut s) = stats.lock() {
                                s.recording_active = true;
                                s.recording_path = Some(path);
                            }
                        }
                        Err(err) => {
                            warn!(error = %err, "failed to start local recording");
                        }
                    }
                }
                RecordingCommand::Stop => {
                    if let Some(mut rec) = recorder.take() {
                        rec.stop();
                    }
                    if let Ok(mut s) = stats.lock() {
                        s.recording_active = false;
                        s.recording_path = None;
                    }
                }
            }
        }

        if let Some(msg) = bus.timed_pop(gst::ClockTime::from_mseconds(80)) {
            use gst::MessageView;
            match msg.view() {
                MessageView::Error(err) => {
                    let msg_txt = err.error().to_string();
                    let safe_uri = redact_rtsp_uri(&cfg.uri);
                    warn!(uri = %safe_uri, error = %msg_txt, debug = ?err.debug(), "GStreamer pipeline error");
                    break Err(RcError::Media(msg_txt));
                }
                MessageView::Eos(..) => {
                    info!("GStreamer pipeline reached EOS");
                    break Ok(());
                }
                _ => {}
            }
        }

        let elapsed = last_rate_tick.elapsed();
        if elapsed >= Duration::from_secs(1) {
            let secs = elapsed.as_secs_f32().max(0.1);
            let frames = frame_count_window.swap(0, Ordering::Relaxed);
            let bytes = bytes_window.swap(0, Ordering::Relaxed);
            if frames > 0 {
                first_frame_seen = true;
            }
            if let Ok(mut s) = stats.lock() {
                s.fps = frames as f32 / secs;
                s.bitrate_kbps = ((bytes as f32 * 8.0) / (secs * 1000.0)) as u32;
                s.latency_ms = cfg.adaptive_jitter_ms;
            }
            last_rate_tick = Instant::now();
        }

        if !first_frame_seen
            && seq.load(Ordering::Relaxed) == 0
            && connect_started.elapsed()
                > Duration::from_millis(cfg.connection_timeout_ms.max(8000) * 2)
        {
            break Err(RcError::Media(
                "stream connection timed out waiting for frames".into(),
            ));
        }
    };

    if let Some(mut rec) = recorder.take() {
        rec.stop();
    }
    let _ = pipeline.set_state(gst::State::Null);
    result
}

fn redact_rtsp_uri(uri: &str) -> String {
    if let Ok(mut u) = url::Url::parse(uri)
        && (!u.username().is_empty() || u.password().is_some())
    {
        let _ = u.set_username("***");
        let _ = u.set_password(Some("***"));
        return u.to_string();
    }
    uri.to_string()
}

/// Lossless local recording pipeline (`rtspsrc ! depay ! parse ! mp4mux ! filesink`)
/// or test-source recording (`videotestsrc ! openh264enc ! mp4mux ! filesink`) without touching live decode.
struct LosslessRecorder {
    pipeline: gst::Pipeline,
}

impl LosslessRecorder {
    fn start(cfg: &StreamConfig, output_path: PathBuf) -> RcResult<Self> {
        if let Some(parent) = output_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let pipeline = gst::Pipeline::new();
        let path_str = output_path.to_string_lossy().to_string();

        if cfg.uri.starts_with("rtsp://") {
            let rtspsrc = gst::ElementFactory::make("rtspsrc")
                .property("location", &cfg.uri)
                .property("latency", cfg.adaptive_jitter_ms)
                .build()
                .map_err(|e| RcError::Media(format!("recorder rtspsrc error: {e}")))?;
            if let Some(creds) = &cfg.credentials {
                rtspsrc.set_property("user-id", &creds.username);
                rtspsrc.set_property("user-pw", creds.password.expose());
            }
            let mux = gst::ElementFactory::make("mp4mux")
                .property("fragment-duration", 1000u32)
                .build()
                .map_err(|e| RcError::Media(format!("mp4mux error: {e}")))?;
            let filesink = gst::ElementFactory::make("filesink")
                .property("location", &path_str)
                .build()
                .map_err(|e| RcError::Media(format!("filesink error: {e}")))?;

            pipeline
                .add_many([&rtspsrc, &mux, &filesink])
                .map_err(|e| RcError::Media(format!("recorder add error: {e}")))?;
            mux.link(&filesink)
                .map_err(|e| RcError::Media(format!("recorder link mux->sink: {e}")))?;

            let pl_weak = pipeline.downgrade();
            let mux_weak = mux.downgrade();
            rtspsrc.connect_pad_added(move |_, src_pad| {
                let Some(caps) = src_pad.current_caps() else {
                    return;
                };
                let Some(s) = caps.structure(0) else {
                    return;
                };
                let media = s.get::<&str>("media").unwrap_or_default();
                if media != "video" {
                    return;
                }
                let enc = s.get::<&str>("encoding-name").unwrap_or_default();
                let (depay_name, parse_name) = if enc.eq_ignore_ascii_case("H265") {
                    ("rtph265depay", "h265parse")
                } else {
                    ("rtph264depay", "h264parse")
                };
                let (Some(pl), Some(mx)) = (pl_weak.upgrade(), mux_weak.upgrade()) else {
                    return;
                };
                if let (Ok(depay), Ok(parse)) = (
                    gst::ElementFactory::make(depay_name).build(),
                    gst::ElementFactory::make(parse_name).build(),
                ) && pl.add_many([&depay, &parse]).is_ok()
                {
                    let _ = gst::Element::link_many([&depay, &parse, &mx]);
                    let _ = depay.sync_state_with_parent();
                    let _ = parse.sync_state_with_parent();
                    if let Some(sp) = depay.static_pad("sink") {
                        let _ = src_pad.link(&sp);
                    }
                }
            });
        } else {
            let src = gst::ElementFactory::make("videotestsrc")
                .property("is-live", true)
                .build()
                .map_err(|e| RcError::Media(format!("recorder testsrc: {e}")))?;
            let conv = gst::ElementFactory::make("videoconvert")
                .build()
                .map_err(|e| RcError::Media(format!("recorder convert: {e}")))?;
            let enc = gst::ElementFactory::make("openh264enc")
                .build()
                .map_err(|e| RcError::Media(format!("recorder openh264enc: {e}")))?;
            let parse = gst::ElementFactory::make("h264parse")
                .build()
                .map_err(|e| RcError::Media(format!("recorder h264parse: {e}")))?;
            let mux = gst::ElementFactory::make("mp4mux")
                .property("fragment-duration", 1000u32)
                .build()
                .map_err(|e| RcError::Media(format!("recorder mp4mux: {e}")))?;
            let sink = gst::ElementFactory::make("filesink")
                .property("location", &path_str)
                .build()
                .map_err(|e| RcError::Media(format!("recorder filesink: {e}")))?;
            pipeline
                .add_many([&src, &conv, &enc, &parse, &mux, &sink])
                .map_err(|e| RcError::Media(format!("recorder add_many: {e}")))?;
            gst::Element::link_many([&src, &conv, &enc, &parse, &mux, &sink])
                .map_err(|e| RcError::Media(format!("recorder link_many: {e}")))?;
        }

        pipeline
            .set_state(gst::State::Playing)
            .map_err(|e| RcError::Media(format!("recorder start failed: {e}")))?;

        Ok(Self { pipeline })
    }

    fn stop(&mut self) {
        let _ = self.pipeline.send_event(gst::event::Eos::new());
        if let Some(bus) = self.pipeline.bus() {
            let _ = bus.timed_pop_filtered(
                gst::ClockTime::from_seconds(2),
                &[gst::MessageType::Eos, gst::MessageType::Error],
            );
        }
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}
