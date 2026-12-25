//! Deterministic 120 Hz unicycle balance, curved-bridge carving, rotating-disc coupling,
//! pendulum collision, and celebration camera engine for **MCBOX Wheelie — Sky Balance**.

use super::course::build_wheelie_course;
use super::types::{
    WHEELIE_WHEEL_RADIUS, WheelieCameraPose, WheelieConfig, WheelieCourse, WheelieInput,
    WheelieParticle, WheeliePhase, WheelieSoundEvent, WheelieStepEvents, WheelieSurfaceKind,
    WheelieUiAction,
};
use glam::{IVec3, Vec3};
use std::f32::consts::PI;

/// Live runtime state & simulation engine for **MCBOX Wheelie — Sky Balance**.
#[derive(Clone, Debug)]
pub struct WheelieEngine {
    pub origin: IVec3,
    pub config: WheelieConfig,
    pub course: WheelieCourse,
    pub phase: WheeliePhase,

    // Wheel kinematics (pos is the ground contact patch directly under the bottom of the wheel!)
    pub pos: Vec3,
    pub vel: Vec3,
    /// Horizontal travel heading in radians (`0.0 = -Z North`, `+PI/2 = +X East`).
    pub heading_rad: f32,
    /// Angular heading velocity for rider head-look & camera bank.
    pub heading_vel: f32,
    /// Forward rolling speed in blocks/sec (`1 block/sec = 3.6 km/h`).
    pub speed: f32,
    /// Cumulative wheel rolling angle in radians (rotates the 3D wheel & drives Steve's feet!).
    pub wheel_spin_rad: f32,

    // Inverted-pendulum balance state
    /// Lateral roll angle of the wheel + rider in radians (`-0.85..+0.85`; `+` = leaning right).
    pub tilt_rad: f32,
    /// Lateral roll angular velocity in rad/s.
    pub tilt_vel: f32,
    /// Normalized balance danger intensity `[0.0..1.0]` for HUD needle pulse & rider arm flail.
    pub wobble_intensity: f32,

    // Grounding, jumping & animation juice
    pub grounded: bool,
    pub surface_kind: WheelieSurfaceKind,
    pub coyote_timer: f32,
    pub jump_buffer: f32,
    pub landing_squash: f32,
    pub rider_step_phase: f32,
    pub knockback_flash: f32,

    // Run progress & scoring
    pub sim_time_s: f32,
    pub run_time_s: f32,
    pub final_time_s: Option<f32>,
    pub falls: u32,
    pub active_checkpoint: usize,
    pub checkpoint_banner_text: Option<String>,
    pub checkpoint_banner_timer: f32,
    pub fall_timer: f32,
    pub victory_timer: f32,
    pub roll_sound_accum: f32,

    // Smoothed camera state
    pub cam_pos_smooth: Vec3,
    pub cam_target_smooth: Vec3,
    pub cam_roll_smooth: f32,
    pub cam_fov_smooth: f32,

    // Lightweight 3D dust/spark/confetti particles
    pub particles: Vec<WheelieParticle>,
    rng_state: u32,
}

impl WheelieEngine {
    pub fn new(origin: IVec3) -> Self {
        Self::with_config(origin, WheelieConfig::default())
    }

    pub fn with_config(origin: IVec3, config: WheelieConfig) -> Self {
        let course = build_wheelie_course(origin);
        let start = course.checkpoints[0];
        let mut engine = Self {
            origin,
            config,
            course,
            phase: WheeliePhase::Ready,
            pos: start.respawn_pos,
            vel: Vec3::ZERO,
            heading_rad: start.respawn_heading_rad,
            heading_vel: 0.0,
            speed: 0.0,
            wheel_spin_rad: 0.0,
            tilt_rad: 0.0,
            tilt_vel: 0.0,
            wobble_intensity: 0.0,
            grounded: true,
            surface_kind: WheelieSurfaceKind::Wood,
            coyote_timer: 0.14,
            jump_buffer: 0.0,
            landing_squash: 0.0,
            rider_step_phase: 0.0,
            knockback_flash: 0.0,
            sim_time_s: 0.0,
            run_time_s: 0.0,
            final_time_s: None,
            falls: 0,
            active_checkpoint: 0,
            checkpoint_banner_text: None,
            checkpoint_banner_timer: 0.0,
            fall_timer: 0.0,
            victory_timer: 0.0,
            roll_sound_accum: 0.0,
            cam_pos_smooth: Vec3::ZERO,
            cam_target_smooth: Vec3::ZERO,
            cam_roll_smooth: 0.0,
            cam_fov_smooth: 56.0,
            particles: Vec::with_capacity(96),
            rng_state: 0x5748_4545,
        };
        engine.snap_camera_to_wheel();
        engine
    }

    /// Resets the entire run back to the Start Dock (preserves `config.best_time_s`).
    pub fn restart_run(&mut self) {
        let start = self.course.checkpoints[0];
        self.phase = WheeliePhase::Ready;
        self.pos = start.respawn_pos;
        self.vel = Vec3::ZERO;
        self.heading_rad = start.respawn_heading_rad;
        self.heading_vel = 0.0;
        self.speed = 0.0;
        self.wheel_spin_rad = 0.0;
        self.tilt_rad = 0.0;
        self.tilt_vel = 0.0;
        self.wobble_intensity = 0.0;
        self.grounded = true;
        self.surface_kind = WheelieSurfaceKind::Wood;
        self.coyote_timer = 0.14;
        self.jump_buffer = 0.0;
        self.landing_squash = 0.0;
        self.knockback_flash = 0.0;
        self.run_time_s = 0.0;
        self.final_time_s = None;
        self.falls = 0;
        self.active_checkpoint = 0;
        self.checkpoint_banner_text = None;
        self.checkpoint_banner_timer = 0.0;
        self.fall_timer = 0.0;
        self.victory_timer = 0.0;
        self.particles.clear();
        self.snap_camera_to_wheel();
    }

