//! Flashback-style gameplay motion recorder for real Horizon (`horizon-client`) sessions.
//!
//! Captures live player/entity pose samples streamed from Horizon and bakes them into editable,
//! keyframed [`RigTrack`] actors on the Studio Timeline (zero duplicate physics).

use glam::Vec3;
use studio_timeline::{BoneId, Interpolation, RigPalette, RigTrack};

/// A single sampled frame captured by the Flashback motion recorder from live Horizon telemetry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReplaySample {
    pub time: f64,
    pub position: Vec3,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub walk_phase: f32,
    pub speed_norm: f32,
}

/// Recorded Flashback clip ready to bake into an editable keyframed [`RigTrack`] actor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecordedClip {
    pub samples: Vec<ReplaySample>,
}

impl RecordedClip {
    pub fn duration(&self) -> f64 {
        self.samples.last().map(|s| s.time).unwrap_or(0.0)
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }

    pub fn push_sample(&mut self, sample: ReplaySample) {
        self.samples.push(sample);
    }

    /// Converts the recorded Flashback clip into an editable keyframed [`RigTrack`]
    /// on the Studio Timeline (preserving root motion, yaw, head pitch, and walk cycle).
    pub fn bake_to_rig_track(&self, name: &str, skin_name: &str) -> RigTrack {
        let mut rig = RigTrack {
            name: name.to_string(),
            skin_name: skin_name.to_string(),
            palette: RigPalette::steve(),
            bendable_limbs: true,
            ..Default::default()
        };

        for s in &self.samples {
            rig.root_position
                .set_key(s.time, s.position, Interpolation::Linear);
            rig.set_bone_rotation(
                BoneId::Root,
                s.time,
                Vec3::new(0.0, s.yaw_deg, 0.0),
                Interpolation::Linear,
            );
            rig.set_bone_rotation(
                BoneId::Head,
                s.time,
                Vec3::new(s.pitch_deg.clamp(-70.0, 70.0), 0.0, 0.0),
                Interpolation::Linear,
            );

            let swing = s.walk_phase.sin() * 38.0 * s.speed_norm;
            let knee = (s.walk_phase.cos().max(0.0)) * 28.0 * s.speed_norm;
            let knee_opp = ((-s.walk_phase.cos()).max(0.0)) * 28.0 * s.speed_norm;

            rig.set_bone_rotation(
                BoneId::LeftLeg,
                s.time,
                Vec3::new(swing, 0.0, 0.0),
                Interpolation::Linear,
            );
            rig.set_bone_rotation(
                BoneId::RightLeg,
                s.time,
                Vec3::new(-swing, 0.0, 0.0),
                Interpolation::Linear,
            );
            rig.set_bone_rotation(
                BoneId::RightArm,
                s.time,
                Vec3::new(swing * 0.72, 0.0, 4.0),
                Interpolation::Linear,
            );
            rig.set_bone_rotation(
                BoneId::LeftArm,
                s.time,
                Vec3::new(-swing * 0.72, 0.0, -4.0),
                Interpolation::Linear,
            );
            rig.set_limb_bend(BoneId::LeftLeg, s.time, knee, Interpolation::Linear);
            rig.set_limb_bend(BoneId::RightLeg, s.time, knee_opp, Interpolation::Linear);
            rig.set_limb_bend(
                BoneId::LeftArm,
                s.time,
                -18.0 - 10.0 * s.speed_norm,
                Interpolation::Linear,
            );
            rig.set_limb_bend(
                BoneId::RightArm,
                s.time,
                -18.0 - 10.0 * s.speed_norm,
                Interpolation::Linear,
            );
        }

        rig
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_clip_duration_and_bake_to_rig_track() {
        let mut clip = RecordedClip::default();
        assert!(clip.is_empty());
        assert_eq!(clip.duration(), 0.0);

        for i in 0..20 {
            let t = i as f64 * 0.05;
            clip.push_sample(ReplaySample {
                time: t,
                position: Vec3::new(t as f32 * 4.3, 64.0, 2.0),
                yaw_deg: -90.0,
                pitch_deg: 5.0,
                walk_phase: i as f32 * 0.45,
                speed_norm: 1.0,
            });
        }

        assert!(!clip.is_empty());
        assert!((clip.duration() - 0.95).abs() < 1e-6);

        let rig = clip.bake_to_rig_track("Horizon_Replay_01", "alex");
        assert_eq!(rig.name, "Horizon_Replay_01");
        assert_eq!(rig.skin_name, "alex");
        assert_eq!(rig.root_position.key_times().len(), 20);
        let end_pos = rig.root_position.sample(0.95, Vec3::ZERO);
        assert!((end_pos.y - 64.0).abs() < 1e-3);
        assert!(end_pos.x > 3.5);
    }
}
