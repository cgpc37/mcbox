//! Camera lens & Depth of Field presets, GPU Post-FX stack, per-actor visual FX,
//! multi-camera cut tracks, and unified serializable [`CinematicsState`].

use crate::lights::SceneLightingState;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Full-frame 35mm sensor vertical height in millimeters (`36mm x 24mm` gate).
pub const FULL_FRAME_SENSOR_HEIGHT_MM: f32 = 24.0;

/// Computes exact vertical field of view (in degrees) from a full-frame 35mm focal length (mm).
pub fn focal_mm_to_vertical_fov_deg(focal_length_mm: f32) -> f32 {
    let focal = focal_length_mm.clamp(8.0, 400.0);
    2.0 * (FULL_FRAME_SENSOR_HEIGHT_MM / (2.0 * focal))
        .atan()
        .to_degrees()
}

/// Cinema and photography prime lens presets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LensPreset {
    UltraWide18mm,
    Wide24mm,
    Cinema35mm,
    #[default]
    Standard50mm,
    Portrait85mm,
    Telephoto135mm,
    Anamorphic239,
}

impl LensPreset {
    /// All lens presets in ascending focal-length / cinematic order.
    pub const ALL: &'static [Self] = &[
        Self::UltraWide18mm,
        Self::Wide24mm,
        Self::Cinema35mm,
        Self::Standard50mm,
        Self::Portrait85mm,
        Self::Telephoto135mm,
        Self::Anamorphic239,
    ];

    /// Nominal focal length in millimeters (35mm full-frame equivalent).
    pub fn focal_length_mm(self) -> f32 {
        match self {
            Self::UltraWide18mm => 18.0,
            Self::Wide24mm => 24.0,
            Self::Cinema35mm => 35.0,
            Self::Standard50mm => 50.0,
            Self::Portrait85mm => 85.0,
            Self::Telephoto135mm => 135.0,
            Self::Anamorphic239 => 40.0,
        }
    }

    /// Exact vertical FOV in degrees for this lens preset on a 35mm full-frame sensor.
    pub fn vertical_fov_deg(self) -> f32 {
        focal_mm_to_vertical_fov_deg(self.focal_length_mm())
    }

    /// Recommended cinematic letterbox aspect ratio (`0.0` = no letterbox bars).
    pub fn letterbox_aspect(self) -> f32 {
        match self {
            Self::Anamorphic239 => 2.39,
            _ => 0.0,
        }
    }

    /// Human-readable label for UI display.
    pub fn label(self) -> &'static str {
        match self {
            Self::UltraWide18mm => "18mm Ultra-Wide",
            Self::Wide24mm => "24mm Wide",
            Self::Cinema35mm => "35mm Cinema",
            Self::Standard50mm => "50mm Standard",
            Self::Portrait85mm => "85mm Portrait",
            Self::Telephoto135mm => "135mm Telephoto",
            Self::Anamorphic239 => "Anamorphic 2.39:1",
        }
    }

    /// Short compact chip label for toolbars.
    pub fn short_label(self) -> &'static str {
        match self {
            Self::UltraWide18mm => "18mm",
            Self::Wide24mm => "24mm",
            Self::Cinema35mm => "35mm",
            Self::Standard50mm => "50mm",
            Self::Portrait85mm => "85mm",
            Self::Telephoto135mm => "135mm",
            Self::Anamorphic239 => "2.39:1",
        }
    }
}

/// Camera optical lens and Depth of Field configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraLensConfig {
    pub preset: LensPreset,
    pub focal_length_mm: f32,
    pub aperture_fstop: f32,
    pub dof_enabled: bool,
    pub focus_distance: f32,
    pub dof_strength: f32,
    pub auto_focus_actor: Option<usize>,
}

impl Default for CameraLensConfig {
    fn default() -> Self {
        let preset = LensPreset::Standard50mm;
        Self {
            preset,
            focal_length_mm: preset.focal_length_mm(),
            aperture_fstop: 2.8,
            dof_enabled: false,
            focus_distance: 8.0,
            dof_strength: 0.55,
            auto_focus_actor: None,
        }
    }
}

impl CameraLensConfig {
    /// Applies a [`LensPreset`], syncing `focal_length_mm`.
    pub fn apply_preset(&mut self, preset: LensPreset) {
        self.preset = preset;
        self.focal_length_mm = preset.focal_length_mm();
    }