    /// Respawns instantaneously at the last reached checkpoint (keeping run timer & falls count).
    pub fn respawn_at_checkpoint(&mut self) {
        let cp = self
            .course
            .checkpoints
            .get(self.active_checkpoint)
            .copied()
            .unwrap_or(self.course.checkpoints[0]);
        self.pos = cp.respawn_pos;
        self.vel = Vec3::ZERO;
        self.heading_rad = cp.respawn_heading_rad;
        self.heading_vel = 0.0;
        self.speed = 0.0;
        self.tilt_rad = 0.0;
        self.tilt_vel = 0.0;
        self.wobble_intensity = 0.0;
        self.grounded = true;
        self.surface_kind = WheelieSurfaceKind::Wood;
        self.coyote_timer = 0.14;
        self.jump_buffer = 0.0;
        self.landing_squash = 0.22;
        self.fall_timer = 0.0;
        self.phase = if self.run_time_s > 0.01 {
            WheeliePhase::Playing
        } else {
            WheeliePhase::Ready
        };
        self.snap_camera_to_wheel();
    }

    /// Stages the wheel cleanly at a showcase preset spot along the sky course for deterministic
    /// visual GPU verification (`"start"`, `"curve"`, `"discs"`, `"pendulums"`, `"victory"`).
    pub fn stage_showcase_preset(&mut self, preset: &str) {
        let ox = self.origin.x as f32;
        let oy = self.origin.y as f32;
        let oz = self.origin.z as f32;
        match preset {
            "start" => {
                self.restart_run();
                self.phase = WheeliePhase::Playing;
                self.pos = Vec3::new(ox + 0.5, oy, oz - 6.8);
                self.heading_rad = 0.0;
                self.speed = 10.6;
                self.run_time_s = 1.9;
                self.tilt_rad = -0.05;
                self.wheel_spin_rad = 11.2;
                self.rider_step_phase = 14.0;
                self.snap_camera_to_wheel();
            }
            "curve" => {
                self.restart_run();
                self.phase = WheeliePhase::Playing;
                // Mid-way around the 90° Metallic Grate Curve leaning cleanly into the right bank!
                let ang = 1.24 * PI;
                let r = 7.0;
                self.pos = Vec3::new(ox + 7.5 + r * ang.cos(), oy, oz - 52.5 + r * ang.sin());
                self.heading_rad = 0.24 * PI;
                self.speed = 10.1;
                self.run_time_s = 9.8;
                self.tilt_rad = 0.22;
                self.surface_kind = WheelieSurfaceKind::Metal;
                self.wheel_spin_rad = 42.5;
                self.rider_step_phase = 54.0;
                self.snap_camera_to_wheel();
            }
            "discs" => {
                self.restart_run();
                self.phase = WheeliePhase::Playing;
                self.active_checkpoint = 1;
                self.pos = Vec3::new(ox + 47.0, oy, oz - 74.8);
                self.heading_rad = 0.04;
                self.speed = 10.2;
                self.run_time_s = 19.6;
                self.tilt_rad = -0.14;
                self.sim_time_s = 4.2;
                self.surface_kind = WheelieSurfaceKind::Metal;
                self.wheel_spin_rad = 84.0;
                self.rider_step_phase = 98.0;
                self.snap_camera_to_wheel();
            }
            "pendulums" => {
                self.restart_run();
                self.phase = WheeliePhase::Playing;
                self.active_checkpoint = 2;
                self.pos = Vec3::new(ox + 47.0, oy, oz - 96.4);
                self.heading_rad = 0.0;
                self.speed = 10.4;
                self.run_time_s = 23.8;
                self.tilt_rad = 0.11;
                self.sim_time_s = 1.15;
                self.surface_kind = WheelieSurfaceKind::Metal;
                self.wheel_spin_rad = 112.0;
                self.rider_step_phase = 126.0;
                self.snap_camera_to_wheel();
            }
            "victory" => {
                self.restart_run();
                self.phase = WheeliePhase::Victory;
                self.active_checkpoint = 2;
                self.pos = self.course.finish_stop_pos;
                self.heading_rad = 0.0;
                self.speed = 0.0;
                self.tilt_rad = 0.0;
                self.run_time_s = 32.4;
                self.final_time_s = Some(32.4);
                self.config.best_time_s = Some(32.4);
                self.falls = 0;
                self.victory_timer = 2.6;
                self.wheel_spin_rad = 0.35;
                self.snap_camera_to_wheel();
            }
            _ => {}
        }
    }

    /// Forward horizontal unit vector for the current wheel heading (`0 = -Z`, `+PI/2 = +X`).
    #[inline]
    pub fn forward_dir(&self) -> Vec3 {
        Vec3::new(self.heading_rad.sin(), 0.0, -self.heading_rad.cos())
    }

    /// Right horizontal unit vector perpendicular to [`Self::forward_dir`].
    #[inline]
    pub fn right_dir(&self) -> Vec3 {
        Vec3::new(self.heading_rad.cos(), 0.0, self.heading_rad.sin())
    }

