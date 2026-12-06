//! Cinema 4D / Unreal-inspired 3D scene lights, blackbody Kelvin temperature,
//! volumetric atmosphere/fog presets, and particle emitters.

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Type of 3D cinematic light source.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum LightKind {
    /// Omnidirectional point light (lanterns, torches, candles, campfires).
    #[default]
    Point,
    /// Directional cone spotlight with soft inner/outer penumbra angles.
    Spot {
        direction: Vec3,
        inner_angle_deg: f32,
        outer_angle_deg: f32,
    },
    /// Rectangular softbox area light.
    Area {
        size: [f32; 2],
        direction: Vec3,
    },
    /// Directional sun/moon override controlled by azimuth and elevation angles.
    SunOverride {
        azimuth_deg: f32,
        elevation_deg: f32,
    },
}

impl LightKind {
    /// Default spotlight pointing down and slightly forward.
    pub fn default_spot() -> Self {
        Self::Spot {
            direction: Vec3::new(0.0, -0.85, -0.52).normalize(),
            inner_angle_deg: 18.0,
            outer_angle_deg: 36.0,
        }
    }

    /// Default studio area light softbox.
    pub fn default_area() -> Self {
        Self::Area {
            size: [2.5, 1.5],
            direction: Vec3::new(0.0, -0.7, -0.7).normalize(),
        }
    }

    /// Default directional sun override at warm golden-hour angle.
    pub fn default_sun_override() -> Self {
        Self::SunOverride {
            azimuth_deg: 42.0,
            elevation_deg: 28.0,
        }
    }

    /// Human-readable label for UI display.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Point => "Point",
            Self::Spot { .. } => "Spot",
            Self::Area { .. } => "Area",
            Self::SunOverride { .. } => "Sun Override",
        }
    }

    /// Compact 2-3 character badge for light lists.
    pub fn short_badge(&self) -> &'static str {
        match self {
            Self::Point => "PT",
            Self::Spot { .. } => "SP",
            Self::Area { .. } => "AR",
            Self::SunOverride { .. } => "SUN",
        }
    }

    /// Normalized world-space forward direction vector for directional lights.
    pub fn normalized_direction(&self) -> Option<Vec3> {
        match *self {
            Self::Point => None,
            Self::Spot { direction, .. } | Self::Area { direction, .. } => {
                let d = direction.normalize_or_zero();
                Some(if d.length_squared() < 1e-6 {
                    -Vec3::Y
                } else {
                    d
                })
            }
            Self::SunOverride {
                azimuth_deg,
                elevation_deg,
            } => {
                let az = azimuth_deg.to_radians();
                let el = elevation_deg.to_radians();
                let cos_el = el.cos();
                Some(Vec3::new(cos_el * az.sin(), -el.sin(), cos_el * az.cos()).normalize_or_zero())
            }
        }
    }
}

/// Converts a blackbody color temperature in Kelvin (`1000K..=12000K`) into linear/sRGB-normalized `[0.0..=1.0]` RGB
/// using the Tanner Helland approximation.
pub fn kelvin_to_rgb(kelvin: f32) -> [f32; 3] {
    let k = kelvin.clamp(1000.0, 12000.0);
    let temp = k / 100.0;

    let red = if temp <= 66.0 {
        255.0
    } else {
        329.698_73 * (temp - 60.0).powf(-0.133_204_76)
    };

    let green = if temp <= 66.0 {
        99.470_8 * temp.ln() - 161.119_57
    } else {
        288.122_16 * (temp - 60.0).powf(-0.075_514_85)
    };

    let blue = if temp >= 66.0 {
        255.0
    } else if temp <= 19.0 {
        0.0
    } else {
        138.517_73 * (temp - 10.0).ln() - 305.044_8
    };

    [
        (red / 255.0).clamp(0.0, 1.0),
        (green / 255.0).clamp(0.0, 1.0),
        (blue / 255.0).clamp(0.0, 1.0),
    ]
}

/// A movable, color-tunable 3D studio light with optional Kelvin temperature and volumetric cone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneLight {
    pub id: u32,
    pub name: String,
    pub enabled: bool,
    pub kind: LightKind,
    pub position: Vec3,
    pub color_rgb: [f32; 3],
    pub kelvin: f32,
    pub use_kelvin: bool,
    pub intensity: f32,
    pub range: f32,
    pub volumetric_cone: bool,
    pub volumetric_opacity: f32,
}