    /// Computes active vertical FOV in degrees from `focal_length_mm`.
    pub fn effective_vertical_fov_deg(&self) -> f32 {
        focal_mm_to_vertical_fov_deg(self.focal_length_mm)
    }

    /// Returns GPU DoF blur strength scaled by aperture (`0.0` when DoF is disabled).
    pub fn effective_dof_strength(&self) -> f32 {
        if !self.dof_enabled {
            return 0.0;
        }
        let fstop_factor = (2.8 / self.aperture_fstop.clamp(1.2, 22.0)).clamp(0.15, 2.5);
        (self.dof_strength.max(0.0) * fstop_factor).clamp(0.0, 2.5)
    }
}

/// Built-in cinematic and stylized GPU post-processing looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PostFxPreset {
    #[default]
    Clean,
    Cinema35mm,
    MoodyCave,
    Vhs1994,
    GlitchCyber,
    Ps1Retro,
    Noir,
    Custom,
}

impl PostFxPreset {
    /// Quick-select preset chips shown in the Post-FX panel (excludes `Custom`).
    pub const PRESETS: &'static [Self] = &[
        Self::Clean,
        Self::Cinema35mm,
        Self::MoodyCave,
        Self::Vhs1994,
        Self::GlitchCyber,
        Self::Ps1Retro,
        Self::Noir,
    ];

    /// All variants including `Custom`.
    pub const ALL: &'static [Self] = &[
        Self::Clean,
        Self::Cinema35mm,
        Self::MoodyCave,
        Self::Vhs1994,
        Self::GlitchCyber,
        Self::Ps1Retro,
        Self::Noir,
        Self::Custom,
    ];

    /// Human-readable label for UI display.
    pub fn label(self) -> &'static str {
        match self {
            Self::Clean => "Clean",
            Self::Cinema35mm => "Cinema 35mm",
            Self::MoodyCave => "Moody Cave",
            Self::Vhs1994 => "VHS 1994",
            Self::GlitchCyber => "Glitch Cyber",
            Self::Ps1Retro => "PS1 Retro",
            Self::Noir => "Noir",
            Self::Custom => "Custom",
        }
    }

    /// Parses a preset name from scripts, Ink tags, or node graphs (case-insensitive).
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "clean" | "none" | "off" | "default" => Some(Self::Clean),
            "cinema" | "cinema35mm" | "cinema_35mm" | "35mm" => Some(Self::Cinema35mm),
            "moody" | "moodycave" | "moody_cave" | "cave" | "horror" => Some(Self::MoodyCave),
            "vhs" | "vhs1994" | "vhs_1994" | "crt" => Some(Self::Vhs1994),
            "glitch" | "glitchcyber" | "glitch_cyber" | "cyber" => Some(Self::GlitchCyber),
            "ps1" | "ps1retro" | "ps1_retro" | "retro" | "pixel" => Some(Self::Ps1Retro),
            "noir" | "bw" | "monochrome" => Some(Self::Noir),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

/// Complete real-time post-processing stack serialized in `Sequence.extensions["cinematics"]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PostFxStack {
    pub enabled: bool,
    pub preset: PostFxPreset,
    pub exposure: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub temperature: f32,
    pub tint: f32,
    pub vignette: f32,
    pub chromatic_aberration: f32,
    pub film_grain: f32,
    pub glitch_intensity: f32,
    pub vhs_intensity: f32,
    pub retro_pixel_size: f32,
    pub retro_color_steps: f32,
    pub letterbox_aspect: f32,
    pub fade_black: f32,
    pub flash_white: f32,
}

impl Default for PostFxStack {
    fn default() -> Self {
        Self::from_preset(PostFxPreset::Clean)
    }
}

