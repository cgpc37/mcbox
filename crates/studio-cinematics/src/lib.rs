//! Cinema 4D / Unreal-inspired 3D scene lighting, atmosphere & particle emitters,
//! camera lens/DoF presets, GPU Post-FX configuration, per-actor visual FX,
//! and multi-camera cut tracks.
//!
//! Strictly renderer-agnostic (no `wgpu` or `horizon-*` dependencies).

pub mod lights;
pub mod panels;
pub mod postfx;

pub use lights::{
    AtmosphereConfig, AtmospherePreset, LightKind, ParticleEmitter, ParticleKind, SceneLight,
    SceneLightingState, kelvin_to_rgb,
};
pub use panels::{CinematicsTab, cinematics_panel};
pub use postfx::{
    ActorVisualFx, CameraCutClip, CameraCutTrack, CameraLensConfig, CinematicsState,
    FULL_FRAME_SENSOR_HEIGHT_MM, LensPreset, PostFxPreset, PostFxStack,
    focal_mm_to_vertical_fov_deg,
};

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn kelvin_curve_sanity_warm_neutral_cool() {
        let candle = kelvin_to_rgb(1000.0);
        assert!(candle[0] > 0.95, "1000K should be strongly red: {candle:?}");
        assert!(
            candle[1] > 0.15 && candle[1] < 0.40,
            "1000K should have warm orange-red green channel: {candle:?}"
        );
        assert_eq!(candle[2], 0.0, "1000K should have zero blue: {candle:?}");

        let lantern = kelvin_to_rgb(2800.0);
        assert!(lantern[0] > lantern[1] && lantern[1] > lantern[2]);
        assert!(lantern[2] > 0.25);

        let daylight = kelvin_to_rgb(6500.0);
        assert!(
            daylight[0] > 0.95 && daylight[1] > 0.95 && daylight[2] > 0.95,
            "6500K should be near neutral white: {daylight:?}"
        );

        let cool_sky = kelvin_to_rgb(12000.0);
        assert!(
            cool_sky[2] > 0.98 && cool_sky[2] > cool_sky[0],
            "12000K should be cool blue-tinted: {cool_sky:?}"
        );

        // Out-of-range inputs clamp cleanly without NaN
        assert_eq!(kelvin_to_rgb(100.0), kelvin_to_rgb(1000.0));
        assert_eq!(kelvin_to_rgb(50000.0), kelvin_to_rgb(12000.0));
    }

    #[test]
    fn lens_presets_fov_and_letterbox_math() {
        assert_eq!(LensPreset::ALL.len(), 7);

        let f18 = LensPreset::UltraWide18mm.vertical_fov_deg();
        let f24 = LensPreset::Wide24mm.vertical_fov_deg();
        let f35 = LensPreset::Cinema35mm.vertical_fov_deg();
        let f50 = LensPreset::Standard50mm.vertical_fov_deg();
        let f85 = LensPreset::Portrait85mm.vertical_fov_deg();
        let f135 = LensPreset::Telephoto135mm.vertical_fov_deg();

        assert!(f18 > f24 && f24 > f35 && f35 > f50 && f50 > f85 && f85 > f135);
        assert!((f18 - 67.38).abs() < 0.1, "18mm vFOV expected ~67.38, got {f18}");
        assert!((f50 - 26.99).abs() < 0.1, "50mm vFOV expected ~26.99, got {f50}");
        assert!(
            (f135 - 10.16).abs() < 0.1,
            "135mm vFOV expected ~10.16, got {f135}"
        );

        assert!((LensPreset::Anamorphic239.letterbox_aspect() - 2.39).abs() < 1e-4);
        assert_eq!(LensPreset::Standard50mm.letterbox_aspect(), 0.0);

        let mut lens = CameraLensConfig::default();
        assert_eq!(lens.effective_dof_strength(), 0.0);
        lens.dof_enabled = true;
        lens.aperture_fstop = 1.4;
        let shallow = lens.effective_dof_strength();
        lens.aperture_fstop = 11.0;
        let deep = lens.effective_dof_strength();
        assert!(shallow > deep && deep > 0.0);
    }

    #[test]
    fn postfx_presets_identity_and_json_roundtrip() {
        let clean = PostFxStack::from_preset(PostFxPreset::Clean);
        assert!(clean.is_identity());

        for preset in [
            PostFxPreset::Cinema35mm,
            PostFxPreset::MoodyCave,
            PostFxPreset::Vhs1994,
            PostFxPreset::GlitchCyber,
            PostFxPreset::Ps1Retro,
            PostFxPreset::Noir,
        ] {
            let mut stack = PostFxStack::from_preset(preset);
            assert!(
                !stack.is_identity(),
                "Preset {preset:?} should not be identity"
            );
            stack.enabled = false;
            assert!(
                stack.is_identity(),
                "Disabled stack for {preset:?} should behave as identity"
            );
        }

        assert_eq!(PostFxPreset::from_name("vhs"), Some(PostFxPreset::Vhs1994));
        assert_eq!(
            PostFxPreset::from_name("PS1_Retro"),
            Some(PostFxPreset::Ps1Retro)
        );
        assert_eq!(PostFxPreset::from_name("unknown_fx"), None);

        // Full CinematicsState JSON roundtrip
        let mut state = CinematicsState {
            postfx: PostFxStack::from_preset(PostFxPreset::Vhs1994),
            ..Default::default()
        };
        state.lens.apply_preset(LensPreset::Anamorphic239);
        state.actor_fx.insert(
            "Hero".to_string(),
            ActorVisualFx {
                opacity: 0.75,
                tint_rgb: [0.4, 0.9, 1.0],
                glitch_jitter: 0.25,
                emissive_boost: 1.5,
                scale: 1.15,
            },
        );
        state.camera_cuts.add_cut(CameraCutClip {
            id: 1,
            camera_name: "Cam Wide".to_string(),
            start_time: 0.0,
            end_time: 5.0,
            color_rgb: [80, 140, 230],
            lens: LensPreset::Wide24mm,
        });

        let json = serde_json::to_string_pretty(&state).expect("serialize cinematics");
        let parsed: CinematicsState =
            serde_json::from_str(&json).expect("deserialize cinematics");
        assert_eq!(parsed, state);

        // Partial empty JSON falls back cleanly via #[serde(default)]
        let empty_parsed: CinematicsState =
            serde_json::from_str("{}").expect("empty object should deserialize with defaults");
        assert_eq!(empty_parsed, CinematicsState::default());
        assert!(!empty_parsed.lighting.lights.is_empty());
    }

    #[test]
    fn camera_cut_track_active_lookup() {
        let mut track = CameraCutTrack::default();
        assert!(track.active_camera_at(0.0).is_none());

        track.add_cut(CameraCutClip {
            id: 2,
            camera_name: "Camera 2".to_string(),
            start_time: 3.0,
            end_time: 6.5,
            color_rgb: [80, 180, 100],
            lens: LensPreset::Portrait85mm,
        });
        track.add_cut(CameraCutClip {
            id: 1,
            camera_name: "Camera 1".to_string(),
            start_time: 0.0,
            end_time: 3.0,
            color_rgb: [70, 130, 230],
            lens: LensPreset::Cinema35mm,
        });
        track.add_cut(CameraCutClip {
            id: 3,
            camera_name: "Camera 3".to_string(),
            start_time: 8.0,
            end_time: 10.0,
            color_rgb: [220, 160, 60],
            lens: LensPreset::Anamorphic239,
        });

        assert_eq!(
            track.active_camera_at(0.0).map(|c| c.id),
            Some(1)
        );
        assert_eq!(
            track.active_camera_at(2.99).map(|c| c.id),
            Some(1)
        );
        // Exact boundary 3.0 switches cleanly to Camera 2
        assert_eq!(
            track.active_camera_at(3.0).map(|c| c.id),
            Some(2)
        );
        // Gap [6.5..8.0): 6.5 resolves inclusive end of Camera 2, 7.2 is empty
        assert_eq!(
            track.active_camera_at(6.5).map(|c| c.id),
            Some(2)
        );
        assert!(track.active_camera_at(7.2).is_none());
        assert_eq!(
            track.active_camera_at(10.0).map(|c| c.id),
            Some(3)
        );
        assert!(track.active_camera_at(10.5).is_none());
    }

    #[test]
    fn scene_lighting_add_remove_and_rgb_u32_conversion() {
        let mut lighting = SceneLightingState::demo_studio_lights();
        assert_eq!(lighting.lights.len(), 2);
        assert_eq!(lighting.selected_light, Some(0));

        // Add a custom RGB light
        let idx = lighting.add_light(LightKind::Point, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(idx, 2);
        assert_eq!(lighting.selected_light, Some(2));
        {
            let light = lighting.selected_light_mut().unwrap();
            light.use_kelvin = false;
            light.color_rgb = [1.0, 0.5, 0.0];
            assert_eq!(light.effective_rgb(), [1.0, 0.5, 0.0]);
            assert_eq!(light.effective_rgb_u32(), 0x00FF_8000);

            light.use_kelvin = true;
            light.kelvin = 6500.0;
            let packed = light.effective_rgb_u32();
            let r = (packed >> 16) & 0xFF;
            let g = (packed >> 8) & 0xFF;
            let b = packed & 0xFF;
            assert!(r >= 245 && g >= 245 && b >= 245);
        }

        // Remove selected light updates selection safely
        let removed = lighting.remove_light(2);
        assert!(removed.is_some());
        assert_eq!(lighting.lights.len(), 2);
        assert_eq!(lighting.selected_light, Some(1));

        // Remove all lights clears selection
        lighting.remove_light(1);
        lighting.remove_light(0);
        assert!(lighting.lights.is_empty());
        assert_eq!(lighting.selected_light, None);

        // Emitters add/remove
        let e_idx = lighting.add_emitter(ParticleKind::Magic, Vec3::new(0.0, 1.5, 0.0));
        assert_eq!(lighting.emitters[e_idx].kind, ParticleKind::Magic);
        assert!(lighting.remove_emitter(e_idx).is_some());

        // Atmosphere preset check
        let cave = AtmosphereConfig::from_preset(AtmospherePreset::MoodyCave);
        assert!(cave.fog_enabled);
        assert!(cave.fog_end > cave.fog_start);
    }

    #[test]
    fn cinematics_panel_renders_headless_without_panic() {
        let ctx = egui::Context::default();
        let mut state = CinematicsState::default();
        let actors = vec!["Hero".to_string(), "Villain".to_string()];

        for tab in [
            CinematicsTab::Lights,
            CinematicsTab::AtmosphereFx,
            CinematicsTab::LensPostFx,
            CinematicsTab::ActorFx,
        ] {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.push_id(egui::IdSalt::new("test_cinematics"), |ui| {
                    ui.data_mut(|d| {
                        d.insert_temp(ui.scope_id().with("cinematics_active_tab"), tab);
                    });
                    cinematics_panel(ui, &mut state, &actors);
                });
            });
            output.textures_delta.clear();
        }
    }
}