impl Default for SceneLight {
    fn default() -> Self {
        Self {
            id: 1,
            name: "Point 1".to_string(),
            enabled: true,
            kind: LightKind::Point,
            position: Vec3::new(0.0, 3.0, 0.0),
            color_rgb: [1.0, 0.92, 0.80],
            kelvin: 4200.0,
            use_kelvin: false,
            intensity: 1.2,
            range: 14.0,
            volumetric_cone: false,
            volumetric_opacity: 0.25,
        }
    }
}

impl SceneLight {
    /// Creates a new light with sensible defaults for the given [`LightKind`] and world position.
    pub fn new(id: u32, kind: LightKind, position: Vec3) -> Self {
        let name = format!("{} {}", kind.label(), id);
        let (kelvin, use_kelvin, volumetric_cone, range, intensity) = match &kind {
            LightKind::Point => (3200.0, true, false, 14.0, 1.35),
            LightKind::Spot { .. } => (6500.0, true, true, 18.0, 1.5),
            LightKind::Area { .. } => (5600.0, true, false, 16.0, 1.15),
            LightKind::SunOverride { .. } => (5200.0, true, false, 128.0, 1.2),
        };
        let color_rgb = kelvin_to_rgb(kelvin);
        Self {
            id,
            name,
            enabled: true,
            kind,
            position,
            color_rgb,
            kelvin,
            use_kelvin,
            intensity,
            range,
            volumetric_cone,
            volumetric_opacity: 0.28,
        }
    }

    /// Returns the active RGB color `[0.0..=1.0]` respecting `use_kelvin`.
    pub fn effective_rgb(&self) -> [f32; 3] {
        if self.use_kelvin {
            kelvin_to_rgb(self.kelvin)
        } else {
            [
                self.color_rgb[0].clamp(0.0, 1.0),
                self.color_rgb[1].clamp(0.0, 1.0),
                self.color_rgb[2].clamp(0.0, 1.0),
            ]
        }
    }

    /// Returns packed `0x00RRGGBB` matching Horizon's `dynamic_light::select_colored`.
    pub fn effective_rgb_u32(&self) -> u32 {
        let [r, g, b] = self.effective_rgb();
        let rb = (r.clamp(0.0, 1.0) * 255.0).round() as u32;
        let gb = (g.clamp(0.0, 1.0) * 255.0).round() as u32;
        let bb = (b.clamp(0.0, 1.0) * 255.0).round() as u32;
        (rb << 16) | (gb << 8) | bb
    }
}

/// Built-in environmental atmosphere & fog mood presets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AtmospherePreset {
    #[default]
    ClearDay,
    GoldenSunset,
    MoodyCave,
    FoggyForest,
    NeonNight,
    Custom,
}

impl AtmospherePreset {
    /// All built-in selectable atmosphere presets (excluding `Custom`).
    pub const PRESETS: &'static [Self] = &[
        Self::ClearDay,
        Self::GoldenSunset,
        Self::MoodyCave,
        Self::FoggyForest,
        Self::NeonNight,
    ];

    /// All variants including `Custom`.
    pub const ALL: &'static [Self] = &[
        Self::ClearDay,
        Self::GoldenSunset,
        Self::MoodyCave,
        Self::FoggyForest,
        Self::NeonNight,
        Self::Custom,
    ];

    /// Human-readable label for UI display.
    pub fn label(self) -> &'static str {
        match self {
            Self::ClearDay => "Clear Day",
            Self::GoldenSunset => "Golden Sunset",
            Self::MoodyCave => "Moody Cave",
            Self::FoggyForest => "Foggy Forest",
            Self::NeonNight => "Neon Night",
            Self::Custom => "Custom",
        }
    }
}

/// Fog, aerial haze, and ambient color tint settings for the scene.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AtmosphereConfig {
    pub preset: AtmospherePreset,
    pub fog_enabled: bool,
    pub fog_color: [f32; 3],
    pub fog_start: f32,
    pub fog_end: f32,
    pub haze_intensity: f32,
    pub ambient_tint: [f32; 3],
}

impl Default for AtmosphereConfig {
    fn default() -> Self {
        Self::from_preset(AtmospherePreset::ClearDay)
    }
}