impl PostFxStack {
    /// Builds a [`PostFxStack`] configured for the requested [`PostFxPreset`].
    pub fn from_preset(preset: PostFxPreset) -> Self {
        let base = Self {
            enabled: true,
            preset,
            exposure: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            temperature: 0.0,
            tint: 0.0,
            vignette: 0.0,
            chromatic_aberration: 0.0,
            film_grain: 0.0,
            glitch_intensity: 0.0,
            vhs_intensity: 0.0,
            retro_pixel_size: 1.0,
            retro_color_steps: 0.0,
            letterbox_aspect: 0.0,
            fade_black: 0.0,
            flash_white: 0.0,
        };

        match preset {
            PostFxPreset::Clean | PostFxPreset::Custom => base,
            PostFxPreset::Cinema35mm => Self {
                exposure: 0.06,
                contrast: 1.12,
                saturation: 1.06,
                temperature: 0.08,
                tint: 0.02,
                vignette: 0.28,
                chromatic_aberration: 0.08,
                film_grain: 0.14,
                letterbox_aspect: 2.39,
                ..base
            },
            PostFxPreset::MoodyCave => Self {
                exposure: -0.22,
                contrast: 1.24,
                saturation: 0.72,
                temperature: -0.18,
                tint: -0.06,
                vignette: 0.55,
                chromatic_aberration: 0.12,
                film_grain: 0.22,
                letterbox_aspect: 2.0,
                ..base
            },
            PostFxPreset::Vhs1994 => Self {
                exposure: 0.04,
                contrast: 1.14,
                saturation: 0.86,
                temperature: 0.10,
                tint: 0.08,
                vignette: 0.42,
                chromatic_aberration: 0.35,
                film_grain: 0.32,
                vhs_intensity: 0.72,
                ..base
            },
            PostFxPreset::GlitchCyber => Self {
                exposure: 0.08,
                contrast: 1.22,
                saturation: 1.28,
                temperature: -0.14,
                tint: 0.18,
                vignette: 0.30,
                chromatic_aberration: 0.52,
                film_grain: 0.18,
                glitch_intensity: 0.65,
                ..base
            },
            PostFxPreset::Ps1Retro => Self {
                contrast: 1.15,
                saturation: 0.92,
                vignette: 0.24,
                retro_pixel_size: 4.0,
                retro_color_steps: 16.0,
                ..base
            },
            PostFxPreset::Noir => Self {
                exposure: -0.08,
                contrast: 1.42,
                saturation: 0.0,
                temperature: -0.05,
                vignette: 0.62,
                film_grain: 0.28,
                letterbox_aspect: 2.39,
                ..base
            },
        }
    }

    /// Returns `true` when this stack is disabled or every effect is at its neutral identity value.
    pub fn is_identity(&self) -> bool {
        if !self.enabled {
            return true;
        }
        const EPS: f32 = 1e-3;
        self.exposure.abs() <= EPS
            && (self.contrast - 1.0).abs() <= EPS
            && (self.saturation - 1.0).abs() <= EPS
            && self.temperature.abs() <= EPS
            && self.tint.abs() <= EPS
            && self.vignette <= EPS
            && self.chromatic_aberration <= EPS
            && self.film_grain <= EPS
            && self.glitch_intensity <= EPS
            && self.vhs_intensity <= EPS
            && self.retro_pixel_size <= 1.0 + EPS
            && self.retro_color_steps < 2.0
            && self.letterbox_aspect <= EPS
            && self.fade_black <= EPS
            && self.flash_white <= EPS
    }

    /// Linearly blends between `self` and `target` by `alpha` (`0.0..=1.0`).
    pub fn lerp_towards(&self, target: &Self, alpha: f32) -> Self {
        let t = alpha.clamp(0.0, 1.0);
        let lerp = |a: f32, b: f32| a + (b - a) * t;
        Self {
            enabled: self.enabled || target.enabled,
            preset: if t >= 0.999 {
                target.preset
            } else if t <= 0.001 {
                self.preset
            } else {
                PostFxPreset::Custom
            },
            exposure: lerp(self.exposure, target.exposure),
            contrast: lerp(self.contrast, target.contrast),
            saturation: lerp(self.saturation, target.saturation),
            temperature: lerp(self.temperature, target.temperature),
            tint: lerp(self.tint, target.tint),
            vignette: lerp(self.vignette, target.vignette),
            chromatic_aberration: lerp(self.chromatic_aberration, target.chromatic_aberration),
            film_grain: lerp(self.film_grain, target.film_grain),
            glitch_intensity: lerp(self.glitch_intensity, target.glitch_intensity),
            vhs_intensity: lerp(self.vhs_intensity, target.vhs_intensity),
            retro_pixel_size: lerp(self.retro_pixel_size, target.retro_pixel_size),
            retro_color_steps: if target.retro_color_steps >= 2.0 && t > 0.01 {
                lerp(
                    if self.retro_color_steps >= 2.0 {
                        self.retro_color_steps
                    } else {
                        32.0
                    },
                    target.retro_color_steps,
                )
            } else {
                self.retro_color_steps
            },
            letterbox_aspect: lerp(self.letterbox_aspect, target.letterbox_aspect),
            fade_black: lerp(self.fade_black, target.fade_black),
            flash_white: lerp(self.flash_white, target.flash_white),
        }
    }
}