    /// Live speedometer readout in `km/h` (`1 block/sec = 3.6 km/h`, matching reference `0..45 km/h`).
    #[inline]
    pub fn speed_kmh(&self) -> f32 {
        (self.speed.abs() * 3.6).clamp(0.0, 65.0)
    }

    /// Normalized needle value `[-1.0 .. +1.0]` for the top-center curved balance gauge.
    #[inline]
    pub fn balance_needle_norm(&self) -> f32 {
        (self.tilt_rad / 0.72).clamp(-1.0, 1.0)
    }

    /// Applies an action triggered by the egui HUD / Pause / Victory UI.
    pub fn apply_ui_action(&mut self, action: WheelieUiAction) -> WheelieStepEvents {
        let mut ev = WheelieStepEvents::default();
        match action {
            WheelieUiAction::None => {}
            WheelieUiAction::TogglePause => match self.phase {
                WheeliePhase::Playing | WheeliePhase::Ready => {
                    self.phase = WheeliePhase::Paused;
                    ev.sounds.push(Self::snd("minecraft:ui.button.click", None, 0.55, 1.0));
                }
                WheeliePhase::Paused => {
                    self.phase = if self.run_time_s > 0.01 {
                        WheeliePhase::Playing
                    } else {
                        WheeliePhase::Ready
                    };
                    ev.sounds.push(Self::snd("minecraft:ui.button.click", None, 0.55, 1.15));
                }
                _ => {}
            },
            WheelieUiAction::Resume => {
                if self.phase == WheeliePhase::Paused {
                    self.phase = if self.run_time_s > 0.01 {
                        WheeliePhase::Playing
                    } else {
                        WheeliePhase::Ready
                    };
                    ev.sounds.push(Self::snd("minecraft:ui.button.click", None, 0.55, 1.15));
                }
            }
            WheelieUiAction::RespawnCheckpoint => {
                self.respawn_at_checkpoint();
                ev.sounds.push(Self::snd(
                    "minecraft:entity.experience_orb.pickup",
                    Some(self.pos),
                    0.55,
                    0.95,
                ));
            }
            WheelieUiAction::RideAgain => {
                self.restart_run();
                ev.sounds.push(Self::snd("minecraft:ui.button.click", None, 0.65, 1.12));
                ev.sounds.push(Self::snd(
                    "minecraft:block.note_block.chime",
                    Some(self.pos),
                    0.65,
                    1.2,
                ));
            }
            WheelieUiAction::SwitchSkin => {
                self.config.rider_skin = if self.config.rider_skin.eq_ignore_ascii_case("alex") {
                    "steve".to_string()
                } else {
                    "alex".to_string()
                };
                ev.sounds.push(Self::snd("minecraft:ui.button.click", None, 0.55, 1.25));
            }
        }
        ev
    }

    /// Advances the simulation by `dt` seconds with fixed-substep determinism.
    pub fn step(&mut self, dt: f32, input: WheelieInput) -> WheelieStepEvents {
        let mut ev = WheelieStepEvents::default();
        let dt = dt.clamp(0.0, 0.05);

        if input.pause_toggled
            && matches!(
                self.phase,
                WheeliePhase::Ready | WheeliePhase::Playing | WheeliePhase::Paused
            )
        {
            return self.apply_ui_action(WheelieUiAction::TogglePause);
        }

        if self.phase == WheeliePhase::Paused {
            return ev;
        }

        if input.respawn_pressed
            && matches!(self.phase, WheeliePhase::Playing | WheeliePhase::Falling)
        {
            self.falls = self.falls.saturating_add(1);
            self.respawn_at_checkpoint();
            ev.sounds.push(Self::snd(
                "minecraft:entity.enderman.teleport",
                Some(self.pos),
                0.45,
                1.25,
            ));
            return ev;
        }

        // Fixed 120 Hz substeps so inverted-pendulum balance & jump arcs never vary with FPS!
        let substeps = ((dt / (1.0 / 120.0)).ceil() as usize).clamp(1, 6);
        let sub_dt = dt / substeps as f32;
        for s in 0..substeps {
            let mut sub_in = input;
            if s > 0 {
                sub_in.jump_pressed = false;
                sub_in.respawn_pressed = false;
                sub_in.pause_toggled = false;
                sub_in.mouse_steer_delta = 0.0;
            }
            self.step_sub(sub_dt, sub_in, &mut ev);
        }

        self.update_particles(dt);
        self.update_camera_smooth(dt);
        ev
    }

