//! Play-in-Editor (`F5`) player controller backed by `studio-gameplay::PlayerController`,
//! real swept-AABB voxel physics (`VoxelQuery`), and Flashback-style gameplay recorder that
//! bakes live sessions into editable Timeline actor tracks.

use glam::{Vec2, Vec3};
use studio_gameplay::{
    ControllerInput, GameEvent, GameRules, PlayerController, RaycastHit, VoxelQuery,
};
use studio_timeline::{BoneId, Interpolation, RigPalette, RigTrack, Sequence};

/// A single sampled frame captured by the Flashback gameplay recorder.
#[derive(Clone, Copy, Debug)]
pub struct ReplaySample {
    pub time: f64,
    pub position: Vec3,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub walk_phase: f32,
    pub speed_norm: f32,
}

/// Recorded Flashback gameplay clip ready to bake into a keyframed `RigTrack` actor.
#[derive(Clone, Debug, Default)]
pub struct RecordedClip {
    pub samples: Vec<ReplaySample>,
}

impl RecordedClip {
    pub fn duration(&self) -> f64 {
        self.samples.last().map(|s| s.time).unwrap_or(0.0)
    }

    /// Converts the recorded Flashback gameplay clip into an editable keyframed `RigTrack`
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

/// Snapshot saved when entering Play-in-Editor (`F5`) so Stop restores the scene cleanly.
#[derive(Clone)]
pub struct PlaySnapshot {
    pub sequence: Sequence,
    pub time_of_day: f32,
    pub use_director_camera: bool,
}

/// Active Play-in-Editor session state: swept-AABB physics controller, camera, raycast hit,
/// NPC proximity prompt, and Flashback recorder.
pub struct PlaySession {
    pub snapshot: PlaySnapshot,
    pub controller: PlayerController,
    /// Facing yaw in degrees (`0.0` faces `+Z`, `+90.0` faces `+X`).
    pub yaw_deg: f32,
    /// Pitch in degrees (`positive` looks down, `negative` looks up).
    pub pitch_deg: f32,
    pub third_person: bool,
    pub walk_phase: f32,
    pub speed_norm: f32,
    pub skin_name: String,

    // Live Play Mode targeting & periodic behavior tick accumulator
    pub hovered_block: Option<RaycastHit>,
    pub nearby_npc: Option<(usize, String)>,
    pub tick_event_accum: f32,

    // Flashback live recorder state
    pub recording: bool,
    pub record_time: f64,
    pub record_accum: f64,
    pub current_clip: RecordedClip,
    pub trigger_was_inside: bool,
}

/// Per-frame player controls gathered from keyboard/mouse in Play Mode.
#[derive(Clone, Copy, Debug, Default)]
pub struct PlayerInput {
    pub forward: f32, // -1..+1 (W/S)
    pub strafe: f32,  // -1..+1 (D/A)
    pub jump: bool,
    pub sprint: bool,
    pub sneak: bool,
    pub fly_toggle: bool,
    pub look_dx: f32,
    pub look_dy: f32,
}

impl PlaySession {
    pub fn start(
        sequence: &Sequence,
        time_of_day: f32,
        use_director_camera: bool,
        spawn: Vec3,
    ) -> Self {
        let mut controller = PlayerController::new(spawn);
        controller.on_ground = true;
        Self {
            snapshot: PlaySnapshot {
                sequence: sequence.clone(),
                time_of_day,
                use_director_camera,
            },
            controller,
            yaw_deg: 148.0,
            pitch_deg: 4.0,
            third_person: false,
            walk_phase: 0.0,
            speed_norm: 0.0,
            skin_name: "alex".to_string(),
            hovered_block: None,
            nearby_npc: None,
            tick_event_accum: 0.0,
            recording: false,
            record_time: 0.0,
            record_accum: 0.0,
            current_clip: RecordedClip::default(),
            trigger_was_inside: false,
        }
    }

    pub fn player_pos(&self) -> Vec3 {
        self.controller.position
    }

    pub fn player_vel(&self) -> Vec3 {
        self.controller.velocity
    }

    pub fn on_ground(&self) -> bool {
        self.controller.on_ground
    }

    pub fn eye_position(&self) -> Vec3 {
        self.controller.eye_position()
    }

    /// Unit 3D look direction matching Minecraft / `PlayerController` yaw (`0=+Z`, `+PI/2=+X`).
    pub fn look_direction(&self) -> Vec3 {
        let yaw = self.yaw_deg.to_radians();
        let pitch = self.pitch_deg.to_radians();
        Vec3::new(
            yaw.sin() * pitch.cos(),
            -pitch.sin(),
            yaw.cos() * pitch.cos(),
        )
        .normalize_or_zero()
    }