impl AtmosphereConfig {
    /// Builds an [`AtmosphereConfig`] tuned to the given [`AtmospherePreset`].
    pub fn from_preset(preset: AtmospherePreset) -> Self {
        match preset {
            AtmospherePreset::ClearDay => Self {
                preset,
                fog_enabled: false,
                fog_color: [0.70, 0.82, 0.96],
                fog_start: 48.0,
                fog_end: 180.0,
                haze_intensity: 0.08,
                ambient_tint: [1.0, 1.0, 1.0],
            },
            AtmospherePreset::GoldenSunset => Self {
                preset,
                fog_enabled: true,
                fog_color: [0.95, 0.58, 0.32],
                fog_start: 22.0,
                fog_end: 110.0,
                haze_intensity: 0.35,
                ambient_tint: [1.0, 0.82, 0.64],
            },
            AtmospherePreset::MoodyCave => Self {
                preset,
                fog_enabled: true,
                fog_color: [0.06, 0.07, 0.11],
                fog_start: 6.0,
                fog_end: 34.0,
                haze_intensity: 0.55,
                ambient_tint: [0.42, 0.48, 0.62],
            },
            AtmospherePreset::FoggyForest => Self {
                preset,
                fog_enabled: true,
                fog_color: [0.58, 0.68, 0.64],
                fog_start: 10.0,
                fog_end: 58.0,
                haze_intensity: 0.62,
                ambient_tint: [0.80, 0.90, 0.85],
            },
            AtmospherePreset::NeonNight => Self {
                preset,
                fog_enabled: true,
                fog_color: [0.08, 0.04, 0.18],
                fog_start: 12.0,
                fog_end: 64.0,
                haze_intensity: 0.45,
                ambient_tint: [0.64, 0.52, 0.98],
            },
            AtmospherePreset::Custom => Self {
                preset,
                fog_enabled: true,
                fog_color: [0.55, 0.65, 0.78],
                fog_start: 20.0,
                fog_end: 96.0,
                haze_intensity: 0.25,
                ambient_tint: [1.0, 1.0, 1.0],
            },
        }
    }
}

/// Visual particle emitter archetype.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ParticleKind {
    #[default]
    Fire,
    Smoke,
    Magic,
    Dust,
    Embers,
    Snow,
}

impl ParticleKind {
    /// All particle emitter kinds.
    pub const ALL: &'static [Self] = &[
        Self::Fire,
        Self::Smoke,
        Self::Magic,
        Self::Dust,
        Self::Embers,
        Self::Snow,
    ];

    /// Human-readable label for UI display.
    pub fn label(self) -> &'static str {
        match self {
            Self::Fire => "Fire",
            Self::Smoke => "Smoke",
            Self::Magic => "Magic",
            Self::Dust => "Dust",
            Self::Embers => "Embers",
            Self::Snow => "Snow",
        }
    }

    /// Default signature tint color for this particle kind.
    pub fn default_color(self) -> [f32; 3] {
        match self {
            Self::Fire => [1.0, 0.52, 0.12],
            Self::Smoke => [0.36, 0.38, 0.42],
            Self::Magic => [0.58, 0.32, 1.0],
            Self::Dust => [0.85, 0.78, 0.64],
            Self::Embers => [1.0, 0.30, 0.08],
            Self::Snow => [0.92, 0.96, 1.0],
        }
    }
}

/// 3D world-space volumetric/additive particle emitter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParticleEmitter {
    pub id: u32,
    pub name: String,
    pub enabled: bool,
    pub kind: ParticleKind,
    pub position: Vec3,
    pub color_rgb: [f32; 3],
    pub rate: f32,
    pub size: f32,
    pub spread: f32,
    pub rise_speed: f32,
}

impl Default for ParticleEmitter {
    fn default() -> Self {
        Self::new(1, ParticleKind::Fire, Vec3::ZERO)
    }
}

impl ParticleEmitter {
    /// Creates a particle emitter tuned to the given [`ParticleKind`].
    pub fn new(id: u32, kind: ParticleKind, position: Vec3) -> Self {
        let (rate, size, spread, rise_speed) = match kind {
            ParticleKind::Fire => (24.0, 0.45, 0.45, 1.8),
            ParticleKind::Smoke => (14.0, 0.72, 0.65, 1.2),
            ParticleKind::Magic => (18.0, 0.28, 1.15, 0.9),
            ParticleKind::Dust => (12.0, 0.16, 2.40, 0.15),
            ParticleKind::Embers => (20.0, 0.14, 0.85, 2.3),
            ParticleKind::Snow => (30.0, 0.18, 3.60, -1.1),
        };
        Self {
            id,
            name: format!("{} {}", kind.label(), id),
            enabled: true,
            kind,
            position,
            color_rgb: kind.default_color(),
            rate,
            size,
            spread,
            rise_speed,
        }
    }
}