    fn step_sub(&mut self, dt: f32, input: WheelieInput, ev: &mut WheelieStepEvents) {
        self.sim_time_s += dt;
        self.landing_squash = (self.landing_squash - dt * 3.8).max(0.0);
        self.knockback_flash = (self.knockback_flash - dt * 3.0).max(0.0);
        if self.checkpoint_banner_timer > 0.0 {
            self.checkpoint_banner_timer = (self.checkpoint_banner_timer - dt).max(0.0);
            if self.checkpoint_banner_timer <= 0.0 {
                self.checkpoint_banner_text = None;
            }
        }

        match self.phase {
            WheeliePhase::Victory => {
                self.victory_timer += dt;
                // Smoothly glide to the proud stop pose on the finish deck
                let to_stop = self.course.finish_stop_pos - self.pos;
                let dist = to_stop.length();
                if dist > 0.03 && self.speed.abs() > 0.05 {
                    let step_d = (self.speed * dt).min(dist);
                    self.pos += to_stop.normalize_or_zero() * step_d;
                    self.wheel_spin_rad += step_d / WHEELIE_WHEEL_RADIUS;
                    self.rider_step_phase += step_d * 3.6;
                    self.speed = (self.speed - 11.0 * dt).max(0.0);
                } else {
                    self.speed = (self.speed - 16.0 * dt).max(0.0);
                }
                self.tilt_rad += (0.0 - self.tilt_rad) * (10.0 * dt).min(1.0);
                self.tilt_vel *= 0.85;
                self.wobble_intensity *= 0.9;
                return;
            }
            WheeliePhase::Falling => {
                self.fall_timer += dt;
                self.run_time_s += dt;
                let g = 23.5 * self.config.gravity_scale;
                self.vel.y -= g * dt;
                self.pos += self.vel * dt;
                // Dramatic tumble tilt while falling into the cloud sea
                let tip_sign = if self.tilt_rad >= 0.0 { 1.0 } else { -1.0 };
                self.tilt_rad = (self.tilt_rad + tip_sign * 2.2 * dt).clamp(-1.55, 1.55);
                self.wheel_spin_rad += self.speed * dt / WHEELIE_WHEEL_RADIUS;
                if self.fall_timer >= 0.88 || self.pos.y < self.origin.y as f32 - 14.0 {
                    self.respawn_at_checkpoint();
                    ev.sounds.push(Self::snd(
                        "minecraft:entity.experience_orb.pickup",
                        Some(self.pos),
                        0.55,
                        0.92,
                    ));
                }
                return;
            }
            WheeliePhase::Paused => return,
            WheeliePhase::Ready => {
                if input.throttle.abs() > 0.05
                    || input.steer.abs() > 0.1
                    || input.jump_pressed
                {
                    self.phase = WheeliePhase::Playing;
                }
            }
            WheeliePhase::Playing => {
                self.run_time_s += dt;
            }
        }

        // ── 1. Jump buffering & coyote timer ──
        if input.jump_pressed {
            self.jump_buffer = 0.13;
        } else {
            self.jump_buffer = (self.jump_buffer - dt).max(0.0);
        }
        if self.grounded {
            self.coyote_timer = 0.13;
        } else {
            self.coyote_timer = (self.coyote_timer - dt).max(0.0);
        }

        // ── 2. Forward rolling speed (crisp responsive acceleration up to ~43 km/h) ──
        const MAX_SPEED: f32 = 11.8; // 42.5 km/h matching reference video!
        const REVERSE_MAX: f32 = -3.8;
        let accel = if input.throttle > 0.01 {
            if self.grounded { 14.5 } else { 5.2 }
        } else if input.throttle < -0.01 {
            if self.grounded { 17.5 } else { 5.5 }
        } else {
            0.0
        };
        if accel > 0.0 {
            self.speed += input.throttle * accel * dt;
        } else {
            // Smooth coasting drag when no throttle is pressed
            let drag = if self.grounded { 3.2 } else { 0.45 };
            if self.speed > 0.0 {
                self.speed = (self.speed - drag * dt).max(0.0);
            } else if self.speed < 0.0 {
                self.speed = (self.speed + drag * dt).min(0.0);
            }
        }
        self.speed = self.speed.clamp(REVERSE_MAX, MAX_SPEED);

        // ── 3. Inverted-Pendulum Balance & Lean-to-Carve Steering ──
        let diff = self.config.balance_difficulty.clamp(0.5, 1.5);
        let steer_cmd = (input.steer + input.mouse_steer_delta * 0.018).clamp(-1.0, 1.0);
        let speed_ratio = (self.speed.abs() / MAX_SPEED).clamp(0.0, 1.0);

        // Tactile balance physics:
        // - Player steer torque leans the wheel into turns and actively counter-balances.
        // - Subtle natural upright spring in the sweet spot + gentle unstable sway past 18°
        //   so balancing feels alive, readable, and rewarding without punishing casual players!
        let player_torque = steer_cmd * (if self.grounded { 6.2 } else { 3.6 });
        let upright_restore = if self.tilt_rad.abs() < 0.34 {
            -self.tilt_rad * 7.8
        } else {
            // Outside the sweet spot: restorative spring weakens & gravity tries to tip you!
            let excess = self.tilt_rad.abs() - 0.34;
            -self.tilt_rad * (6.2 - excess * 11.5 * diff).max(-3.8)
        };
        // Gentle organic micro-sway proportional to speed when rolling fast on narrow decks
        let micro_sway = if self.grounded && self.speed.abs() > 2.2 {
            ((self.sim_time_s * 2.7).sin() * 0.38 + (self.sim_time_s * 5.9).cos() * 0.18)
                * speed_ratio
                * diff
        } else {
            0.0
        };
        let damping = -self.tilt_vel * (if self.grounded { 5.4 } else { 3.8 });
        let tilt_acc = player_torque + upright_restore + micro_sway + damping;
        self.tilt_vel += tilt_acc * dt;
        self.tilt_rad += self.tilt_vel * dt;

        // Carve turning proportional to lean angle + direct steer responsiveness!
        let carve_rate = if self.grounded {
            self.tilt_rad * (1.85 + 0.95 * speed_ratio) + steer_cmd * (0.72 + 0.42 * speed_ratio)
        } else {
            steer_cmd * 0.95 + self.tilt_rad * 0.45
        };
        self.heading_vel = carve_rate;
        self.heading_rad += carve_rate * dt;
        self.wobble_intensity = (self.tilt_rad.abs() / 0.68).clamp(0.0, 1.0);

        // Tip-over check when grounded and tilted way past recovery angle!
        if self.grounded && self.tilt_rad.abs() > 0.78 {
            self.trigger_fall(ev, true);
            return;
        }

        // ── 4. Jump launch (`Space`) with crisp arc + coyote time ──
        if self.jump_buffer > 0.0 && self.coyote_timer > 0.0 {
            self.vel.y = 8.45;
            self.grounded = false;
            self.coyote_timer = 0.0;
            self.jump_buffer = 0.0;
            self.landing_squash = 0.0;
            ev.sounds.push(Self::snd(
                "minecraft:entity.wind_charge.wind_burst",
                Some(self.pos),
                0.28,
                1.55,
            ));
            ev.sounds.push(Self::snd(
                match self.surface_kind {
                    WheelieSurfaceKind::Wood => "minecraft:block.wood.step",
                    WheelieSurfaceKind::Metal => "minecraft:block.metal.step",
                },
                Some(self.pos),
                0.62,
                1.28,
            ));
            self.spawn_burst_particles(6, [0.95, 0.92, 0.85], 2.2);
        }

        // ── 5. Integrate horizontal & vertical motion + rotating disc coupling ──
        let fwd = self.forward_dir();
        let prev_y = self.pos.y;
        let sample_before = self.course.sample_surface(self.pos.x, self.pos.z);

        let mut surface_carry = Vec3::ZERO;
        if self.grounded
            && let Some(surf) = sample_before
        {
            surface_carry = Vec3::new(surf.surface_vel_xz[0], 0.0, surf.surface_vel_xz[1]);
            if surf.surface_omega.abs() > 0.01 {
                // Rotating turntable imparts gentle yaw twist + lateral balance lean!
                self.heading_rad += surf.surface_omega * 0.34 * dt;
                self.tilt_vel += surf.surface_omega * 0.65 * dt;
            }
            // Subtle danger wobble when rolling right along the very rim of a narrow beam!
            if surf.edge_margin < 0.20 && self.speed.abs() > 2.5 {
                let rim_nudge = (self.sim_time_s * 11.0).sin() * (0.20 - surf.edge_margin) * 4.5;
                self.tilt_vel += rim_nudge * dt;
            }
        }

        self.vel.x = fwd.x * self.speed + surface_carry.x;
        self.vel.z = fwd.z * self.speed + surface_carry.z;

        let g = (if !input.jump_held && self.vel.y > 0.0 {
            28.5
        } else {
            22.5
        }) * self.config.gravity_scale;
        if !self.grounded {
            self.vel.y -= g * dt;
        } else {
            self.vel.y = 0.0;
        }

        self.pos += self.vel * dt;

        // Spin wheel & Steve's pedaling legs proportionally to distance traveled!
        let spin_dist = self.speed * dt;
        self.wheel_spin_rad += spin_dist / WHEELIE_WHEEL_RADIUS;
        if self.grounded {
            self.rider_step_phase += spin_dist * 3.85;
        } else {
            self.rider_step_phase += dt * 4.5;
        }

        // ── 6. Analytic Sky-Course Surface Landing / Drop-Off Detection ──
        let sample_after = self.course.sample_surface(self.pos.x, self.pos.z);
        if let Some(surf) = sample_after {
            let sy = surf.surface_y;
            if self.grounded {
                self.pos.y = sy;
                self.surface_kind = surf.material;
            } else if self.vel.y <= 0.0 && prev_y >= sy - 0.38 && self.pos.y <= sy + 0.06 {
                // Clean landing!
                let impact_v = (-self.vel.y).clamp(0.0, 14.0);
                self.pos.y = sy;
                self.vel.y = 0.0;
                self.grounded = true;
                self.surface_kind = surf.material;
                self.landing_squash = (impact_v / 11.0).clamp(0.15, 0.55);
                // Subtle balance jolt on heavy landing so player stays engaged
                self.tilt_vel += self.tilt_rad * 1.15;
                ev.sounds.push(Self::snd(
                    match surf.material {
                        WheelieSurfaceKind::Wood => "minecraft:block.wood.place",
                        WheelieSurfaceKind::Metal => "minecraft:block.anvil.step",
                    },
                    Some(self.pos),
                    (0.45 + impact_v * 0.035).min(0.85),
                    if surf.material == WheelieSurfaceKind::Metal {
                        1.18
                    } else {
                        0.96
                    },
                ));
                let dust_col = match surf.material {
                    WheelieSurfaceKind::Wood => [0.85, 0.72, 0.52],
                    WheelieSurfaceKind::Metal => [0.82, 0.88, 0.96],
                };
                self.spawn_burst_particles(8, dust_col, 2.6);
            }
        } else if self.grounded {
            // Rolled cleanly off a platform edge -> start airborne drop (coyote-time still active!)
            self.grounded = false;
            self.vel.y = -0.35;
        }

        // Rolling audio tick & subtle trail dust
        if self.grounded && self.speed.abs() > 1.4 {
            self.roll_sound_accum += self.speed.abs() * dt;
            if self.roll_sound_accum >= 2.25 {
                self.roll_sound_accum = 0.0;
                let (id, pitch) = match self.surface_kind {
                    WheelieSurfaceKind::Wood => (
                        "minecraft:block.wood.step",
                        0.82 + (self.speed.abs() / MAX_SPEED) * 0.45,
                    ),
                    WheelieSurfaceKind::Metal => (
                        "minecraft:block.metal.step",
                        0.95 + (self.speed.abs() / MAX_SPEED) * 0.48,
                    ),
                };
                ev.sounds.push(Self::snd(id, Some(self.pos), 0.34, pitch));
                if self.speed.abs() > 5.5 {
                    let col = match self.surface_kind {
                        WheelieSurfaceKind::Wood => [0.88, 0.75, 0.54],
                        WheelieSurfaceKind::Metal => [0.80, 0.88, 0.98],
                    };
                    self.spawn_burst_particles(1, col, 1.1);
                }
            }
        }

        // ── 7. Swinging Pendulum Barrel-Log Collision Check ──
        let rider_center = self.pos + Vec3::new(0.0, WHEELIE_WHEEL_RADIUS * 1.45, 0.0);
        for p_idx in 0..self.course.pendulums.len() {
            let pend = self.course.pendulums[p_idx];
            let (_ang, log_center, log_vx) = pend.evaluate(self.sim_time_s);
            let dz = (rider_center.z - log_center.z).abs();
            if dz < pend.log_half_len_z + 0.34 {
                let dx = rider_center.x - log_center.x;
                let dy = rider_center.y - log_center.y;
                let hit_r = pend.log_radius + 0.46;
                if dx * dx + dy * dy < hit_r * hit_r {
                    let push_sign = if log_vx.abs() > 0.5 {
                        log_vx.signum()
                    } else if dx >= 0.0 {
                        1.0
                    } else {
                        -1.0
                    };
                    self.pos.x += push_sign * 0.45;
                    self.tilt_vel += push_sign * 5.8;
                    self.vel.y = self.vel.y.max(3.6);
                    self.grounded = false;
                    self.speed *= 0.55;
                    self.knockback_flash = 1.0;
                    ev.sounds.push(Self::snd(
                        "minecraft:entity.iron_golem.hurt",
                        Some(log_center),
                        0.85,
                        0.85,
                    ));
                    ev.sounds.push(Self::snd(
                        "minecraft:block.wood.break",
                        Some(log_center),
                        0.75,
                        0.72,
                    ));
                    self.spawn_burst_particles(14, [0.76, 0.56, 0.34], 4.5);
                }
            }
        }

        // ── 8. Checkpoint Progression ──
        for c_idx in 0..self.course.checkpoints.len() {
            let cp = self.course.checkpoints[c_idx];
            let idx = cp.index as usize;
            if idx > self.active_checkpoint
                && self.grounded
                && self.pos.x >= cp.trigger_min[0]
                && self.pos.x <= cp.trigger_max[0]
                && self.pos.z >= cp.trigger_min[1]
                && self.pos.z <= cp.trigger_max[1]
            {
                self.active_checkpoint = idx;
                self.checkpoint_banner_text = Some(cp.label.to_string());
                self.checkpoint_banner_timer = 2.4;
                ev.sounds.push(Self::snd(
                    "minecraft:block.bell.use",
                    Some(self.pos),
                    0.65,
                    1.32,
                ));
                ev.sounds.push(Self::snd(
                    "minecraft:entity.experience_orb.pickup",
                    Some(self.pos),
                    0.55,
                    1.25,
                ));
                self.spawn_burst_particles(14, [0.98, 0.85, 0.34], 3.2);
            }
        }

        // ── 9. Finish Line Crossing -> VICTORY! ──
        if self.grounded
            && self.pos.z <= self.course.finish_z
            && self.pos.x >= self.course.finish_min_x
            && self.pos.x <= self.course.finish_max_x
        {
            self.phase = WheeliePhase::Victory;
            self.victory_timer = 0.0;
            self.final_time_s = Some(self.run_time_s);
            let is_best = self
                .config
                .best_time_s
                .is_none_or(|b| self.run_time_s < b);
            if is_best {
                self.config.best_time_s = Some(self.run_time_s);
            }
            ev.sounds.push(Self::snd(
                "minecraft:entity.player.levelup",
                Some(self.pos),
                0.85,
                1.08,
            ));
            ev.sounds.push(Self::snd(
                "minecraft:ui.toast.challenge_complete",
                None,
                0.85,
                1.0,
            ));
            ev.sounds.push(Self::snd(
                "minecraft:entity.firework_rocket.twinkle",
                Some(self.pos + Vec3::new(0.0, 3.0, 0.0)),
                0.70,
                1.1,
            ));
            self.spawn_victory_confetti();
            return;
        }

        // ── 10. Fall into the Cloud Sea ──
        if self.pos.y < self.origin.y as f32 - 3.6 {
            self.trigger_fall(ev, false);
        }
    }

