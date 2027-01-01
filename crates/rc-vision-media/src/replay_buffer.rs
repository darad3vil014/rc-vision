use crate::frame::VideoFrame;
use chrono::{DateTime, Utc};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct ReplayBufferedFrame {
    pub captured_at: DateTime<Utc>,
    pub frame: Arc<VideoFrame>,
}

/// Configurable local rolling buffer for instant replay while monitoring live cameras.
/// Caps both retention duration (seconds) and memory usage (bytes) to keep 24/7 operation bounded.
#[derive(Clone)]
pub struct InstantReplayBuffer {
    inner: Arc<Mutex<ReplayInner>>,
}

struct ReplayInner {
    max_duration_secs: u64,
    max_memory_bytes: usize,
    current_bytes: usize,
    frames: VecDeque<ReplayBufferedFrame>,
}

impl InstantReplayBuffer {
    pub fn new(max_duration_secs: u64, max_memory_mb: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(ReplayInner {
                max_duration_secs: max_duration_secs.max(5),
                max_memory_bytes: max_memory_mb.max(16) * 1024 * 1024,
                current_bytes: 0,
                frames: VecDeque::new(),
            })),
        }
    }

    pub fn set_max_duration_secs(&self, secs: u64) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.max_duration_secs = secs.max(5);
        }
    }

    pub fn push(&self, frame: Arc<VideoFrame>) {
        let now = Utc::now();
        let frame_bytes = frame.data.len();
        let Ok(mut guard) = self.inner.lock() else {
            return;
        };

        // Sample at ~5-10 Hz max if memory pressure is tight? Store all incoming up to byte cap.
        guard.current_bytes += frame_bytes;
        guard.frames.push_back(ReplayBufferedFrame {
            captured_at: now,
            frame,
        });

        let cutoff = now - chrono::TimeDelta::seconds(guard.max_duration_secs as i64);
        while let Some(front) = guard.frames.front() {
            let expired = front.captured_at < cutoff;
            let over_mem = guard.current_bytes > guard.max_memory_bytes && guard.frames.len() > 1;
            if expired || over_mem {
                if let Some(removed) = guard.frames.pop_front() {
                    guard.current_bytes =
                        guard.current_bytes.saturating_sub(removed.frame.data.len());
                }
            } else {
                break;
            }
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.frames.clear();
            guard.current_bytes = 0;
        }
    }

    pub fn frame_count(&self) -> usize {
        self.inner.lock().map(|g| g.frames.len()).unwrap_or(0)
    }

    pub fn time_span(&self) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
        let guard = self.inner.lock().ok()?;
        let first = guard.frames.front()?.captured_at;
        let last = guard.frames.back()?.captured_at;
        Some((first, last))
    }

    /// Retrieve the frame closest to `target_time` for instant replay scrubbing.
    pub fn frame_at(&self, target_time: DateTime<Utc>) -> Option<Arc<VideoFrame>> {
        let guard = self.inner.lock().ok()?;
        if guard.frames.is_empty() {
            return None;
        }
        let idx = guard
            .frames
            .partition_point(|f| f.captured_at <= target_time)
            .min(guard.frames.len().saturating_sub(1));
        Some(Arc::clone(&guard.frames[idx].frame))
    }

    /// Snapshot all buffered frames for smooth replay playback.
    pub fn snapshot_frames(&self) -> Vec<ReplayBufferedFrame> {
        self.inner
            .lock()
            .map(|g| g.frames.iter().cloned().collect())
            .unwrap_or_default()
    }
}
