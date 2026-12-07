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

/// Viewport framing and export aspect-ratio guides (YouTube 16:9, Shorts/TikTok 9:16, etc.).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AspectRatioGuide {
    #[default]
    Free,
    Landscape16x9,
    Vertical9x16,
    Square1x1,
    Classic4x3,
    Anamorphic239,
}

impl AspectRatioGuide {
    /// All aspect ratio guides in UI display order.
    pub const ALL: &'static [Self] = &[
        Self::Free,
        Self::Landscape16x9,
        Self::Vertical9x16,
        Self::Square1x1,
        Self::Classic4x3,
        Self::Anamorphic239,
    ];

    /// Human-readable label for UI display and export presets.
    pub fn label(self) -> &'static str {
        match self {
            Self::Free => "Free",
            Self::Landscape16x9 => "16:9 Landscape",
            Self::Vertical9x16 => "9:16 Vertical",
            Self::Square1x1 => "1:1 Square",
            Self::Classic4x3 => "4:3 Classic",
            Self::Anamorphic239 => "2.39:1 Anamorphic",
        }
    }

    /// Compact chip label for toolbars and overlays.
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Free => "Free",
            Self::Landscape16x9 => "16:9",
            Self::Vertical9x16 => "9:16",
            Self::Square1x1 => "1:1",
            Self::Classic4x3 => "4:3",
            Self::Anamorphic239 => "2.39:1",
        }
    }

    /// Target width/height aspect ratio (`None` for unconstrained `Free` framing).
    pub fn ratio(self) -> Option<f32> {
        match self {
            Self::Free => None,
            Self::Landscape16x9 => Some(16.0 / 9.0),
            Self::Vertical9x16 => Some(9.0 / 16.0),
            Self::Square1x1 => Some(1.0),
            Self::Classic4x3 => Some(4.0 / 3.0),
            Self::Anamorphic239 => Some(2.39),
        }
    }

    /// Recommended even-dimension export resolution `[width, height]` for this aspect ratio.
    pub fn recommended_resolution(self) -> [u32; 2] {
        match self {
            Self::Free | Self::Landscape16x9 => [1920, 1080],
            Self::Vertical9x16 => [1080, 1920],
            Self::Square1x1 => [1080, 1080],
            Self::Classic4x3 => [1440, 1080],
            Self::Anamorphic239 => [2560, 1072],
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
    #[serde(default)]
    pub aspect_guide: AspectRatioGuide,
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
            aspect_guide: AspectRatioGuide::Free,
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

/// Default example WGSL snippet injected into the live Post-FX fragment shader hook.
///
/// Exposed variables inside the hook scope:
/// - `col: vec3<f32>` (mutable RGB color to transform)
/// - `uv: vec2<f32>` (normalized screen UV in `[0, 1]`)
/// - `time: f32` (elapsed time in seconds)
/// - `custom_strength: f32` (user slider in `0.0..=1.0`)
pub const DEFAULT_CUSTOM_WGSL_SNIPPET: &str = r#"// Custom WGSL Post-FX snippet
// Available variables: col: vec3<f32>, uv: vec2<f32>, time: f32, custom_strength: f32
// Example: animated cyan/amber thermal duotone + subtle scanwave
if (custom_strength > 0.001) {
    let wave = 0.5 + 0.5 * sin(uv.y * 28.0 - time * 4.5);
    let lum = dot(col, vec3<f32>(0.2126, 0.7152, 0.0722));
    let cool = vec3<f32>(0.08, 0.34, 0.62);
    let warm = vec3<f32>(1.00, 0.68, 0.24);
    let duotone = mix(cool, warm, clamp(lum * 1.25 + wave * 0.14, 0.0, 1.0));
    col = mix(col, duotone, custom_strength);
}"#;

fn default_censor_rect() -> [f32; 4] {
    [0.0, 0.0, 1.0, 1.0]
}

fn default_custom_wgsl_snippet() -> String {
    DEFAULT_CUSTOM_WGSL_SNIPPET.to_string()
}

/// Built-in cinematic and stylized GPU post-processing looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PostFxPreset {
    #[default]
    Clean,
    Cinema35mm,
    MoodyCave,
    RetroCrt,
    FisheyeArcade,
    Vhs1994,
    GlitchCyber,
    Ps1Retro,
    GameBoyLcd,
    Noir,
    DreamBlur,
    CensoredMosaic,
    Custom,
}

impl PostFxPreset {
    /// Quick-select preset chips shown in the Post-FX panel (excludes `Custom`).
    pub const PRESETS: &'static [Self] = &[
        Self::Clean,
        Self::RetroCrt,
        Self::FisheyeArcade,
        Self::Vhs1994,
        Self::Ps1Retro,
        Self::GameBoyLcd,
        Self::Cinema35mm,
        Self::MoodyCave,
        Self::GlitchCyber,
        Self::Noir,
        Self::DreamBlur,
        Self::CensoredMosaic,
    ];

    /// All variants including `Custom`.
    pub const ALL: &'static [Self] = &[
        Self::Clean,
        Self::Cinema35mm,
        Self::MoodyCave,
        Self::RetroCrt,
        Self::FisheyeArcade,
        Self::Vhs1994,
        Self::GlitchCyber,
        Self::Ps1Retro,
        Self::GameBoyLcd,
        Self::Noir,
        Self::DreamBlur,
        Self::CensoredMosaic,
        Self::Custom,
    ];

    /// Human-readable label for UI display.
    pub fn label(self) -> &'static str {
        match self {
            Self::Clean => "Clean",
            Self::Cinema35mm => "Cinema 35mm",
            Self::MoodyCave => "Moody Cave",
            Self::RetroCrt => "Retro CRT",
            Self::FisheyeArcade => "Fisheye Arcade",
            Self::Vhs1994 => "VHS 1994",
            Self::GlitchCyber => "Glitch Cyber",
            Self::Ps1Retro => "PS1 Retro",
            Self::GameBoyLcd => "GameBoy LCD",
            Self::Noir => "Noir",
            Self::DreamBlur => "Dream Blur",
            Self::CensoredMosaic => "Censor Mosaic",
            Self::Custom => "Custom",
        }
    }

    /// Parses a preset name from scripts, Ink tags, or node graphs (case-insensitive).
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "clean" | "none" | "off" | "default" => Some(Self::Clean),
            "cinema" | "cinema35mm" | "cinema_35mm" | "35mm" => Some(Self::Cinema35mm),
            "moody" | "moodycave" | "moody_cave" | "cave" | "horror" => Some(Self::MoodyCave),
            "crt" | "retrocrt" | "retro_crt" | "tv" | "tube" => Some(Self::RetroCrt),
            "fisheye" | "fisheye_arcade" | "fisheyearcade" | "arcade" | "arcade_crt" => {
                Some(Self::FisheyeArcade)
            }
            "vhs" | "vhs1994" | "vhs_1994" => Some(Self::Vhs1994),
            "glitch" | "glitchcyber" | "glitch_cyber" | "cyber" => Some(Self::GlitchCyber),
            "ps1" | "ps1retro" | "ps1_retro" | "retro" | "pixel" => Some(Self::Ps1Retro),
            "gameboy" | "game_boy" | "gameboylcd" | "gameboy_lcd" | "gb" | "lcd" => {
                Some(Self::GameBoyLcd)
            }
            "noir" | "bw" | "b&w" | "black_and_white" | "blackandwhite" | "monochrome"
            | "grayscale" | "greyscale" => Some(Self::Noir),
            "blur" | "dream" | "dreamblur" | "dream_blur" | "difuminado" | "bokeh" => {
                Some(Self::DreamBlur)
            }
            "censor" | "censored" | "mosaic" | "censoredmosaic" | "censored_mosaic" | "censura" => {
                Some(Self::CensoredMosaic)
            }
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
    /// Full-screen Gaussian/bokeh blur (`0.0..=1.0`, difuminado).
    #[serde(default)]
    pub blur_strength: f32,
    /// Pixel-mosaic censorship intensity (`0.0..=1.0`).
    #[serde(default)]
    pub censor_mosaic: f32,
    /// Normalized censorship rectangle `[x_min, y_min, x_max, y_max]` (`[0,0,1,1]` = full screen).
    #[serde(default = "default_censor_rect")]
    pub censor_rect: [f32; 4],
    /// High-frequency animated TV/horror static noise (`0.0..=1.0`).
    #[serde(default)]
    pub static_noise: f32,
    /// Dedicated smooth color-to-black&white Rec.709 luminance blend (`0.0..=1.0`).
    #[serde(default)]
    pub grayscale_mix: f32,
    /// Soft highlight bloom glow intensity (`0.0..=1.0`).
    #[serde(default)]
    pub bloom_glow: f32,
    /// Cinematic radial zoom/speed blur intensity (`0.0..=1.0`).
    #[serde(default)]
    pub radial_blur: f32,
    /// Negative / horror color inversion blend (`0.0..=1.0`).
    #[serde(default)]
    pub invert_mix: f32,
    /// Standalone radial fisheye / CRT tube barrel lens distortion (`0.0..=1.0`).
    #[serde(default)]
    pub fisheye_curvature: f32,
    /// Dedicated crisp 240p/270p CRT horizontal scanline intensity (`0.0..=1.0`).
    #[serde(default)]
    pub crt_scanlines: f32,
    /// RGB aperture-grille / shadow-mask subpixel phosphor triad overlay (`0.0..=1.0`).
    #[serde(default)]
    pub crt_phosphor_mask: f32,
    /// Rounded vintage CRT TV glass bezel frame & inner specular reflection (`0.0..=1.0`).
    #[serde(default)]
    pub crt_bezel: f32,
    /// Subtle 60Hz CRT analog brightness micro-flicker & rolling refresh hum (`0.0..=1.0`).
    #[serde(default)]
    pub crt_flicker: f32,
    /// Classic 4-tone GameBoy olive-green dot-matrix LCD palette blend (`0.0..=1.0`).
    #[serde(default)]
    pub lcd_green_mix: f32,
    /// Enables executing the user-supplied live custom WGSL snippet.
    #[serde(default)]
    pub custom_wgsl_enabled: bool,
    /// Live-editable WGSL fragment snippet transforming `col: vec3<f32>` using `uv`, `time`, `custom_strength`.
    #[serde(default = "default_custom_wgsl_snippet")]
    pub custom_wgsl_snippet: String,
    /// Blend intensity passed to the custom WGSL snippet (`0.0..=1.0`).
    #[serde(default)]
    pub custom_strength: f32,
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
            blur_strength: 0.0,
            censor_mosaic: 0.0,
            censor_rect: default_censor_rect(),
            static_noise: 0.0,
            grayscale_mix: 0.0,
            bloom_glow: 0.0,
            radial_blur: 0.0,
            invert_mix: 0.0,
            fisheye_curvature: 0.0,
            crt_scanlines: 0.0,
            crt_phosphor_mask: 0.0,
            crt_bezel: 0.0,
            crt_flicker: 0.0,
            lcd_green_mix: 0.0,
            custom_wgsl_enabled: false,
            custom_wgsl_snippet: default_custom_wgsl_snippet(),
            custom_strength: 0.0,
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
                bloom_glow: 0.12,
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
            PostFxPreset::RetroCrt => Self {
                exposure: 0.06,
                contrast: 1.16,
                saturation: 1.08,
                temperature: 0.05,
                vignette: 0.44,
                chromatic_aberration: 0.28,
                film_grain: 0.26,
                static_noise: 0.07,
                bloom_glow: 0.24,
                fisheye_curvature: 0.56,
                crt_scanlines: 0.58,
                crt_phosphor_mask: 0.36,
                crt_bezel: 0.72,
                crt_flicker: 0.35,
                ..base
            },
            PostFxPreset::FisheyeArcade => Self {
                exposure: 0.08,
                contrast: 1.22,
                saturation: 1.22,
                vignette: 0.38,
                chromatic_aberration: 0.34,
                film_grain: 0.16,
                static_noise: 0.04,
                bloom_glow: 0.32,
                fisheye_curvature: 0.82,
                crt_scanlines: 0.46,
                crt_phosphor_mask: 0.28,
                crt_bezel: 0.85,
                crt_flicker: 0.20,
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
                static_noise: 0.14,
                crt_scanlines: 0.35,
                crt_bezel: 0.35,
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
            PostFxPreset::GameBoyLcd => Self {
                contrast: 1.18,
                vignette: 0.26,
                retro_pixel_size: 3.5,
                crt_scanlines: 0.22,
                lcd_green_mix: 1.0,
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
                grayscale_mix: 1.0,
                ..base
            },
            PostFxPreset::DreamBlur => Self {
                exposure: 0.08,
                contrast: 0.96,
                saturation: 1.08,
                temperature: 0.10,
                vignette: 0.22,
                blur_strength: 0.55,
                bloom_glow: 0.42,
                ..base
            },
            PostFxPreset::CensoredMosaic => Self {
                censor_mosaic: 0.78,
                censor_rect: default_censor_rect(),
                static_noise: 0.08,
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
            && self.blur_strength <= EPS
            && self.censor_mosaic <= EPS
            && self.static_noise <= EPS
            && self.grayscale_mix <= EPS
            && self.bloom_glow <= EPS
            && self.radial_blur <= EPS
            && self.invert_mix <= EPS
            && self.fisheye_curvature <= EPS
            && self.crt_scanlines <= EPS
            && self.crt_phosphor_mask <= EPS
            && self.crt_bezel <= EPS
            && self.crt_flicker <= EPS
            && self.lcd_green_mix <= EPS
            && (!self.custom_wgsl_enabled || self.custom_strength <= EPS)
    }

    /// Linearly interpolates every visual parameter between `self` and `target` by `t` (`0.0..=1.0`).
    pub fn lerp(&self, target: &Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let retro_color_steps = if t >= 0.999 {
            target.retro_color_steps
        } else if t <= 0.001 {
            self.retro_color_steps
        } else if target.retro_color_steps >= 2.0 {
            mix(
                if self.retro_color_steps >= 2.0 {
                    self.retro_color_steps
                } else {
                    32.0
                },
                target.retro_color_steps,
            )
        } else if self.retro_color_steps >= 2.0 {
            mix(self.retro_color_steps, 32.0)
        } else {
            0.0
        };
        let (custom_wgsl_enabled, custom_wgsl_snippet) = if target.custom_wgsl_enabled {
            (true, target.custom_wgsl_snippet.clone())
        } else if self.custom_wgsl_enabled && t < 0.999 {
            (true, self.custom_wgsl_snippet.clone())
        } else {
            (false, target.custom_wgsl_snippet.clone())
        };
        Self {
            enabled: self.enabled || target.enabled,
            preset: if t >= 0.999 {
                target.preset
            } else if t <= 0.001 {
                self.preset
            } else {
                PostFxPreset::Custom
            },
            exposure: mix(self.exposure, target.exposure),
            contrast: mix(self.contrast, target.contrast),
            saturation: mix(self.saturation, target.saturation),
            temperature: mix(self.temperature, target.temperature),
            tint: mix(self.tint, target.tint),
            vignette: mix(self.vignette, target.vignette),
            chromatic_aberration: mix(self.chromatic_aberration, target.chromatic_aberration),
            film_grain: mix(self.film_grain, target.film_grain),
            glitch_intensity: mix(self.glitch_intensity, target.glitch_intensity),
            vhs_intensity: mix(self.vhs_intensity, target.vhs_intensity),
            retro_pixel_size: mix(self.retro_pixel_size, target.retro_pixel_size),
            retro_color_steps,
            letterbox_aspect: mix(self.letterbox_aspect, target.letterbox_aspect),
            fade_black: mix(self.fade_black, target.fade_black),
            flash_white: mix(self.flash_white, target.flash_white),
            blur_strength: mix(self.blur_strength, target.blur_strength),
            censor_mosaic: mix(self.censor_mosaic, target.censor_mosaic),
            censor_rect: [
                mix(self.censor_rect[0], target.censor_rect[0]),
                mix(self.censor_rect[1], target.censor_rect[1]),
                mix(self.censor_rect[2], target.censor_rect[2]),
                mix(self.censor_rect[3], target.censor_rect[3]),
            ],
            static_noise: mix(self.static_noise, target.static_noise),
            grayscale_mix: mix(self.grayscale_mix, target.grayscale_mix),
            bloom_glow: mix(self.bloom_glow, target.bloom_glow),
            radial_blur: mix(self.radial_blur, target.radial_blur),
            invert_mix: mix(self.invert_mix, target.invert_mix),
            fisheye_curvature: mix(self.fisheye_curvature, target.fisheye_curvature),
            crt_scanlines: mix(self.crt_scanlines, target.crt_scanlines),
            crt_phosphor_mask: mix(self.crt_phosphor_mask, target.crt_phosphor_mask),
            crt_bezel: mix(self.crt_bezel, target.crt_bezel),
            crt_flicker: mix(self.crt_flicker, target.crt_flicker),
            lcd_green_mix: mix(self.lcd_green_mix, target.lcd_green_mix),
            custom_wgsl_enabled,
            custom_wgsl_snippet,
            custom_strength: mix(self.custom_strength, target.custom_strength),
        }
    }

    /// Backwards-compatible alias for [`Self::lerp`].
    pub fn lerp_towards(&self, target: &Self, alpha: f32) -> Self {
        self.lerp(target, alpha)
    }

    /// Blends this Post-FX stack smoothly toward `other` by normalized factor `t` (`0.0..=1.0`).
    pub fn blend_toward(&self, other: &PostFxStack, t: f32) -> PostFxStack {
        self.lerp_towards(other, t)
    }
}