    fn trigger_fall(&mut self, ev: &mut WheelieStepEvents, tipped_over: bool) {
        if self.phase == WheeliePhase::Falling {
            return;
        }
        self.phase = WheeliePhase::Falling;
        self.fall_timer = 0.0;
        self.falls = self.falls.saturating_add(1);
        self.grounded = false;
        if tipped_over {
            let side = if self.tilt_rad >= 0.0 { 1.0 } else { -1.0 };
            let r = self.right_dir();
            self.vel.x += r.x * side * 2.8;
            self.vel.z += r.z * side * 2.8;
            self.vel.y = 1.8;
            ev.sounds.push(Self::snd(
                "minecraft:entity.player.hurt",
                Some(self.pos),
                0.7,
                0.95,
            ));
        } else {
            ev.sounds.push(Self::snd(
                "minecraft:entity.player.big_fall",
                Some(self.pos),
                0.65,
                0.88,
            ));
        }
    }

    fn snd(id: &str, pos: Option<Vec3>, volume: f32, pitch: f32) -> WheelieSoundEvent {
        WheelieSoundEvent {
            sound_id: id.to_string(),
            pos,
            volume,
            pitch,
        }
    }

    fn next_rand_01(&mut self) -> f32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        (x as f32) / (u32::MAX as f32)
    }

    fn spawn_burst_particles(&mut self, count: usize, color: [f32; 3], spread: f32) {
        for _ in 0..count {
            if self.particles.len() >= 128 {
                self.particles.remove(0);
            }
            let rx = (self.next_rand_01() - 0.5) * spread;
            let ry = 0.8 + self.next_rand_01() * spread * 0.8;
            let rz = (self.next_rand_01() - 0.5) * spread;
            let size = 0.09 + self.next_rand_01() * 0.08;
            let lifetime = 0.35 + self.next_rand_01() * 0.35;
            let pos = self.pos + Vec3::new(rx * 0.12, 0.14, rz * 0.12);
            self.particles.push(WheelieParticle {
                pos,
                vel: Vec3::new(rx, ry, rz),
                color,
                size,
                age: 0.0,
                lifetime,
            });
        }
    }

    fn spawn_victory_confetti(&mut self) {
        let palette = [
            [0.98, 0.78, 0.24],
            [0.98, 0.96, 0.92],
            [0.36, 0.78, 0.98],
            [0.96, 0.42, 0.34],
        ];
        for i in 0..36 {
            if self.particles.len() >= 128 {
                self.particles.remove(0);
            }
            let ang = self.next_rand_01() * std::f32::consts::TAU;
            let spd = 1.6 + self.next_rand_01() * 3.4;
            let vy = 2.5 + self.next_rand_01() * 3.2;
            let size = 0.13 + self.next_rand_01() * 0.07;
            let lifetime = 1.4 + self.next_rand_01() * 1.2;
            let pos = self.pos + Vec3::new(0.0, 2.5, 0.0);
            self.particles.push(WheelieParticle {
                pos,
                vel: Vec3::new(ang.cos() * spd, vy, ang.sin() * spd),
                color: palette[i % palette.len()],
                size,
                age: 0.0,
                lifetime,
            });
        }
    }

    fn update_particles(&mut self, dt: f32) {
        for p in &mut self.particles {
            p.age += dt;
            p.vel.y -= 7.5 * dt;
            p.pos += p.vel * dt;
        }
        self.particles.retain(|p| p.age < p.lifetime);
    }

    fn desired_camera_pose(&self) -> WheelieCameraPose {
        let fwd = self.forward_dir();
        let right = self.right_dir();

        if self.phase == WheeliePhase::Victory {
            // Iconic 3/4 front-right heroic composition matching reference video 00:33–00:34:
            // Full Steve (smiling head + waving arm + legs) standing atop the circular spoked
            // WHEELIE wheel framed cleanly in the right half, leaving open sky & finish bunting
            // on the left for the "You made it across" card!
            let t = (self.victory_timer / 1.35).clamp(0.0, 1.0);
            let smooth = t * t * (3.0 - 2.0 * t);
            let gentle_sway = (self.victory_timer * 0.45).sin() * 0.10;
            let orbit_ang = 0.78 + gentle_sway;
            let back_pos = self.pos - fwd * 4.35 + Vec3::new(0.0, 2.95, 0.0);
            let hero_pos = self.pos
                + fwd * (4.45 * orbit_ang.cos())
                + right * (4.45 * orbit_ang.sin())
                + Vec3::new(0.0, 2.65, 0.0);
            let back_tgt = self.pos + fwd * 4.2 + Vec3::new(0.0, 1.85, 0.0);
            // View direction points from hero_pos toward self.pos -> camera's own screen-right vector
            let view_fwd = (self.pos - hero_pos).normalize_or_zero();
            let cam_screen_right = view_fwd.cross(Vec3::Y).normalize_or_zero();
            // Shift look target toward camera-left so Steve & the wheel sit on the right-third!
            let hero_tgt = self.pos - cam_screen_right * 1.15 + Vec3::new(0.0, 2.05, 0.0);
            return WheelieCameraPose {
                position: back_pos.lerp(hero_pos, smooth),
                target: back_tgt.lerp(hero_tgt, smooth),
                fov_deg: 56.0 - 8.0 * smooth,
                roll_deg: 0.0,
            };
        }

        // Close rear third-person follow camera matching reference video 00:00–00:31:
        // Wheel tread prominently centered in bottom foreground, Steve balanced right above it,
        // upcoming sky platforms & clouds framed crisply ahead!
        let speed_t = (self.speed.abs() / 11.8).clamp(0.0, 1.0);
        let follow_dist = 4.25 + speed_t * 0.55;
        let follow_height = 2.95 + (self.pos.y - self.origin.y as f32).max(0.0) * 0.12;
        let lateral_shift = self.tilt_rad * 0.35;
        let position =
            self.pos - fwd * follow_dist + right * lateral_shift + Vec3::new(0.0, follow_height, 0.0);
        let target = self.pos + fwd * 5.2 + Vec3::new(0.0, 1.92, 0.0);
        let fov_deg = 55.0 + speed_t * 7.5;
        // Subtle tactile camera banking following the wheel's lean!
        let roll_deg = (self.tilt_rad.to_degrees() * 0.14).clamp(-6.5, 6.5);
        WheelieCameraPose {
            position,
            target,
            fov_deg,
            roll_deg,
        }
    }

    fn snap_camera_to_wheel(&mut self) {
        let d = self.desired_camera_pose();
        self.cam_pos_smooth = d.position;
        self.cam_target_smooth = d.target;
        self.cam_roll_smooth = d.roll_deg;
        self.cam_fov_smooth = d.fov_deg;
    }

    fn update_camera_smooth(&mut self, dt: f32) {
        let desired = self.desired_camera_pose();
        let pos_k = 1.0 - (-10.5 * dt).exp();
        let tgt_k = 1.0 - (-12.5 * dt).exp();
        let roll_k = 1.0 - (-8.0 * dt).exp();
        self.cam_pos_smooth = self.cam_pos_smooth.lerp(desired.position, pos_k);
        self.cam_target_smooth = self.cam_target_smooth.lerp(desired.target, tgt_k);
        self.cam_roll_smooth += (desired.roll_deg - self.cam_roll_smooth) * roll_k;
        self.cam_fov_smooth += (desired.fov_deg - self.cam_fov_smooth) * roll_k;
    }

    /// Returns the smoothed live camera pose (with dynamic banking roll).
    pub fn camera_pose(&self) -> WheelieCameraPose {
        WheelieCameraPose {
            position: self.cam_pos_smooth,
            target: self.cam_target_smooth,
            fov_deg: self.cam_fov_smooth,
            roll_deg: self.cam_roll_smooth,
        }
    }
}

