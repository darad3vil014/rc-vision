use image::codecs::jpeg::JpegEncoder;
use image::{ImageBuffer, Rgba};
use rc_vision_core::{RcError, RcResult, SnapshotFormat};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Nv12,
    I420,
    Rgba,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMatrix {
    Bt709,
    Bt601,
    Bt2020,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorRange {
    Limited,
    Full,
}

/// Decoded video frame stored in planar GPU-uploadable form (NV12/I420/RGBA)
/// so the GPU shader performs accurate YUV->RGB conversion and digital zoom without CPU overhead.
#[derive(Debug, Clone)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    pub color_matrix: ColorMatrix,
    pub color_range: ColorRange,
    pub plane_strides: [u32; 3],
    pub plane_offsets: [usize; 3],
    pub data: Vec<u8>,
    pub pts_ns: u64,
    pub sequence: u64,
}

impl VideoFrame {
    /// Convert frame to packed RGBA8 for snapshot capture or software fallback.
    pub fn to_rgba8(&self) -> Vec<u8> {
        let w = self.width as usize;
        let h = self.height as usize;
        match self.format {
            PixelFormat::Rgba => self.data.clone(),
            PixelFormat::Nv12 => {
                let mut out = vec![255u8; w * h * 4];
                let y_stride = self.plane_strides[0] as usize;
                let uv_stride = self.plane_strides[1] as usize;
                let y_off = self.plane_offsets[0];
                let uv_off = self.plane_offsets[1];

                for row in 0..h {
                    let y_row = y_off + row * y_stride;
                    let uv_row = uv_off + (row / 2) * uv_stride;
                    for col in 0..w {
                        let y = *self.data.get(y_row + col).unwrap_or(&16) as f32 / 255.0;
                        let uv_idx = uv_row + (col / 2) * 2;
                        let u = *self.data.get(uv_idx).unwrap_or(&128) as f32 / 255.0;
                        let v = *self.data.get(uv_idx + 1).unwrap_or(&128) as f32 / 255.0;
                        let (r, g, b) = yuv_to_rgb(y, u, v, self.color_matrix, self.color_range);
                        let p = (row * w + col) * 4;
                        out[p] = r;
                        out[p + 1] = g;
                        out[p + 2] = b;
                    }
                }
                out
            }
            PixelFormat::I420 => {
                let mut out = vec![255u8; w * h * 4];
                let y_stride = self.plane_strides[0] as usize;
                let u_stride = self.plane_strides[1] as usize;
                let v_stride = self.plane_strides[2] as usize;
                let y_off = self.plane_offsets[0];
                let u_off = self.plane_offsets[1];
                let v_off = self.plane_offsets[2];

                for row in 0..h {
                    let y_row = y_off + row * y_stride;
                    let u_row = u_off + (row / 2) * u_stride;
                    let v_row = v_off + (row / 2) * v_stride;
                    for col in 0..w {
                        let y = *self.data.get(y_row + col).unwrap_or(&16) as f32 / 255.0;
                        let u = *self.data.get(u_row + (col / 2)).unwrap_or(&128) as f32 / 255.0;
                        let v = *self.data.get(v_row + (col / 2)).unwrap_or(&128) as f32 / 255.0;
                        let (r, g, b) = yuv_to_rgb(y, u, v, self.color_matrix, self.color_range);
                        let p = (row * w + col) * 4;
                        out[p] = r;
                        out[p + 1] = g;
                        out[p + 2] = b;
                    }
                }
                out
            }
        }
    }
}

#[inline]
fn yuv_to_rgb(
    y_raw: f32,
    u_raw: f32,
    v_raw: f32,
    matrix: ColorMatrix,
    range: ColorRange,
) -> (u8, u8, u8) {
    let (y, u, v) = match range {
        ColorRange::Full => (y_raw, u_raw - 0.5, v_raw - 0.5),
        ColorRange::Limited => (
            ((y_raw - 16.0 / 255.0) * (255.0 / 219.0)).clamp(0.0, 1.0),
            (u_raw - 128.0 / 255.0) * (255.0 / 224.0),
            (v_raw - 128.0 / 255.0) * (255.0 / 224.0),
        ),
    };
    let (r, g, b) = match matrix {
        ColorMatrix::Bt601 => (
            y + 1.402 * v,
            y - 0.344_136 * u - 0.714_136 * v,
            y + 1.772 * u,
        ),
        ColorMatrix::Bt2020 => (
            y + 1.4746 * v,
            y - 0.164_553 * u - 0.571_353 * v,
            y + 1.8814 * u,
        ),
        ColorMatrix::Bt709 => (
            y + 1.5748 * v,
            y - 0.187_324 * u - 0.468_124 * v,
            y + 1.8556 * u,
        ),
    };
    (
        (r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (b.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

/// Save a `VideoFrame` as PNG or high-quality JPEG without interfering with the live decoding pipeline.
pub fn save_snapshot(frame: &VideoFrame, path: &Path, format: SnapshotFormat) -> RcResult<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let rgba = frame.to_rgba8();
    match format {
        SnapshotFormat::Png => {
            let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
                ImageBuffer::from_raw(frame.width, frame.height, rgba).ok_or_else(|| {
                    RcError::Media("invalid frame dimensions for PNG snapshot".into())
                })?;
            img.save_with_format(path, image::ImageFormat::Png)
                .map_err(|e| RcError::Media(format!("failed to save PNG snapshot: {e}")))?;
        }
        SnapshotFormat::Jpeg => {
            let rgb: Vec<u8> = rgba
                .chunks_exact(4)
                .flat_map(|px| [px[0], px[1], px[2]])
                .collect();
            let file = File::create(path)
                .map_err(|e| RcError::Media(format!("failed to create JPEG snapshot: {e}")))?;
            let mut encoder = JpegEncoder::new_with_quality(BufWriter::new(file), 92);
            encoder
                .encode(
                    &rgb,
                    frame.width,
                    frame.height,
                    image::ExtendedColorType::Rgb8,
                )
                .map_err(|e| RcError::Media(format!("failed to save JPEG snapshot: {e}")))?;
        }
    }
    Ok(())
}

pub type RepaintCallback = Arc<dyn Fn() + Send + Sync>;

/// Thread-safe slot holding the most recent decoded frame for zero-blocking GUI reads.
#[derive(Clone)]
pub struct FrameSlot {
    latest: Arc<Mutex<Option<Arc<VideoFrame>>>>,
    generation: Arc<AtomicU64>,
    on_frame_cb: Arc<Mutex<Option<RepaintCallback>>>,
}

impl Default for FrameSlot {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameSlot {
    pub fn new() -> Self {
        Self {
            latest: Arc::new(Mutex::new(None)),
            generation: Arc::new(AtomicU64::new(0)),
            on_frame_cb: Arc::new(Mutex::new(None)),
        }
    }

    pub fn set_repaint_callback(&self, cb: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut guard) = self.on_frame_cb.lock() {
            *guard = Some(cb);
        }
    }

    pub fn publish(&self, frame: Arc<VideoFrame>) {
        if let Ok(mut guard) = self.latest.lock() {
            *guard = Some(frame);
        }
        self.generation.fetch_add(1, Ordering::Release);
        if let Ok(guard) = self.on_frame_cb.lock()
            && let Some(cb) = guard.as_ref()
        {
            cb();
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.latest.lock() {
            *guard = None;
        }
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub fn snapshot(&self) -> Option<Arc<VideoFrame>> {
        self.latest.lock().ok().and_then(|g| g.clone())
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
}