    pub fn start_recording(&mut self) {
        self.recording = true;
        self.record_time = 0.0;
        self.record_accum = 0.0;
        self.current_clip = RecordedClip::default();
        self.push_sample();
    }

    pub fn stop_recording(&mut self) -> RecordedClip {
        if self.recording {
            self.push_sample();
            self.recording = false;
        }
        self.current_clip.clone()
    }

    fn push_sample(&mut self) {
        self.current_clip.samples.push(ReplaySample {
            time: self.record_time,
            position: self.controller.position,
            yaw_deg: self.yaw_deg,
            pitch_deg: self.pitch_deg,
            walk_phase: self.walk_phase,
            speed_norm: self.speed_norm,
        });
    }

    /// Steps player movement, swept-AABB voxel collisions, fluids, fall damage, procedural
    /// animation, and Flashback recording.
    pub fn step(
        &mut self,
        dt: f32,
        input: PlayerInput,
        rules: &GameRules,
        world: &dyn VoxelQuery,
    ) -> Vec<GameEvent> {
        let dt = dt.clamp(0.0001, 0.05);

        self.yaw_deg = (self.yaw_deg - input.look_dx * 0.35).rem_euclid(360.0);
        self.pitch_deg = (self.pitch_deg + input.look_dy * 0.28).clamp(-85.0, 85.0);

        let ctrl_input = ControllerInput {
            move_dir: Vec2::new(input.strafe, input.forward),
            yaw: self.yaw_deg.to_radians(),
            jump: input.jump,
            sprint: input.sprint,
            sneak: input.sneak,
            fly_toggle: input.fly_toggle,
        };
        let events = self.controller.step(&ctrl_input, rules, world, dt);

        // Procedural walk cycle driven by horizontal speed
        let vel = self.controller.velocity;
        let horiz_speed = Vec3::new(vel.x, 0.0, vel.z).length();
        let ref_walk = rules.walk_speed.max(1.0);
        let target_norm = (horiz_speed / ref_walk).clamp(0.0, 1.35);
        self.speed_norm += (target_norm - self.speed_norm) * (dt * 12.0).min(1.0);
        self.walk_phase += dt * horiz_speed * 2.3;

        // Flashback 20 Hz delta/pose capture
        if self.recording {
            self.record_time += dt as f64;
            self.record_accum += dt as f64;
            if self.record_accum >= 0.05 {
                self.record_accum -= 0.05;
                self.push_sample();
            }
        }

        events
    }

    /// Computes live Play Mode camera `(eye_position, look_target, fov_degrees)`.
    pub fn camera_view(&self) -> (Vec3, Vec3, f32) {
        let look_dir = self.look_direction();
        let eye_anchor = self.controller.eye_position();

        if self.third_person {
            let cam_pos = eye_anchor - look_dir * 4.2 + Vec3::new(0.0, 0.55, 0.0);
            let target = eye_anchor + look_dir * 2.0;
            (cam_pos, target, 65.0)
        } else {
            (eye_anchor, eye_anchor + look_dir * 4.0, 72.0)
        }
    }