/// Per-actor visual override FX (ghost fade, damage/magic tint, glitch jitter, emissive glow, scale).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActorVisualFx {
    pub opacity: f32,
    pub tint_rgb: [f32; 3],
    pub glitch_jitter: f32,
    pub emissive_boost: f32,
    pub scale: f32,
}

impl Default for ActorVisualFx {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            tint_rgb: [1.0, 1.0, 1.0],
            glitch_jitter: 0.0,
            emissive_boost: 0.0,
            scale: 1.0,
        }
    }
}

impl ActorVisualFx {
    /// Returns `true` when all actor FX properties are at default neutral values.
    pub fn is_identity(&self) -> bool {
        const EPS: f32 = 1e-3;
        (self.opacity - 1.0).abs() <= EPS
            && (self.tint_rgb[0] - 1.0).abs() <= EPS
            && (self.tint_rgb[1] - 1.0).abs() <= EPS
            && (self.tint_rgb[2] - 1.0).abs() <= EPS
            && self.glitch_jitter <= EPS
            && self.emissive_boost <= EPS
            && (self.scale - 1.0).abs() <= EPS
    }
}

/// A single multi-camera sequencer cut clip (`Camera 1 | Camera 2 | Camera 3`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraCutClip {
    pub id: u32,
    pub camera_name: String,
    pub start_time: f64,
    pub end_time: f64,
    pub color_rgb: [u8; 3],
    pub lens: LensPreset,
}

impl Default for CameraCutClip {
    fn default() -> Self {
        Self {
            id: 1,
            camera_name: "Camera 1".to_string(),
            start_time: 0.0,
            end_time: 4.0,
            color_rgb: [74, 134, 232],
            lens: LensPreset::Cinema35mm,
        }
    }
}

/// Ordered sequencer track of multi-camera cut clips.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraCutTrack {
    pub cuts: Vec<CameraCutClip>,
}

impl CameraCutTrack {
    /// Returns the active camera cut clip at timeline time `t` (in seconds).
    ///
    /// Uses half-open `[start_time, end_time)` matching first so abutting clips cleanly switch at
    /// boundary timestamps, then falls back to inclusive `t == end_time` for the final frame.
    pub fn active_camera_at(&self, t: f64) -> Option<&CameraCutClip> {
        if let Some(clip) = self
            .cuts
            .iter()
            .find(|c| c.end_time > c.start_time && t >= c.start_time && t < c.end_time)
        {
            return Some(clip);
        }
        self.cuts
            .iter()
            .rfind(|c| c.end_time > c.start_time && t >= c.start_time && t <= c.end_time)
    }

    /// Appends a new camera cut clip and keeps cuts ordered by `start_time`.
    pub fn add_cut(&mut self, clip: CameraCutClip) {
        self.cuts.push(clip);
        self.cuts
            .sort_by(|a, b| a.start_time.total_cmp(&b.start_time));
    }
}

/// Root cinematics document persisted in `Sequence.extensions["cinematics"]`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CinematicsState {
    pub lighting: SceneLightingState,
    pub lens: CameraLensConfig,
    pub postfx: PostFxStack,
    pub actor_fx: BTreeMap<String, ActorVisualFx>,
    pub camera_cuts: CameraCutTrack,
}

impl CinematicsState {
    /// Serializes this state into a `serde_json::Value` suitable for `Sequence.extensions`.
    pub fn to_json_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }

    /// Deserializes from a `serde_json::Value`, falling back to defaults on schema mismatch.
    pub fn from_json_value(value: &serde_json::Value) -> Self {
        serde_json::from_value(value.clone()).unwrap_or_default()
    }

    /// Returns the effective letterbox aspect ratio, preferring explicit `postfx.letterbox_aspect`
    /// and falling back to the active lens preset's aspect (e.g., `2.39` for Anamorphic).
    pub fn effective_letterbox_aspect(&self) -> f32 {
        if self.postfx.letterbox_aspect > 0.01 {
            self.postfx.letterbox_aspect
        } else {
            self.lens.preset.letterbox_aspect()
        }
    }
}