/// A user-authored, reusable named Post-FX preset persisted inside [`CinematicsState`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NamedPostFxPreset {
    pub name: String,
    pub stack: PostFxStack,
}

/// Real-time smoothstep interpolation between two [`PostFxStack`] states over `duration_s`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PostFxTransition {
    pub from: PostFxStack,
    pub to: PostFxStack,
    pub elapsed_s: f32,
    pub duration_s: f32,
}

impl PostFxTransition {
    /// Creates a new smooth Post-FX transition from `from` to `to` over `duration_s` seconds.
    pub fn new(from: PostFxStack, to: PostFxStack, duration_s: f32) -> Self {
        Self {
            from,
            to,
            elapsed_s: 0.0,
            duration_s: duration_s.max(0.0),
        }
    }

    /// Normalized linear progress (`0.0..=1.0`).
    pub fn progress(&self) -> f32 {
        if self.duration_s <= 1e-6 {
            1.0
        } else {
            (self.elapsed_s / self.duration_s).clamp(0.0, 1.0)
        }
    }

    /// Advances the transition by `dt` seconds and returns `(interpolated_stack, is_complete)`
    /// using Hermite smoothstep `t * t * (3 - 2 * t)`.
    pub fn step(&mut self, dt: f32) -> (PostFxStack, bool) {
        self.elapsed_s += dt.max(0.0);
        if self.duration_s <= 1e-6 {
            return (self.to.clone(), true);
        }
        let raw_t = (self.elapsed_s / self.duration_s).clamp(0.0, 1.0);
        let smooth_t = raw_t * raw_t * (3.0 - 2.0 * raw_t);
        let done = raw_t >= 1.0;
        let stack = if done {
            self.to.clone()
        } else {
            self.from.lerp(&self.to, smooth_t)
        };
        (stack, done)
    }
}