/// Formats elapsed run time in seconds as `M:SS.d` matching the reference HUD (`0:01.4`, `0:32.4`).
pub fn format_wheelie_time(seconds: f32) -> String {
    let clamped = seconds.max(0.0);
    let total_tenths = (clamped * 10.0).floor() as u32;
    let tenths = total_tenths % 10;
    let total_secs = total_tenths / 10;
    let secs = total_secs % 60;
    let mins = total_secs / 60;
    format!("{mins}:{secs:02}.{tenths}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wheelie::course::build_wheelie_world_blocks;

    #[test]
    fn wheelie_course_world_blocks_and_analytic_surfaces_align() {
        let origin = IVec3::new(0, 208, 0);
        let course = build_wheelie_course(origin);
        let blocks = build_wheelie_world_blocks(origin);
        assert!(blocks.len() > 600, "expected rich sky course blocks");

        // Start dock, narrow beam, curve 1, checkpoint 1, curve 2, rotating discs, runway, finish deck
        assert!(course.sample_surface(0.5, -1.5).is_some());
        assert!(course.sample_surface(0.5, -47.0).is_some());
        // Midpoint of Curve 1 (radius 7 around (7.5, -52.5) at angle 1.25*PI)
        let c1_x = 7.5 + 7.0 * (1.25 * PI).cos();
        let c1_z = -52.5 + 7.0 * (1.25 * PI).sin();
        let c1 = course.sample_surface(c1_x, c1_z).expect("curve 1 surface");
        assert_eq!(c1.material, WheelieSurfaceKind::Metal);
        // Checkpoint 1 center
        assert!(course.sample_surface(11.0, -59.5).is_some());
        // Midpoint of Curve 2 (radius 7 around (40.0, -66.5) at angle 0.25*PI)
        let c2_x = 40.0 + 7.0 * (0.25 * PI).cos();
        let c2_z = -66.5 + 7.0 * (0.25 * PI).sin();
        let c2 = course.sample_surface(c2_x, c2_z).expect("curve 2 surface");
        assert_eq!(c2.material, WheelieSurfaceKind::Wood);
        // Rotating Disc 1 imparts non-zero tangential velocity away from its center
        let d1 = course
            .sample_surface(48.5, -76.2)
            .expect("rotating disc 1");
        assert!(d1.surface_vel_xz[1].abs() > 0.4);
        // Gap between start dock (-11) and platform 2A (-14) is open sky
        assert!(course.sample_surface(0.5, -12.5).is_none());
        // Finish deck
        assert!(course.sample_surface(47.0, -142.0).is_some());
    }

    #[test]
    fn wheelie_engine_roll_jump_balance_and_victory_flow() {
        let mut eng = WheelieEngine::new(IVec3::new(0, 208, 0));
        assert_eq!(eng.phase, WheeliePhase::Ready);

        // Accelerate forward & verify timer starts, speed increases, wheel spins
        let inp = WheelieInput {
            throttle: 1.0,
            ..Default::default()
        };
        for _ in 0..30 {
            eng.step(1.0 / 60.0, inp);
        }
        assert_eq!(eng.phase, WheeliePhase::Playing);
        assert!(eng.speed > 4.0);
        assert!(eng.wheel_spin_rad > 1.0);
        assert!(eng.run_time_s > 0.35);

        // Jump cleanly into the air
        let jump_in = WheelieInput {
            throttle: 1.0,
            jump_pressed: true,
            jump_held: true,
            ..Default::default()
        };
        let ev = eng.step(1.0 / 60.0, jump_in);
        assert!(!eng.grounded);
        assert!(eng.vel.y > 7.0);
        assert!(!ev.sounds.is_empty());

        // Format timer matches reference layout
        assert_eq!(format_wheelie_time(1.42), "0:01.4");
        assert_eq!(format_wheelie_time(32.45), "0:32.4");

        // Stage victory & verify RideAgain resets cleanly while retaining best time
        eng.stage_showcase_preset("victory");
        assert_eq!(eng.phase, WheeliePhase::Victory);
        assert_eq!(eng.config.best_time_s, Some(32.4));
        let _ = eng.apply_ui_action(WheelieUiAction::RideAgain);
        assert_eq!(eng.phase, WheeliePhase::Ready);
        assert_eq!(eng.config.best_time_s, Some(32.4));
        assert_eq!(eng.falls, 0);
    }
}
