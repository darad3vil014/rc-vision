use crate::device::StreamKind;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Video scaling / aspect ratio mode for a panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AspectRatioMode {
    #[default]
    Preserve,
    FillCrop,
    Ratio16x9,
    Ratio4x3,
    Stretch,
}

impl AspectRatioMode {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Preserve => "Original Aspect",
            Self::FillCrop => "Fill (Crop)",
            Self::Ratio16x9 => "16:9",
            Self::Ratio4x3 => "4:3",
            Self::Stretch => "Stretch",
        }
    }
}

/// Built-in and custom multi-camera screen layouts (up to 16 simultaneous streams).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LayoutPreset {
    Single1x1,
    #[default]
    Grid2x2,
    Grid3x3,
    Grid4x4,
    Focus1Plus5,
    Focus1Plus7,
    Custom {
        rows: u8,
        cols: u8,
    },
}

impl LayoutPreset {
    pub fn slot_count(self) -> usize {
        match self {
            Self::Single1x1 => 1,
            Self::Grid2x2 => 4,
            Self::Grid3x3 => 9,
            Self::Grid4x4 => 16,
            Self::Focus1Plus5 => 6,
            Self::Focus1Plus7 => 8,
            Self::Custom { rows, cols } => usize::from(rows.max(1) * cols.max(1)).min(16),
        }
    }

    pub fn display_name(self) -> String {
        match self {
            Self::Single1x1 => "1×1 Single".to_string(),
            Self::Grid2x2 => "2×2 (4)".to_string(),
            Self::Grid3x3 => "3×3 (9)".to_string(),
            Self::Grid4x4 => "4×4 (16)".to_string(),
            Self::Focus1Plus5 => "1+5 Focus".to_string(),
            Self::Focus1Plus7 => "1+7 Focus".to_string(),
            Self::Custom { rows, cols } => format!("{rows}×{cols} Custom"),
        }
    }
}

/// Single viewing cell inside a live view layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PanelSlot {
    pub slot_index: usize,
    pub device_id: Option<Uuid>,
    pub channel_id: Option<Uuid>,
    /// None means adaptive selection (Sub in multi-grid, Main when 1x1 or maximized).
    pub stream_override: Option<StreamKind>,
    pub aspect_ratio: AspectRatioMode,
    pub digital_zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub audio_enabled: bool,
}

impl PanelSlot {
    pub fn empty(slot_index: usize) -> Self {
        Self {
            slot_index,
            device_id: None,
            channel_id: None,
            stream_override: None,
            aspect_ratio: AspectRatioMode::Preserve,
            digital_zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            audio_enabled: false,
        }
    }

    pub fn is_assigned(&self) -> bool {
        self.device_id.is_some() && self.channel_id.is_some()
    }

    pub fn effective_stream_kind(&self, is_maximized_or_single: bool) -> StreamKind {
        if let Some(override_kind) = self.stream_override {
            return override_kind;
        }
        if is_maximized_or_single {
            StreamKind::Main
        } else {
            StreamKind::Sub
        }
    }
}

/// Saved or active live layout configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutConfig {
    pub id: Uuid,
    pub name: String,
    pub preset: LayoutPreset,
    pub slots: Vec<PanelSlot>,
}

impl LayoutConfig {
    pub fn new(name: impl Into<String>, preset: LayoutPreset) -> Self {
        let count = preset.slot_count();
        let slots = (0..count).map(PanelSlot::empty).collect();
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            preset,
            slots,
        }
    }

    pub fn resize_for_preset(&mut self, preset: LayoutPreset) {
        self.preset = preset;
        let target = preset.slot_count();
        if self.slots.len() < target {
            for idx in self.slots.len()..target {
                self.slots.push(PanelSlot::empty(idx));
            }
        } else if self.slots.len() > target {
            self.slots.truncate(target);
        }
    }
}

/// Logical camera group (building, floor, department, or custom tag).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraGroup {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub building: Option<String>,
    pub location: Option<String>,
    pub department: Option<String>,
    pub channel_ids: Vec<Uuid>,
}

/// Persisted UI session state restored automatically at startup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SessionState {
    pub active_layout_id: Option<Uuid>,
    pub active_page: String,
    pub sidebar_collapsed: bool,
    pub search_query: String,
}