/// Real-time smoothstep time-of-day transition in Minecraft world ticks (`24000` ticks/day).
///
/// Enables accelerated Day -> Night / Night -> Dawn transitions without interrupting gameplay.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimeOfDayTransition {
    pub start_ticks: f64,
    pub target_ticks: f64,
    pub elapsed_s: f32,
    pub duration_s: f32,
}

impl TimeOfDayTransition {
    /// Creates a smooth time-of-day transition between `start_ticks` and `target_ticks`.
    pub fn new(start_ticks: f64, target_ticks: f64, duration_s: f32) -> Self {
        Self {
            start_ticks,
            target_ticks,
            elapsed_s: 0.0,
            duration_s: duration_s.max(0.0),
        }
    }

    /// Creates a forward-moving Minecraft day-cycle transition so the sun/moon always advances
    /// forward to `target_time_of_day` (`0..24000`) instead of rewinding backwards.
    pub fn forward_cycle(start_ticks: i64, target_time_of_day: i64, duration_s: f32) -> Self {
        let current_mod = start_ticks.rem_euclid(24_000);
        let target_mod = target_time_of_day.rem_euclid(24_000);
        let mut delta = target_mod - current_mod;
        if delta <= 0 {
            delta += 24_000;
        }
        Self::new(start_ticks as f64, (start_ticks + delta) as f64, duration_s)
    }