/// Complete scene lighting, atmosphere, and particle emitter collection.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneLightingState {
    pub lights: Vec<SceneLight>,
    pub selected_light: Option<usize>,
    pub next_id: u32,
    pub atmosphere: AtmosphereConfig,
    pub emitters: Vec<ParticleEmitter>,
}

impl Default for SceneLightingState {
    fn default() -> Self {
        Self::demo_studio_lights()
    }
}

impl SceneLightingState {
    /// Creates a balanced studio lighting rig: a warm 2800K lantern point light,
    /// a cool 7800K rim spotlight with volumetric cone, and a standby campfire emitter.
    pub fn demo_studio_lights() -> Self {
        let warm_kelvin = 2800.0;
        let rim_kelvin = 7800.0;

        let warm_lantern = SceneLight {
            id: 1,
            name: "Warm Lantern".to_string(),
            enabled: true,
            kind: LightKind::Point,
            position: Vec3::new(2.4, 2.2, 1.8),
            color_rgb: kelvin_to_rgb(warm_kelvin),
            kelvin: warm_kelvin,
            use_kelvin: true,
            intensity: 1.4,
            range: 14.0,
            volumetric_cone: false,
            volumetric_opacity: 0.25,
        };

        let rim_spot = SceneLight {
            id: 2,
            name: "Rim Spot".to_string(),
            enabled: true,
            kind: LightKind::Spot {
                direction: Vec3::new(0.55, -0.72, -0.42).normalize(),
                inner_angle_deg: 18.0,
                outer_angle_deg: 36.0,
            },
            position: Vec3::new(-3.2, 4.6, 2.8),
            color_rgb: kelvin_to_rgb(rim_kelvin),
            kelvin: rim_kelvin,
            use_kelvin: true,
            intensity: 1.25,
            range: 18.0,
            volumetric_cone: true,
            volumetric_opacity: 0.30,
        };

        let mut campfire = ParticleEmitter::new(3, ParticleKind::Fire, Vec3::new(2.4, 0.25, 1.8));
        campfire.name = "Campfire".to_string();
        campfire.enabled = false;

        Self {
            lights: vec![warm_lantern, rim_spot],
            selected_light: Some(0),
            next_id: 4,
            atmosphere: AtmosphereConfig::from_preset(AtmospherePreset::ClearDay),
            emitters: vec![campfire],
        }
    }

    /// Adds a new light at `pos`, selects it, and returns its index.
    pub fn add_light(&mut self, kind: LightKind, pos: Vec3) -> usize {
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        let light = SceneLight::new(id, kind, pos);
        self.lights.push(light);
        let idx = self.lights.len() - 1;
        self.selected_light = Some(idx);
        idx
    }

    /// Removes the light at `index` and updates `selected_light` safely.
    pub fn remove_light(&mut self, index: usize) -> Option<SceneLight> {
        if index >= self.lights.len() {
            return None;
        }
        let removed = self.lights.remove(index);
        self.selected_light = if self.lights.is_empty() {
            None
        } else {
            match self.selected_light {
                Some(sel) if sel >= self.lights.len() => Some(self.lights.len() - 1),
                Some(sel) if sel > index => Some(sel - 1),
                other => other,
            }
        };
        Some(removed)
    }

    /// Adds a new particle emitter at `pos` and returns its index.
    pub fn add_emitter(&mut self, kind: ParticleKind, pos: Vec3) -> usize {
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        self.emitters.push(ParticleEmitter::new(id, kind, pos));
        self.emitters.len() - 1
    }

    /// Removes the particle emitter at `index`.
    pub fn remove_emitter(&mut self, index: usize) -> Option<ParticleEmitter> {
        if index >= self.emitters.len() {
            return None;
        }
        Some(self.emitters.remove(index))
    }

    /// Returns a shared reference to the currently selected light, if valid.
    pub fn selected_light_ref(&self) -> Option<&SceneLight> {
        self.selected_light.and_then(|i| self.lights.get(i))
    }

    /// Returns a mutable reference to the currently selected light, if valid.
    pub fn selected_light_mut(&mut self) -> Option<&mut SceneLight> {
        self.selected_light.and_then(|i| self.lights.get_mut(i))
    }
}