    /// Builds a live procedural `RigTrack` representing the player's avatar in Third-Person view.
    pub fn build_player_avatar_rig(&self) -> RigTrack {
        let mut rig = RigTrack {
            name: "PlayMode_Player".to_string(),
            skin_name: self.skin_name.clone(),
            palette: RigPalette::steve(),
            bendable_limbs: true,
            ..Default::default()
        };
        rig.root_position
            .set_key(0.0, self.controller.position, Interpolation::Constant);
        rig.set_bone_rotation(
            BoneId::Root,
            0.0,
            Vec3::new(0.0, self.yaw_deg, 0.0),
            Interpolation::Constant,
        );
        rig.set_bone_rotation(
            BoneId::Head,
            0.0,
            Vec3::new(self.pitch_deg.clamp(-70.0, 70.0), 0.0, 0.0),
            Interpolation::Constant,
        );
        let swing = self.walk_phase.sin() * 38.0 * self.speed_norm;
        let knee = self.walk_phase.cos().max(0.0) * 28.0 * self.speed_norm;
        let knee_opp = ((-self.walk_phase.cos()).max(0.0)) * 28.0 * self.speed_norm;
        rig.set_bone_rotation(
            BoneId::LeftLeg,
            0.0,
            Vec3::new(swing, 0.0, 0.0),
            Interpolation::Constant,
        );
        rig.set_bone_rotation(
            BoneId::RightLeg,
            0.0,
            Vec3::new(-swing, 0.0, 0.0),
            Interpolation::Constant,
        );
        rig.set_bone_rotation(
            BoneId::RightArm,
            0.0,
            Vec3::new(swing * 0.72, 0.0, 4.0),
            Interpolation::Constant,
        );
        rig.set_bone_rotation(
            BoneId::LeftArm,
            0.0,
            Vec3::new(-swing * 0.72, 0.0, -4.0),
            Interpolation::Constant,
        );
        rig.set_limb_bend(BoneId::LeftLeg, 0.0, knee, Interpolation::Constant);
        rig.set_limb_bend(BoneId::RightLeg, 0.0, knee_opp, Interpolation::Constant);
        rig.set_limb_bend(
            BoneId::LeftArm,
            0.0,
            -18.0 - 10.0 * self.speed_norm,
            Interpolation::Constant,
        );
        rig.set_limb_bend(
            BoneId::RightArm,
            0.0,
            -18.0 - 10.0 * self.speed_norm,
            Interpolation::Constant,
        );
        rig
    }
}

/// Simple flat-floor [`VoxelQuery`] helper (used by standalone `studio-editor` and unit tests).
#[derive(Clone, Copy, Debug)]
pub struct FlatFloorVoxelQuery {
    pub floor_y: i32,
}

impl Default for FlatFloorVoxelQuery {
    fn default() -> Self {
        Self { floor_y: -1 }
    }
}

impl VoxelQuery for FlatFloorVoxelQuery {
    fn solid(&self, cell: glam::IVec3) -> bool {
        cell.y <= self.floor_y
    }

    fn fluid(&self, _cell: glam::IVec3) -> studio_gameplay::Fluid {
        studio_gameplay::Fluid::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::IVec3;

    struct MockWallWorld {
        floor_y: i32,
        wall_x: i32,
    }

    impl VoxelQuery for MockWallWorld {
        fn solid(&self, cell: IVec3) -> bool {
            cell.y <= self.floor_y || (cell.x == self.wall_x && cell.y >= 0 && cell.y <= 3)
        }

        fn fluid(&self, _cell: IVec3) -> studio_gameplay::Fluid {
            studio_gameplay::Fluid::None
        }
    }

    #[test]
    fn play_session_gravity_and_flashback_bake() {
        let seq = Sequence::demo();
        let rules = GameRules::default();
        let world = FlatFloorVoxelQuery::default();
        let mut play = PlaySession::start(&seq, 0.2, false, Vec3::new(0.5, 2.0, 0.5));
        play.controller.on_ground = false;
        play.start_recording();

        for _ in 0..45 {
            play.step(
                0.025,
                PlayerInput {
                    forward: 1.0,
                    ..Default::default()
                },
                &rules,
                &world,
            );
        }

        assert!(play.on_ground());
        assert!(play.player_pos().y.abs() < 1e-3);

        let clip = play.stop_recording();
        assert!(clip.samples.len() >= 15);
        assert!(clip.duration() >= 0.9);

        let rig = clip.bake_to_rig_track("Flashback_Clip_01", "alex");
        assert_eq!(rig.name, "Flashback_Clip_01");
        assert!(rig.root_position.key_times().len() >= 15);
    }

    #[test]
    fn play_session_respects_mock_voxel_wall_and_yaw_direction() {
        let seq = Sequence::demo();
        let rules = GameRules::default();
        let world = MockWallWorld {
            floor_y: -1,
            wall_x: 3,
        };
        let mut play = PlaySession::start(&seq, 0.2, false, Vec3::new(0.5, 0.0, 0.5));
        // Yaw = +90 deg faces +X toward the wall at x = 3
        play.yaw_deg = 90.0;
        play.pitch_deg = 0.0;
        assert!((play.look_direction() - Vec3::X).length() < 1e-3);

        for _ in 0..80 {
            play.step(
                1.0 / 60.0,
                PlayerInput {
                    forward: 1.0,
                    ..Default::default()
                },
                &rules,
                &world,
            );
        }

        // Player half-width is 0.3, so wall at x=3 stops center at x <= 2.7
        assert!(
            play.player_pos().x <= 2.705 && play.player_pos().x >= 2.65,
            "expected player stopped flush against x=3 wall at ~2.7, got {:?}",
            play.player_pos()
        );
    }
}