    /// Normalized linear progress (`0.0..=1.0`).
    pub fn progress(&self) -> f32 {
        if self.duration_s <= 1e-6 {
            1.0
        } else {
            (self.elapsed_s / self.duration_s).clamp(0.0, 1.0)
        }
    }

    /// Advances the transition by `dt` seconds and returns `(current_ticks, is_complete)`
    /// using Hermite smoothstep `t * t * (3 - 2 * t)`.
    pub fn step(&mut self, dt: f32) -> (i64, bool) {
        self.elapsed_s += dt.max(0.0);
        if self.duration_s <= 1e-6 {
            return (self.target_ticks.round() as i64, true);
        }
        let raw_t = f64::from((self.elapsed_s / self.duration_s).clamp(0.0, 1.0));
        let smooth_t = raw_t * raw_t * (3.0 - 2.0 * raw_t);
        let done = raw_t >= 1.0;
        let ticks = if done {
            self.target_ticks
        } else {
            self.start_ticks + (self.target_ticks - self.start_ticks) * smooth_t
        };
        (ticks.round() as i64, done)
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

/// Resolves named camera cut clips in `track` against a list of `(camera_id, camera_name)` pairs.
///
/// Matches exact camera names first, then falls back to trimmed ASCII case-insensitive comparison.
/// Returns `(camera_id, start_time, end_time)` tuples in track order, skipping unresolved cuts.
pub fn resolve_cut_camera_ids(
    track: &CameraCutTrack,
    camera_names: &[(u32, String)],
) -> Vec<(u32, f64, f64)> {
    let mut resolved = Vec::with_capacity(track.cuts.len());
    for cut in &track.cuts {
        let target = cut.camera_name.trim();
        let matched = camera_names
            .iter()
            .find(|(_, name)| name.trim() == target)
            .or_else(|| {
                camera_names
                    .iter()
                    .find(|(_, name)| name.trim().eq_ignore_ascii_case(target))
            });
        if let Some((cam_id, _)) = matched {
            resolved.push((*cam_id, cut.start_time, cut.end_time));
        }
    }
    resolved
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
    /// User-saved reusable Post-FX presets.
    #[serde(default)]
    pub custom_presets: Vec<NamedPostFxPreset>,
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

    /// Saves or updates a user-named custom Post-FX preset. Returns `false` if `name` is blank.
    pub fn save_custom_preset(&mut self, name: impl Into<String>, stack: PostFxStack) -> bool {
        let trimmed = name.into().trim().to_string();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(existing) = self
            .custom_presets
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(&trimmed))
        {
            existing.name = trimmed;
            existing.stack = stack;
        } else {
            self.custom_presets.push(NamedPostFxPreset {
                name: trimmed,
                stack,
            });
        }
        true
    }

    /// Applies a saved custom Post-FX preset by name (case-insensitive).
    pub fn apply_custom_preset(&mut self, name: &str) -> bool {
        if let Some(found) = self
            .custom_presets
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .cloned()
        {
            self.postfx = found.stack;
            true
        } else {
            false
        }
    }

    /// Removes a saved custom preset by index.
    pub fn remove_custom_preset(&mut self, idx: usize) -> Option<NamedPostFxPreset> {
        if idx < self.custom_presets.len() {
            Some(self.custom_presets.remove(idx))
        } else {
            None
        }
    }
}
