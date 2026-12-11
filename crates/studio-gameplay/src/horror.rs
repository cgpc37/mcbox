//! **PINE HOLLOW** — First-Person Narrative Psychological Horror Adventure Engine built natively
//! over live Horizon Minecraft 26.3 worlds, custom Blockbench `.bbmodel` 3D assets, and WGSL PostFX.
//!
//! Features:
//! - Complete isolated forest environment (`build_pine_hollow_world_blocks`): distant paved
//!   asphalt highway, winding dirt driveway through dense tall pine/dark-oak woods, tall 3-block
//!   perimeter fence & gate, parked arrival sedan (`.bbmodel`), and a full 2-story wooden house
//!   with interior furnishings, walkable staircases, bedroom, and pitched A-frame attic.
//! - Adventure-only gameplay (zero block breaking/placing, no hunger bar — health-only horror HUD).
//! - Animated first-person moving-box carry mechanic (`.bbmodel` cardboard boxes lifted smoothly
//!   into the player's camera hands, carried freely inside, and stacked neatly in the foyer).
//! - Narrative progression across 4 acts + cinematics:
//!   1. **Title Menu** framing the isolated house & flickering attic window from down the dirt road
//!   2. **Arrival Cinematic** gliding past the tall pines & fence gate to the parked car
//!   3. **Act 1 — Moving In** (pick up & carry 3 boxes inside)
//!   4. **Act 2 — Exploring Before Nightfall** (inspect eerie clues + smooth golden dusk -> midnight transition + exhaustion)
//!   5. **Sleep Cinematic** (go to sleep upstairs -> deep midnight -> sudden loud attic thud!)
//!   6. **Act 3 — The Attic** (attic door mysteriously swung open -> glitched out-of-reality `.bbmodel` entity!)
//!   7. **Jumpscare Cinematic & Ending** (multi-layer 3D glitch lunge + WGSL distortion + epilogue).

use egui::{
    Align2, Color32, CornerRadius, FontId, Rect, RichText, Stroke, StrokeKind, Ui, pos2, vec2,
};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

/// High-level narrative & gameplay phase of **PINE HOLLOW**.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum HorrorPhase {
    #[default]
    TitleMenu,
    ArrivalCinematic,
    Act1MoveBoxes,
    Act2ExploreDusk,
    SleepCinematic,
    Act3MidnightAttic,
    JumpscareCinematic,
    Ending,
}

impl HorrorPhase {
    pub fn is_playable_first_person(self) -> bool {
        matches!(
            self,
            Self::Act1MoveBoxes | Self::Act2ExploreDusk | Self::Act3MidnightAttic
        )
    }

    pub fn uses_cinematic_camera(self) -> bool {
        matches!(
            self,
            Self::TitleMenu
                | Self::ArrivalCinematic
                | Self::SleepCinematic
                | Self::JumpscareCinematic
                | Self::Ending
        )
    }
}

/// Where a moving box currently resides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MovingBoxLocation {
    OutsideCar,
    CarriedFirstPerson,
    PlacedInside(usize),
}

/// State of one of the 3 `.bbmodel` moving boxes.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MovingBoxState {
    pub id: usize,
    pub position: Vec3,
    pub yaw_deg: f32,
    pub location: MovingBoxLocation,
}

/// Interactive hotspots in Pine Hollow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HorrorInteractable {
    PickUpBox(usize),
    PlaceCarriedBox,
    FrontDoor,
    AtticDoor,
    InspectClue(usize),
    BedroomBed,
}

/// Read-only clue entries scattered around the house & grounds.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HorrorClue {
    pub id: usize,
    pub title: String,
    pub position: Vec3,
    pub text: String,
    pub inspected: bool,
}

/// Camera pose returned for Title Screen, Arrival, Sleep, and Jumpscare cinematics.
#[derive(Clone, Copy, Debug)]
pub struct HorrorCameraPose {
    pub position: Vec3,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub roll_deg: f32,
    pub fov_deg: f32,
}

/// Live WGSL PostFX parameters driven continuously by the horror engine.
#[derive(Clone, Copy, Debug, Default)]
pub struct HorrorPostFxFrame {
    pub exposure: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub temperature: f32,
    pub vignette: f32,
    pub chromatic_aberration: f32,
    pub film_grain: f32,
    pub glitch_intensity: f32,
    pub vhs_intensity: f32,
    pub static_noise: f32,
    pub radial_blur: f32,
    pub invert_mix: f32,
    pub letterbox_aspect: f32,
    pub fade_black: f32,
    pub flash_white: f32,
}

/// Actions clicked on the Title Menu or Ending overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HorrorUiAction {
    StartGame,
    RestartGame,
    ExploreInEditor,
    ReturnToStudio,
}

/// One-frame gameplay & audio events emitted by [`HorrorEngine::step`].
#[derive(Clone, Debug, Default)]
pub struct HorrorStepEvents {
    pub play_box_pickup: bool,
    pub play_box_place: bool,
    pub play_door_creak: bool,
    pub play_attic_thud: bool,
    pub play_heartbeat: bool,
    pub play_glitch_burst: bool,
    pub play_jumpscare: bool,
    pub play_flashlight_click: bool,
    pub play_ui_click: bool,
    pub mc_sounds: Vec<(String, Option<[f64; 3]>, f32, f32)>,
    pub block_edits: Vec<(IVec3, String)>,
    pub set_time_of_day: Option<i64>,
    pub teleport_player: Option<(Vec3, f32, f32)>,
    pub request_capture_cursor: bool,
    pub request_release_cursor: bool,
}

/// Core runtime state machine for **PINE HOLLOW** (First-Person Horror Adventure).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HorrorEngine {
    pub origin: IVec3,
    pub phase: HorrorPhase,
    pub elapsed_s: f32,
    pub phase_time_s: f32,

    /// Health-only horror stat (`0..=100`, NO hunger bar!).
    pub health: i32,
    pub max_health: i32,
    pub heart_bpm: f32,
    pub heartbeat_accum_s: f32,

    /// Parked arrival car transform (facing house `-Z`).
    pub car_position: Vec3,
    pub car_yaw_deg: f32,
    pub car_headlights_on: bool,

    /// 3 moving boxes & smooth 1st-person carry animation (`0.0 = down, 1.0 = held up`).
    pub boxes: Vec<MovingBoxState>,
    pub carried_box_idx: Option<usize>,
    pub carry_anim_01: f32,
    pub walk_bob_phase: f32,
    pub walk_speed_smooth: f32,
    pub drop_zone_center: Vec3,

    /// Doors & clues.
    pub front_door_open: bool,
    pub attic_door_open: bool,
    pub clues: Vec<HorrorClue>,
    pub dusk_progress_01: f32,
    pub ready_to_sleep: bool,
    pub sleep_thud_played: bool,

    /// Flashlight & atmospheric lighting flicker.
    pub flashlight_on: bool,
    pub attic_light_flicker: f32,

    /// Paranormal glitched attic entity state.
    pub entity_visible: bool,
    pub entity_position: Vec3,
    pub entity_yaw_deg: f32,
    pub entity_glitch_level: f32,
    pub entity_stare_timer_s: f32,
    pub jumpscare_origin_pos: Vec3,
    pub jumpscare_player_eye: Vec3,
    pub jumpscare_player_yaw: f32,
    pub jumpscare_player_pitch: f32,
    pub jumpscare_sound_fired: bool,

    /// Active subtitle / thought & hovered interaction prompt.
    pub subtitle_text: String,
    pub subtitle_timer_s: f32,
    pub active_prompt: Option<String>,
    pub controls_hint_open: bool,

    /// Internal tracking for walking speed & time-of-day throttling.
    pub last_player_pos: Vec3,
    pub last_synced_time_ticks: i64,
}

impl Default for HorrorEngine {
    fn default() -> Self {
        Self::new(IVec3::new(0, 64, 0))
    }
}

impl HorrorEngine {
    pub fn new(origin: IVec3) -> Self {
        let base = Vec3::new(origin.x as f32, (origin.y + 1) as f32, origin.z as f32);
        let boxes = vec![
            MovingBoxState {
                id: 0,
                position: base + Vec3::new(1.2, 0.0, 12.6),
                yaw_deg: 18.0,
                location: MovingBoxLocation::OutsideCar,
            },
            MovingBoxState {
                id: 1,
                position: base + Vec3::new(1.5, 0.0, 11.4),
                yaw_deg: -11.0,
                location: MovingBoxLocation::OutsideCar,
            },
            MovingBoxState {
                id: 2,
                position: base + Vec3::new(0.5, 0.0, 11.9),
                yaw_deg: 31.0,
                location: MovingBoxLocation::OutsideCar,
            },
        ];
        let clues = vec![
            HorrorClue {
                id: 0,
                title: "Foyer Note".to_owned(),
                position: base + Vec3::new(2.5, 0.9, 1.0),
                text: "Note on table: \"Keys are yours. Keep the attic door latched after dark. If you hear dragging overhead, DO NOT go up.\"".to_owned(),
                inspected: false,
            },
            HorrorClue {
                id: 1,
                title: "Scratched Portrait".to_owned(),
                position: base + Vec3::new(1.5, 6.2, -3.0),
                text: "A dusty frame on the 2nd-floor landing. Every face in the photograph has been scratched out with sharp lines...".to_owned(),
                inspected: false,
            },
            HorrorClue {
                id: 2,
                title: "Fence Scratch Marks".to_owned(),
                position: base + Vec3::new(-9.0, 1.2, 7.0),
                text: "Deep splintered claw marks along the inside of the tall fence... whatever made them wasn't trying to get in.".to_owned(),
                inspected: false,
            },
        ];

        Self {
            origin,
            phase: HorrorPhase::TitleMenu,
            elapsed_s: 0.0,
            phase_time_s: 0.0,
            health: 100,
            max_health: 100,
            heart_bpm: 64.0,
            heartbeat_accum_s: 0.0,
            car_position: base + Vec3::new(3.2, 0.0, 10.6),
            car_yaw_deg: 12.0,
            car_headlights_on: true,
            boxes,
            carried_box_idx: None,
            carry_anim_01: 0.0,
            walk_bob_phase: 0.0,
            walk_speed_smooth: 0.0,
            drop_zone_center: base + Vec3::new(-2.4, 0.0, 0.2),
            front_door_open: false,
            attic_door_open: false,
            clues,
            dusk_progress_01: 0.0,
            ready_to_sleep: false,
            sleep_thud_played: false,
            flashlight_on: false,
            attic_light_flicker: 1.0,
            entity_visible: false,
            entity_position: base + Vec3::new(-0.4, 10.0, 0.8),
            entity_yaw_deg: 180.0,
            entity_glitch_level: 0.0,
            entity_stare_timer_s: 0.0,
            jumpscare_origin_pos: base + Vec3::new(-0.4, 10.0, 0.8),
            jumpscare_player_eye: base + Vec3::new(0.0, 11.6, -4.0),
            jumpscare_player_yaw: 0.0,
            jumpscare_player_pitch: 0.0,
            jumpscare_sound_fired: false,
            subtitle_text: String::new(),
            subtitle_timer_s: 0.0,
            active_prompt: None,
            controls_hint_open: false,
            last_player_pos: base + Vec3::new(0.0, 0.0, 12.2),
            last_synced_time_ticks: 12_380,
        }
    }

    pub fn base_pos(&self) -> Vec3 {
        Vec3::new(
            self.origin.x as f32,
            (self.origin.y + 1) as f32,
            self.origin.z as f32,
        )
    }

    pub fn front_door_cell(&self) -> IVec3 {
        self.origin + IVec3::new(0, 1, 3)
    }

    pub fn attic_door_cell(&self) -> IVec3 {
        self.origin + IVec3::new(2, 6, 1)
    }

    pub fn bed_pos(&self) -> Vec3 {
        self.base_pos() + Vec3::new(-4.5, 5.4, -6.0)
    }

    pub fn boxes_placed_count(&self) -> usize {
        self.boxes
            .iter()
            .filter(|b| matches!(b.location, MovingBoxLocation::PlacedInside(_)))
            .count()
    }

    pub fn clues_inspected_count(&self) -> usize {
        self.clues.iter().filter(|c| c.inspected).count()
    }

    pub fn say(&mut self, text: impl Into<String>, duration_s: f32) {
        self.subtitle_text = text.into();
        self.subtitle_timer_s = duration_s;
    }

    /// Starts a fresh playthrough from the Opening Arrival Cinematic!
    pub fn start_new_run(&mut self) -> HorrorStepEvents {
        let origin = self.origin;
        *self = Self::new(origin);
        self.phase = HorrorPhase::ArrivalCinematic;
        self.phase_time_s = 0.0;
        self.car_headlights_on = true;
        self.say(
            "Finally here... miles off the main road. Just trees, quiet, and an old house.",
            4.2,
        );
        let mut ev = HorrorStepEvents {
            play_ui_click: true,
            set_time_of_day: Some(11_400), // Late afternoon golden slant
            teleport_player: Some((self.base_pos() + Vec3::new(0.2, 0.0, 12.8), 180.0, -4.0)),
            request_release_cursor: true,
            ..Default::default()
        };
        ev.block_edits
            .extend(Self::door_block_edits(self.front_door_cell(), "north", false));
        ev.block_edits
            .extend(Self::door_block_edits(self.attic_door_cell(), "north", false));
        ev.mc_sounds.push((
            "minecraft:ambient.cave".to_owned(),
            None,
            0.35,
            0.85,
        ));
        ev
    }

    /// Jumps directly to a named stage (used for CLI `--horror-stage` testing & fast GPU verification!).
    pub fn jump_to_stage(&mut self, stage: &str) -> HorrorStepEvents {
        let origin = self.origin;
        *self = Self::new(origin);
        let base = self.base_pos();
        let mut ev = HorrorStepEvents::default();
        match stage.trim().to_ascii_lowercase().as_str() {
            "title" | "menu" => {
                self.phase = HorrorPhase::TitleMenu;
                ev.set_time_of_day = Some(12_380);
                ev.request_release_cursor = true;
            }
            "arrival" | "intro" => {
                return self.start_new_run();
            }
            "boxes" | "carry" => {
                self.phase = HorrorPhase::Act1MoveBoxes;
                self.front_door_open = true;
                // Place box 0 inside, hold box 1 right in 1st-person hands!
                self.boxes[0].location = MovingBoxLocation::PlacedInside(0);
                self.boxes[0].position = self.drop_slot_world_pos(0);
                self.boxes[1].location = MovingBoxLocation::CarriedFirstPerson;
                self.carried_box_idx = Some(1);
                self.carry_anim_01 = 1.0;
                self.say(
                    "Carrying box inside... set it down by the living room rug.",
                    6.0,
                );
                ev.block_edits
                    .extend(Self::door_block_edits(self.front_door_cell(), "north", true));
                ev.set_time_of_day = Some(11_600);
                ev.teleport_player = Some((base + Vec3::new(-0.2, 0.0, 2.2), 152.0, 8.0));
            }
            "dusk" | "bedroom" => {
                self.phase = HorrorPhase::Act2ExploreDusk;
                for i in 0..self.boxes.len() {
                    self.boxes[i].location = MovingBoxLocation::PlacedInside(i);
                    self.boxes[i].position = self.drop_slot_world_pos(i);
                }
                self.dusk_progress_01 = 0.85;
                self.ready_to_sleep = true;
                self.flashlight_on = true;
                self.say(
                    "It's getting pitch black outside... I'm exhausted. Time to sleep upstairs.",
                    6.0,
                );
                ev.set_time_of_day = Some(15_800);
                ev.teleport_player = Some((base + Vec3::new(-2.2, 5.0, -4.0), 135.0, 10.0));
            }
            "attic" | "entity" => {
                self.phase = HorrorPhase::Act3MidnightAttic;
                for i in 0..self.boxes.len() {
                    self.boxes[i].location = MovingBoxLocation::PlacedInside(i);
                    self.boxes[i].position = self.drop_slot_world_pos(i);
                }
                self.dusk_progress_01 = 1.0;
                self.ready_to_sleep = true;
                self.attic_door_open = true;
                self.flashlight_on = true;
                self.entity_visible = true;
                self.entity_glitch_level = 0.65;
                self.heart_bpm = 128.0;
                self.say("What IS that thing in the attic...?!", 6.0);
                ev.block_edits
                    .extend(Self::door_block_edits(self.attic_door_cell(), "north", true));
                ev.set_time_of_day = Some(18_000);
                ev.teleport_player = Some((base + Vec3::new(-0.2, 10.0, -5.0), 0.0, 2.0));
            }
            "jumpscare" | "scare" => {
                self.phase = HorrorPhase::JumpscareCinematic;
                self.phase_time_s = 0.58;
                self.attic_door_open = true;
                self.flashlight_on = true;
                self.entity_visible = true;
                self.entity_glitch_level = 1.0;
                self.heart_bpm = 172.0;
                self.health = 35;
                self.jumpscare_player_eye = base + Vec3::new(-0.2, 11.62, -3.2);
                self.jumpscare_player_yaw = 0.0;
                self.jumpscare_player_pitch = -4.0;
                self.jumpscare_origin_pos = base + Vec3::new(-0.2, 10.0, 0.8);
                self.jumpscare_sound_fired = true;
                ev.set_time_of_day = Some(18_000);
                ev.teleport_player = Some((base + Vec3::new(-0.2, 10.0, -3.2), 0.0, -4.0));
            }
            "ending" => {
                self.phase = HorrorPhase::Ending;
                self.health = 20;
                ev.set_time_of_day = Some(18_000);
                ev.request_release_cursor = true;
            }
            _ => {
                self.phase = HorrorPhase::TitleMenu;
                ev.set_time_of_day = Some(12_380);
            }
        }
        ev
    }

    pub fn skip_arrival_cinematic(&mut self) -> HorrorStepEvents {
        if self.phase != HorrorPhase::ArrivalCinematic {
            return HorrorStepEvents::default();
        }
        self.phase = HorrorPhase::Act1MoveBoxes;
        self.phase_time_s = 0.0;
        self.say(
            "Let's grab the moving boxes by the trunk and bring them inside. [F / RMB]",
            5.0,
        );
        HorrorStepEvents {
            teleport_player: Some((self.base_pos() + Vec3::new(0.2, 0.0, 12.8), 180.0, -4.0)),
            request_capture_cursor: true,
            ..Default::default()
        }
    }

    pub fn toggle_flashlight(&mut self) -> HorrorStepEvents {
        if !self.phase.is_playable_first_person() {
            return HorrorStepEvents::default();
        }
        self.flashlight_on = !self.flashlight_on;
        HorrorStepEvents {
            play_flashlight_click: true,
            ..Default::default()
        }
    }

    /// World-space stacked drop position for box `slot_idx` (`0, 1, 2`) inside the foyer.
    pub fn drop_slot_world_pos(&self, slot_idx: usize) -> Vec3 {
        let c = self.drop_zone_center;
        match slot_idx {
            0 => c + Vec3::new(-0.42, 0.0, 0.05),
            1 => c + Vec3::new(0.40, 0.0, -0.06),
            _ => c + Vec3::new(-0.02, 0.63, 0.0), // 3rd box stacked neatly on top!
        }
    }

    /// Computes the world-space transform `(pos, rot_deg)` for the first-person held box viewmodel!
    pub fn carried_box_world_pose(
        &self,
        cam_eye: Vec3,
        cam_yaw_deg: f32,
        cam_pitch_deg: f32,
    ) -> (Vec3, Vec3) {
        let yaw_rad = cam_yaw_deg.to_radians();
        let pitch_rad = cam_pitch_deg.to_radians();
        // Horizon MC convention: yaw 0 faces +Z, +90 faces -X, pitch > 0 looks down.
        let forward = Vec3::new(
            -yaw_rad.sin() * pitch_rad.cos(),
            -pitch_rad.sin(),
            yaw_rad.cos() * pitch_rad.cos(),
        )
        .normalize_or_zero();
        let flat_forward = Vec3::new(-yaw_rad.sin(), 0.0, yaw_rad.cos()).normalize_or_zero();
        let right = Vec3::Y.cross(flat_forward).normalize_or_zero();
        let up = forward.cross(right).normalize_or_zero();

        // Smooth ease-out pickup lift from knees up into lower-center first-person carry stance
        let ease = 1.0 - (1.0 - self.carry_anim_01.clamp(0.0, 1.0)).powi(3);
        let walk_bob_y = (self.walk_bob_phase * 2.0).sin() * 0.028 * self.walk_speed_smooth;
        let walk_sway_x = self.walk_bob_phase.sin() * 0.032 * self.walk_speed_smooth;
        let breathe_y = (self.elapsed_s * 1.9).sin() * 0.008;

        let forward_dist = 0.96 + (1.0 - ease) * 0.22;
        let down_offset = -0.50 - (1.0 - ease) * 0.42 + walk_bob_y + breathe_y;
        let pos = cam_eye + forward * forward_dist + up * down_offset + right * walk_sway_x;

        let rot_deg = Vec3::new(
            -cam_pitch_deg * 0.48 - 10.0 + (1.0 - ease) * 24.0,
            -cam_yaw_deg + walk_sway_x * 40.0,
            -walk_sway_x * 55.0,
        );
        (pos, rot_deg)
    }

    /// Finds the best interactable object near/under the player's gaze.
    pub fn find_target_interactable(
        &self,
        player_pos: Vec3,
        player_yaw_deg: f32,
        player_pitch_deg: f32,
    ) -> Option<(HorrorInteractable, String)> {
        if !self.phase.is_playable_first_person() {
            return None;
        }
        let eye = player_pos + Vec3::new(0.0, 1.62, 0.0);
        let yaw_rad = player_yaw_deg.to_radians();
        let pitch_rad = player_pitch_deg.to_radians();
        let look = Vec3::new(
            -yaw_rad.sin() * pitch_rad.cos(),
            -pitch_rad.sin(),
            yaw_rad.cos() * pitch_rad.cos(),
        )
        .normalize_or_zero();

        // 1. If carrying a box -> check drop zone inside foyer!
        if self.carried_box_idx.is_some() {
            let dz = self.drop_zone_center + Vec3::new(0.0, 0.5, 0.0);
            if eye.distance(dz) <= 3.6 {
                let placed = self.boxes_placed_count();
                return Some((
                    HorrorInteractable::PlaceCarriedBox,
                    format!("[F / RMB] Place Box Here ({}/3)", placed + 1),
                ));
            }
        }

        // Score candidates by proximity + gaze alignment
        let mut best: Option<(f32, HorrorInteractable, String)> = None;
        let mut consider = |pos: Vec3, max_dist: f32, kind: HorrorInteractable, prompt: String| {
            let delta = pos - eye;
            let dist = delta.length();
            if dist > max_dist {
                return;
            }
            let dir = delta / dist.max(1e-4);
            let align = dir.dot(look);
            if align < 0.35 && dist > 1.8 {
                return;
            }
            let score = dist - align * 1.4;
            if best.as_ref().is_none_or(|(bs, _, _)| score < *bs) {
                best = Some((score, kind, prompt));
            }
        };

        // 2. Front door (always interactable, even while carrying a box!)
        let fd_pos = Vec3::new(
            self.front_door_cell().x as f32 + 0.5,
            self.front_door_cell().y as f32 + 1.0,
            self.front_door_cell().z as f32 + 0.5,
        );
        consider(
            fd_pos,
            3.2,
            HorrorInteractable::FrontDoor,
            if self.front_door_open {
                "[F / RMB] Close Front Door".to_owned()
            } else {
                "[F / RMB] Open Front Door".to_owned()
            },
        );

        // 3. Attic door (2nd floor landing)
        let ad_pos = Vec3::new(
            self.attic_door_cell().x as f32 + 0.5,
            self.attic_door_cell().y as f32 + 1.0,
            self.attic_door_cell().z as f32 + 0.5,
        );
        consider(
            ad_pos,
            3.1,
            HorrorInteractable::AtticDoor,
            if self.phase == HorrorPhase::Act3MidnightAttic {
                if self.attic_door_open {
                    "[F / RMB] Close Attic Door".to_owned()
                } else {
                    "[F / RMB] Open Attic Door".to_owned()
                }
            } else {
                "[F / RMB] Try Attic Door".to_owned()
            },
        );

        // 4. Outside Moving Boxes (only when hands are free)
        if self.carried_box_idx.is_none() {
            for b in &self.boxes {
                if b.location == MovingBoxLocation::OutsideCar {
                    consider(
                        b.position + Vec3::new(0.0, 0.35, 0.0),
                        3.2,
                        HorrorInteractable::PickUpBox(b.id),
                        "[F / RMB] Pick Up Moving Box".to_owned(),
                    );
                }
            }
        }

        // 5. Upstairs Bedroom Bed
        let bed_prompt = if self.phase == HorrorPhase::Act2ExploreDusk && self.ready_to_sleep {
            "[F / RMB] Go to Sleep".to_owned()
        } else if self.phase == HorrorPhase::Act3MidnightAttic {
            "[F / RMB] Too scared to sleep — check the attic!".to_owned()
        } else {
            "[F / RMB] Rest in Bed".to_owned()
        };
        consider(
            self.bed_pos(),
            3.4,
            HorrorInteractable::BedroomBed,
            bed_prompt,
        );

        // 6. Clues (notes / portrait / fence marks)
        for clue in &self.clues {
            let label = if clue.inspected {
                format!("[F / RMB] Re-read {}", clue.title)
            } else {
                format!("[F / RMB] Inspect {}", clue.title)
            };
            consider(clue.position, 3.3, HorrorInteractable::InspectClue(clue.id), label);
        }

        best.map(|(_, kind, prompt)| (kind, prompt))
    }

    /// Executes player interaction `[F / RMB]` on the currently aimed hotspot.
    pub fn interact(
        &mut self,
        player_pos: Vec3,
        player_yaw_deg: f32,
        player_pitch_deg: f32,
    ) -> HorrorStepEvents {
        let mut ev = HorrorStepEvents::default();
        let Some((target, _)) =
            self.find_target_interactable(player_pos, player_yaw_deg, player_pitch_deg)
        else {
            return ev;
        };

        match target {
            HorrorInteractable::PickUpBox(box_id) => {
                if self.carried_box_idx.is_none()
                    && let Some(b) = self.boxes.get_mut(box_id)
                    && b.location == MovingBoxLocation::OutsideCar
                {
                    b.location = MovingBoxLocation::CarriedFirstPerson;
                    self.carried_box_idx = Some(box_id);
                    self.carry_anim_01 = 0.0;
                    ev.play_box_pickup = true;
                    ev.mc_sounds.push((
                        "minecraft:block.wood.hit".to_owned(),
                        None,
                        0.7,
                        0.85,
                    ));
                    self.say(
                        "Heavy... carry it inside to the living room floor marker.",
                        3.5,
                    );
                }
            }
            HorrorInteractable::PlaceCarriedBox => {
                if let Some(box_id) = self.carried_box_idx.take() {
                    let slot = self.boxes_placed_count();
                    let dst = self.drop_slot_world_pos(slot);
                    if let Some(b) = self.boxes.get_mut(box_id) {
                        b.location = MovingBoxLocation::PlacedInside(slot);
                        b.position = dst;
                        b.yaw_deg = match slot {
                            0 => 6.0,
                            1 => -9.0,
                            _ => 14.0,
                        };
                    }
                    self.carry_anim_01 = 0.0;
                    ev.play_box_place = true;
                    ev.mc_sounds.push((
                        "minecraft:block.wood.place".to_owned(),
                        Some([f64::from(dst.x), f64::from(dst.y), f64::from(dst.z)]),
                        0.85,
                        0.9,
                    ));
                    let total = self.boxes_placed_count();
                    if total >= self.boxes.len() {
                        self.phase = HorrorPhase::Act2ExploreDusk;
                        self.phase_time_s = 0.0;
                        self.dusk_progress_01 = 0.15;
                        self.say(
                            "That's the last box. Sun's already dropping... let's look around the house before dark.",
                            5.2,
                        );
                    } else {
                        self.say(
                            format!(
                                "Box {total}/3 inside. {} left by the car.",
                                self.boxes.len() - total
                            ),
                            3.2,
                        );
                    }
                }
            }
            HorrorInteractable::FrontDoor => {
                self.front_door_open = !self.front_door_open;
                ev.play_door_creak = true;
                let cell = self.front_door_cell();
                ev.block_edits
                    .extend(Self::door_block_edits(cell, "north", self.front_door_open));
                ev.mc_sounds.push((
                    if self.front_door_open {
                        "minecraft:block.wooden_door.open".to_owned()
                    } else {
                        "minecraft:block.wooden_door.close".to_owned()
                    },
                    Some([f64::from(cell.x) + 0.5, f64::from(cell.y) + 1.0, f64::from(cell.z) + 0.5]),
                    0.9,
                    0.78,
                ));
            }
            HorrorInteractable::AtticDoor => {
                if self.phase == HorrorPhase::Act3MidnightAttic {
                    self.attic_door_open = !self.attic_door_open;
                    ev.play_door_creak = true;
                    let cell = self.attic_door_cell();
                    ev.block_edits
                        .extend(Self::door_block_edits(cell, "north", self.attic_door_open));
                    ev.mc_sounds.push((
                        "minecraft:block.wooden_door.open".to_owned(),
                        Some([f64::from(cell.x) + 0.5, f64::from(cell.y) + 1.0, f64::from(cell.z) + 0.5]),
                        0.95,
                        0.68,
                    ));
                } else {
                    ev.play_door_creak = true;
                    ev.mc_sounds.push((
                        "minecraft:block.chest.locked".to_owned(),
                        None,
                        0.85,
                        0.75,
                    ));
                    self.say(
                        "The attic door is bolted shut from the other side... why would anyone lock an attic from inside?",
                        4.8,
                    );
                    if self.phase == HorrorPhase::Act2ExploreDusk {
                        self.dusk_progress_01 = self.dusk_progress_01.max(0.65);
                    }
                }
            }
            HorrorInteractable::InspectClue(idx) => {
                if let Some(clue) = self.clues.get_mut(idx) {
                    clue.inspected = true;
                    let text = clue.text.clone();
                    self.say(text, 6.2);
                    ev.play_ui_click = true;
                    ev.mc_sounds.push((
                        "minecraft:item.book.page_turn".to_owned(),
                        None,
                        0.85,
                        0.9,
                    ));
                    if self.phase == HorrorPhase::Act2ExploreDusk {
                        self.dusk_progress_01 = (self.dusk_progress_01 + 0.45).min(1.0);
                    }
                }
            }
            HorrorInteractable::BedroomBed => match self.phase {
                HorrorPhase::Act1MoveBoxes => {
                    self.say(
                        "Still have moving boxes sitting out by the car... better bring them in first.",
                        4.0,
                    );
                }
                HorrorPhase::Act2ExploreDusk => {
                    if !self.ready_to_sleep && self.dusk_progress_01 < 0.55 {
                        self.dusk_progress_01 = 0.72;
                        self.ready_to_sleep = true;
                        self.say(
                            "Night just fell fast... I can barely keep my eyes open. Press [F / RMB] again to sleep.",
                            4.5,
                        );
                    } else {
                        self.phase = HorrorPhase::SleepCinematic;
                        self.phase_time_s = 0.0;
                        self.sleep_thud_played = false;
                        self.flashlight_on = false;
                        self.say("Long drive... finally getting some rest.", 3.0);
                        ev.request_release_cursor = true;
                    }
                }
                HorrorPhase::Act3MidnightAttic => {
                    self.say("There's something moving right above this ceiling... I have to check the attic.", 4.2);
                }
                _ => {}
            },
        }
        ev
    }

    /// Advances the horror simulation by `dt` seconds.
    pub fn step(
        &mut self,
        dt: f32,
        player_pos: Vec3,
        player_yaw_deg: f32,
        player_pitch_deg: f32,
    ) -> HorrorStepEvents {
        let mut ev = HorrorStepEvents::default();
        self.elapsed_s += dt;
        self.phase_time_s += dt;

        if self.subtitle_timer_s > 0.0 {
            self.subtitle_timer_s = (self.subtitle_timer_s - dt).max(0.0);
            if self.subtitle_timer_s <= 0.0 {
                self.subtitle_text.clear();
            }
        }

        // Smooth walking speed & viewmodel bob
        let horiz_delta = Vec3::new(
            player_pos.x - self.last_player_pos.x,
            0.0,
            player_pos.z - self.last_player_pos.z,
        )
        .length();
        let inst_speed = (horiz_delta / dt.max(1e-4)).clamp(0.0, 7.0) / 4.3;
        self.walk_speed_smooth += (inst_speed - self.walk_speed_smooth) * (dt * 9.0).min(1.0);
        self.walk_bob_phase += dt * (4.8 + self.walk_speed_smooth * 4.2);
        self.last_player_pos = player_pos;

        // First-person box pickup lift animation
        let carry_target = if self.carried_box_idx.is_some() {
            1.0
        } else {
            0.0
        };
        self.carry_anim_01 += (carry_target - self.carry_anim_01) * (dt * 6.5).min(1.0);

        // Eerie attic lantern flicker
        let f_wave = (self.elapsed_s * 17.3).sin()
            * (self.elapsed_s * 7.1 + 1.4).cos()
            * (self.elapsed_s * 29.7).sin();
        self.attic_light_flicker = if self.phase == HorrorPhase::Act3MidnightAttic
            || self.phase == HorrorPhase::TitleMenu
        {
            if f_wave > 0.62 { 0.18 } else { 0.85 + 0.15 * f_wave }
        } else {
            1.0
        };

        // Heartbeat cadence (only plays audibly when stressed in Act 3 / Jumpscare!)
        if self.heart_bpm > 92.0
            && matches!(
                self.phase,
                HorrorPhase::Act3MidnightAttic | HorrorPhase::JumpscareCinematic
            )
        {
            self.heartbeat_accum_s += dt;
            let interval = (60.0 / self.heart_bpm.clamp(60.0, 180.0)).max(0.32);
            if self.heartbeat_accum_s >= interval {
                self.heartbeat_accum_s = 0.0;
                ev.play_heartbeat = true;
            }
        } else {
            self.heartbeat_accum_s = 0.0;
        }

        match self.phase {
            HorrorPhase::TitleMenu => {
                self.active_prompt = None;
                self.heart_bpm = 64.0;
                self.entity_visible = false;
            }
            HorrorPhase::ArrivalCinematic => {
                self.active_prompt = None;
                if self.phase_time_s > 3.2 && self.phase_time_s < 3.4 {
                    self.say(
                        "Better bring those boxes inside before nightfall...",
                        3.5,
                    );
                }
                if self.phase_time_s >= 6.4 {
                    self.phase = HorrorPhase::Act1MoveBoxes;
                    self.phase_time_s = 0.0;
                    self.say(
                        "Pick up the 3 moving boxes behind the car [F / RMB] and place them inside.",
                        5.2,
                    );
                    ev.teleport_player =
                        Some((self.base_pos() + Vec3::new(0.2, 0.0, 12.8), 180.0, -4.0));
                    ev.request_capture_cursor = true;
                }
            }
            HorrorPhase::Act1MoveBoxes => {
                self.heart_bpm = 68.0;
                self.active_prompt = self
                    .find_target_interactable(player_pos, player_yaw_deg, player_pitch_deg)
                    .map(|(_, p)| p);
            }
            HorrorPhase::Act2ExploreDusk => {
                // Smooth dusk-to-night progression while exploring (~16s or accelerated by inspecting clues!)
                let rate = if self.clues_inspected_count() > 0 {
                    0.075
                } else {
                    0.048
                };
                self.dusk_progress_01 = (self.dusk_progress_01 + dt * rate).min(1.0);
                let target_ticks = 11_600 + (self.dusk_progress_01 * 5_600.0) as i64;
                if (target_ticks - self.last_synced_time_ticks).abs() >= 120 {
                    self.last_synced_time_ticks = target_ticks;
                    ev.set_time_of_day = Some(target_ticks);
                }

                if !self.ready_to_sleep && self.dusk_progress_01 >= 0.72 {
                    self.ready_to_sleep = true;
                    self.flashlight_on = true;
                    self.heart_bpm = 78.0;
                    ev.play_flashlight_click = true;
                    self.say(
                        "It's completely dark outside now... I'm exhausted. I should head upstairs to the bedroom and sleep.",
                        6.0,
                    );
                }
                self.active_prompt = self
                    .find_target_interactable(player_pos, player_yaw_deg, player_pitch_deg)
                    .map(|(_, p)| p);
            }
            HorrorPhase::SleepCinematic => {
                self.active_prompt = None;
                self.heart_bpm = 58.0;
                if !self.sleep_thud_played && self.phase_time_s >= 3.2 {
                    self.sleep_thud_played = true;
                    self.heart_bpm = 116.0;
                    self.attic_door_open = true;
                    self.entity_visible = true;
                    self.entity_glitch_level = 0.25;
                    self.car_headlights_on = false;
                    ev.play_attic_thud = true;
                    ev.set_time_of_day = Some(18_000); // Pitch-black midnight!
                    let attic_cell = self.attic_door_cell();
                    ev.block_edits
                        .extend(Self::door_block_edits(attic_cell, "north", true));
                    // Extinguish downstairs fireplace & dim main lanterns for midnight dread
                    let fp = self.origin + IVec3::new(-6, 1, -3);
                    ev.block_edits
                        .push((fp, "minecraft:campfire[lit=false]".to_owned()));
                    ev.mc_sounds.push((
                        "minecraft:entity.warden.nearby_close".to_owned(),
                        Some([
                            f64::from(self.origin.x),
                            f64::from(self.origin.y + 11),
                            f64::from(self.origin.z),
                        ]),
                        0.95,
                        0.72,
                    ));
                    self.say("...WHAT WAS THAT?! Something heavy just dragged across the attic!", 5.0);
                }
                if self.phase_time_s >= 5.6 {
                    self.phase = HorrorPhase::Act3MidnightAttic;
                    self.phase_time_s = 0.0;
                    self.flashlight_on = true;
                    ev.play_flashlight_click = true;
                    ev.teleport_player =
                        Some((self.base_pos() + Vec3::new(-3.2, 5.0, -5.2), -75.0, -12.0));
                    ev.request_capture_cursor = true;
                }
            }
            HorrorPhase::Act3MidnightAttic => {
                self.entity_visible = true;
                let base = self.base_pos();
                self.entity_position = base + Vec3::new(-0.3, 10.0, 0.8);
                // Entity stares straight back at the player
                let to_p = player_pos - self.entity_position;
                self.entity_yaw_deg = (-to_p.x).atan2(to_p.z).to_degrees();

                let in_attic = player_pos.y >= base.y + 8.8;
                let dist_to_entity = player_pos.distance(self.entity_position);

                if in_attic {
                    let prox = (1.0 - ((dist_to_entity - 2.6) / 6.5)).clamp(0.0, 1.0);
                    self.entity_glitch_level = 0.25 + prox * 0.72;
                    self.heart_bpm = 104.0 + prox * 62.0;

                    if self.entity_stare_timer_s <= 0.01 {
                        ev.play_glitch_burst = true;
                        self.say("No... that's not human. It's tearing through the air...", 4.5);
                    }
                    self.entity_stare_timer_s += dt;

                    // Trigger the Jumpscare when approaching close or lingering in front of it!
                    if dist_to_entity <= 4.3 || self.entity_stare_timer_s >= 5.2 {
                        self.phase = HorrorPhase::JumpscareCinematic;
                        self.phase_time_s = 0.0;
                        self.jumpscare_origin_pos = self.entity_position;
                        self.jumpscare_player_eye = player_pos + Vec3::new(0.0, 1.62, 0.0);
                        self.jumpscare_player_yaw = player_yaw_deg;
                        self.jumpscare_player_pitch = player_pitch_deg;
                        self.jumpscare_sound_fired = false;
                        self.entity_glitch_level = 1.0;
                        self.heart_bpm = 180.0;
                        self.subtitle_text.clear();
                        ev.request_release_cursor = true;
                    }
                } else {
                    self.entity_glitch_level = 0.12;
                    self.heart_bpm = 96.0;
                }

                self.active_prompt = self
                    .find_target_interactable(player_pos, player_yaw_deg, player_pitch_deg)
                    .map(|(_, p)| p);
            }
            HorrorPhase::JumpscareCinematic => {
                self.active_prompt = None;
                self.entity_visible = true;
                self.entity_glitch_level = 1.0;
                if !self.jumpscare_sound_fired && self.phase_time_s >= 0.16 {
                    self.jumpscare_sound_fired = true;
                    self.health = 15;
                    ev.play_jumpscare = true;
                    ev.mc_sounds.push((
                        "minecraft:entity.enderman.scream".to_owned(),
                        None,
                        1.0,
                        0.62,
                    ));
                    ev.mc_sounds.push((
                        "minecraft:entity.warden.sonic_boom".to_owned(),
                        None,
                        0.9,
                        0.75,
                    ));
                }
                if self.phase_time_s >= 2.55 {
                    self.phase = HorrorPhase::Ending;
                    self.phase_time_s = 0.0;
                    self.entity_visible = false;
                    ev.request_release_cursor = true;
                }
            }
            HorrorPhase::Ending => {
                self.active_prompt = None;
                self.entity_visible = false;
            }
        }

        ev
    }

    /// Returns the active cinematic camera pose (or `None` during live 1st-person exploration!).
    pub fn cinematic_camera_pose(&self) -> Option<HorrorCameraPose> {
        let base = self.base_pos();
        match self.phase {
            HorrorPhase::TitleMenu => {
                // Unobstructed distant establishing shot down the dirt driveway through the lit gate archway:
                // frames the full 2-story forest house, glowing attic gable window, tall fence & parked car
                // on the center-right while leaving dark pine silhouettes on the left for the title!
                let sway_x = (self.elapsed_s * 0.22).sin() * 0.55;
                let sway_y = (self.elapsed_s * 0.35).cos() * 0.16;
                let pos = base + Vec3::new(-1.4 + sway_x, 3.8 + sway_y, 26.2);
                let target = base + Vec3::new(-3.2, 6.4, -1.0);
                Some(look_at_pose(pos, target, 0.0, 56.0))
            }
            HorrorPhase::ArrivalCinematic => {
                let t = self.phase_time_s;
                if t < 3.2 {
                    // Shot 1: Gliding slowly down the winding dirt road from the highway past the pines & tall fence!
                    let u = (t / 3.2).clamp(0.0, 1.0);
                    let pos = base + Vec3::new(-0.8 + u * 0.4, 2.8 - u * 0.3, 35.0 - u * 15.0);
                    let target = base + Vec3::new(0.4, 4.4, 1.0);
                    Some(look_at_pose(pos, target, (t * 0.6).sin() * 0.4, 54.0))
                } else {
                    // Shot 2: Clear inside-yard 3/4 establishing arc showcasing the parked sedan, moving boxes & house!
                    let u = ((t - 3.2) / 3.2).clamp(0.0, 1.0);
                    let pos = base + Vec3::new(-4.0 + u * 2.2, 2.5 - u * 0.4, 13.8 - u * 1.4);
                    let target = base + Vec3::new(1.6, 1.9, 8.6);
                    Some(look_at_pose(pos, target, 0.0, 56.0))
                }
            }
            HorrorPhase::SleepCinematic => {
                let bed = self.bed_pos();
                let u = (self.phase_time_s / 2.2).clamp(0.0, 1.0);
                if self.phase_time_s < 3.2 {
                    // Slowly laying head down onto pillow
                    let pos = bed + Vec3::new(1.0 - u * 0.7, 1.3 - u * 0.75, 0.9 - u * 0.5);
                    let target = bed + Vec3::new(-0.8, 0.8 + u * 1.4, -0.5);
                    Some(look_at_pose(pos, target, u * 14.0, 66.0))
                } else {
                    // Jolting awake staring up at the dark attic ceiling!
                    let jolt = ((self.phase_time_s - 3.2) * 28.0).sin()
                        * (1.0 - ((self.phase_time_s - 3.2) / 0.8).clamp(0.0, 1.0));
                    let pos = bed + Vec3::new(0.6, 1.15, 0.7);
                    let target = bed + Vec3::new(1.8, 4.2, 2.0);
                    Some(look_at_pose(pos, target, jolt * 6.0, 74.0))
                }
            }
            HorrorPhase::JumpscareCinematic => {
                let t = self.phase_time_s;
                let eye = self.jumpscare_player_eye;
                let ent_head = self.jumpscare_entity_world_pos() + Vec3::new(0.0, 2.08, 0.0);
                let shake = if t > 0.16 && t < 1.95 {
                    let decay = 1.0 - ((t - 0.16) / 1.8).clamp(0.0, 1.0);
                    Vec3::new(
                        (t * 73.0).sin() * 0.07 * decay,
                        (t * 91.0).cos() * 0.06 * decay,
                        0.0,
                    )
                } else {
                    Vec3::ZERO
                };
                let roll = if t > 0.16 && t < 1.95 {
                    (t * 53.0).sin() * 7.5
                } else {
                    0.0
                };
                Some(look_at_pose(eye + shake, ent_head, roll, 70.0))
            }
            HorrorPhase::Ending => {
                // Slow haunting zoom on the dark attic window from outside
                let z = 19.0 - (self.phase_time_s * 0.15).min(4.0);
                let pos = base + Vec3::new(-2.4, 8.2, z);
                let target = base + Vec3::new(0.0, 11.4, 2.0);
                Some(look_at_pose(pos, target, -2.0, 48.0))
            }
            _ => None,
        }
    }

    /// World position of the glitched paranormal entity (lunges directly into camera during Jumpscare!).
    pub fn jumpscare_entity_world_pos(&self) -> Vec3 {
        if self.phase != HorrorPhase::JumpscareCinematic {
            return self.entity_position;
        }
        let t = self.phase_time_s;
        // Brief blackout -> explosive lunge straight into the player's face!
        let lunge = ((t - 0.16) / 0.20).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - lunge).powi(3);
        let dir = self.jumpscare_origin_pos - self.jumpscare_player_eye;
        let flat_dir = Vec3::new(dir.x, 0.0, dir.z).normalize_or_zero();
        let target_in_face = Vec3::new(
            self.jumpscare_player_eye.x + flat_dir.x * 1.32,
            self.jumpscare_player_eye.y - 2.04,
            self.jumpscare_player_eye.z + flat_dir.z * 1.32,
        );
        self.jumpscare_origin_pos.lerp(target_in_face, ease)
    }

    /// Computes live WGSL PostFX settings for every frame of Pine Hollow!
    pub fn postfx_frame(&self) -> HorrorPostFxFrame {
        let base = HorrorPostFxFrame {
            exposure: 0.0,
            contrast: 1.08,
            saturation: 0.86,
            temperature: -0.06,
            vignette: 0.34,
            chromatic_aberration: 0.06,
            film_grain: 0.10,
            ..Default::default()
        };
        match self.phase {
            HorrorPhase::TitleMenu => HorrorPostFxFrame {
                exposure: 0.06,
                contrast: 1.12,
                saturation: 0.80,
                temperature: -0.14,
                vignette: 0.44,
                chromatic_aberration: 0.08,
                film_grain: 0.12,
                glitch_intensity: if (self.elapsed_s * 1.3).sin() > 0.94 {
                    0.18
                } else {
                    0.0
                },
                vhs_intensity: 0.06,
                ..base
            },
            HorrorPhase::ArrivalCinematic => HorrorPostFxFrame {
                exposure: 0.02,
                contrast: 1.10,
                saturation: 0.88,
                temperature: 0.05,
                vignette: 0.38,
                chromatic_aberration: 0.05,
                film_grain: 0.10,
                letterbox_aspect: 2.35,
                fade_black: (1.0 - (self.phase_time_s / 0.85)).clamp(0.0, 1.0),
                ..base
            },
            HorrorPhase::Act1MoveBoxes => base,
            HorrorPhase::Act2ExploreDusk => {
                let d = self.dusk_progress_01;
                let drowsy = if self.ready_to_sleep {
                    ((self.elapsed_s * 1.1).sin() * 0.5 + 0.5) * 0.22
                } else {
                    0.0
                };
                HorrorPostFxFrame {
                    exposure: -0.04 - d * 0.14,
                    contrast: 1.08 + d * 0.10,
                    saturation: 0.86 - d * 0.20,
                    temperature: -0.06 - d * 0.18,
                    vignette: 0.34 + d * 0.26 + drowsy,
                    chromatic_aberration: 0.06 + d * 0.08,
                    film_grain: 0.10 + d * 0.10,
                    ..base
                }
            }
            HorrorPhase::SleepCinematic => {
                let t = self.phase_time_s;
                let fade = if t < 2.2 {
                    (t / 2.0).clamp(0.0, 1.0)
                } else if t < 3.45 {
                    1.0
                } else {
                    (1.0 - ((t - 3.45) / 1.4)).clamp(0.0, 1.0)
                };
                HorrorPostFxFrame {
                    exposure: -0.22,
                    contrast: 1.18,
                    saturation: 0.58,
                    temperature: -0.26,
                    vignette: 0.72,
                    chromatic_aberration: 0.16,
                    film_grain: 0.20,
                    letterbox_aspect: 2.25,
                    fade_black: fade,
                    ..base
                }
            }
            HorrorPhase::Act3MidnightAttic => {
                let g = self.entity_glitch_level;
                HorrorPostFxFrame {
                    exposure: -0.18,
                    contrast: 1.20 + g * 0.16,
                    saturation: 0.62 - g * 0.24,
                    temperature: -0.26,
                    vignette: 0.52 + g * 0.30,
                    chromatic_aberration: 0.12 + g * 0.42,
                    film_grain: 0.16 + g * 0.22,
                    glitch_intensity: g * 0.52,
                    vhs_intensity: g * 0.28,
                    static_noise: g * 0.18,
                    ..base
                }
            }
            HorrorPhase::JumpscareCinematic => {
                let t = self.phase_time_s;
                if t < 0.16 {
                    HorrorPostFxFrame {
                        fade_black: 0.96,
                        static_noise: 0.35,
                        ..base
                    }
                } else if t < 1.95 {
                    let strobe = ((t * 42.0).sin() > 0.86) as i32 as f32;
                    HorrorPostFxFrame {
                        exposure: 0.02,
                        contrast: 1.32,
                        saturation: 0.54,
                        temperature: -0.24,
                        vignette: 0.72,
                        chromatic_aberration: 0.30,
                        film_grain: 0.26,
                        glitch_intensity: 0.24,
                        vhs_intensity: 0.26,
                        static_noise: 0.12,
                        radial_blur: 0.24,
                        invert_mix: strobe * 0.38,
                        flash_white: if t < 0.22 { 0.35 } else { 0.0 },
                        ..base
                    }
                } else {
                    let cut = ((t - 1.95) / 0.45).clamp(0.0, 1.0);
                    HorrorPostFxFrame {
                        fade_black: cut,
                        static_noise: 0.55 * (1.0 - cut * 0.5),
                        glitch_intensity: 0.8,
                        ..base
                    }
                }
            }
            HorrorPhase::Ending => HorrorPostFxFrame {
                exposure: -0.28,
                contrast: 1.22,
                saturation: 0.35,
                temperature: -0.28,
                vignette: 0.78,
                chromatic_aberration: 0.22,
                film_grain: 0.26,
                vhs_intensity: 0.22,
                static_noise: 0.12,
                ..base
            },
        }
    }

    pub fn current_objective(&self) -> String {
        match self.phase {
            HorrorPhase::TitleMenu | HorrorPhase::ArrivalCinematic => String::new(),
            HorrorPhase::Act1MoveBoxes => {
                let placed = self.boxes_placed_count();
                if self.carried_box_idx.is_some() {
                    format!("Carry the moving box inside to the living room ({placed}/3)")
                } else {
                    format!("Bring the moving boxes from the car inside ({placed}/3)")
                }
            }
            HorrorPhase::Act2ExploreDusk => {
                if self.ready_to_sleep {
                    "Go upstairs to the 2nd-floor bedroom and sleep".to_owned()
                } else {
                    format!(
                        "Explore the house & yard before dusk (clues {}/{})",
                        self.clues_inspected_count(),
                        self.clues.len()
                    )
                }
            }
            HorrorPhase::SleepCinematic => "Resting...".to_owned(),
            HorrorPhase::Act3MidnightAttic => {
                "Investigate the dragging noise from the attic".to_owned()
            }
            HorrorPhase::JumpscareCinematic | HorrorPhase::Ending => String::new(),
        }
    }

    fn door_block_edits(lower: IVec3, facing: &str, open: bool) -> Vec<(IVec3, String)> {
        let open_s = if open { "true" } else { "false" };
        vec![
            (
                lower,
                format!(
                    "minecraft:dark_oak_door[facing={facing},half=lower,hinge=left,open={open_s},powered=false]"
                ),
            ),
            (
                lower + IVec3::Y,
                format!(
                    "minecraft:dark_oak_door[facing={facing},half=upper,hinge=left,open={open_s},powered=false]"
                ),
            ),
        ]
    }
}

fn look_at_pose(pos: Vec3, target: Vec3, roll_deg: f32, fov_deg: f32) -> HorrorCameraPose {
    let d = (target - pos).normalize_or_zero();
    // Horizon MC convention: yaw 0 faces +Z, +90 faces -X, pitch > 0 looks down.
    let yaw_deg = (-d.x).atan2(d.z).to_degrees();
    let horiz = (d.x * d.x + d.z * d.z).sqrt().max(1e-5);
    let pitch_deg = (-d.y).atan2(horiz).to_degrees().clamp(-85.0, 85.0);
    HorrorCameraPose {
        position: pos,
        yaw_deg,
        pitch_deg,
        roll_deg,
        fov_deg,
    }
}

// =================================================================================================
// COMPLETE PROCEDURAL WORLD BUILDER: 2-Story House + Attic + Forest + Fence + Dirt Road + Highway
// =================================================================================================

/// Builds the complete **PINE HOLLOW** horror adventure world around `origin` (`y = 64` ground):
/// - Distant paved asphalt highway (`z = +44..+49`) with dashed lane markings & guardrails
/// - Winding dirt forest driveway (`z = +9..+43`) connecting highway to house clearing
/// - Tall 3-block dark timber perimeter fence & gate archway (`x = -17..+17, z = -15..+15`)
/// - 48+ dense tall spruce & dark oak forest trees encircling the isolated property
/// - Complete furnished 2-story wooden house (`x = -7..+7, z = -9..+3`) with front porch,
///   living room + box drop zone + fireplace, kitchen, walkable 1st->2nd & 2nd->attic staircases,
///   upstairs master bedroom with bed, and a vaulted A-frame attic with glowing gable window!
pub fn build_pine_hollow_world_blocks(origin: IVec3) -> Vec<(IVec3, String)> {
    let mut blocks: Vec<(IVec3, String)> = Vec::with_capacity(14_000);
    let mut put = |dx: i32, dy: i32, dz: i32, state: &str| {
        blocks.push((origin + IVec3::new(dx, dy, dz), state.to_owned()));
    };

    // 1. Forest clearing + surrounding ground (-36..=36 in X, -26..=52 in Z)
    for dx in -36..=36 {
        for dz in -26..=52 {
            // Clear air above ground up to y+18 inside core play zone so previous blocks never clash
            let h = hash2(dx, dz);
            let ground = if (44..=49).contains(&dz) {
                // Distant paved asphalt highway!
                if dz == 46 && (dx.rem_euclid(6) < 3) {
                    "minecraft:smooth_quartz"
                } else if (h & 3) == 0 {
                    "minecraft:polished_blackstone"
                } else {
                    "minecraft:deepslate_tiles"
                }
            } else if dz == 43 || dz == 50 {
                "minecraft:gravel"
            } else if is_on_dirt_driveway(dx, dz) {
                match h & 3 {
                    0 => "minecraft:coarse_dirt",
                    1 => "minecraft:packed_mud",
                    2 => "minecraft:rooted_dirt",
                    _ => "minecraft:gravel",
                }
            } else if dx.abs() <= 16 && (-14..=14).contains(&dz) {
                // House yard grass + patchy forest dirt
                if h.is_multiple_of(9) {
                    "minecraft:coarse_dirt"
                } else if h.is_multiple_of(13) {
                    "minecraft:moss_block"
                } else {
                    "minecraft:grass_block"
                }
            } else {
                // Deep dark forest floor
                match h % 5 {
                    0 | 1 => "minecraft:podzol",
                    2 => "minecraft:coarse_dirt",
                    _ => "minecraft:grass_block",
                }
            };
            put(dx, 0, dz, ground);
            // Sub-layer dirt for solidity
            put(dx, -1, dz, "minecraft:dirt");
        }
    }

    // Highway wooden guardrails & Pine Hollow turnoff markers
    for dx in -34i32..=34 {
        if dx.abs() >= 5 && (dx % 4 == 0) {
            put(dx, 1, 43, "minecraft:dark_oak_fence");
            put(dx, 1, 50, "minecraft:dark_oak_fence");
        }
    }
    // Turnoff signposts flanking dirt road entrance at highway
    for sx in [-4, 4] {
        put(sx, 1, 42, "minecraft:spruce_log");
        put(sx, 2, 42, "minecraft:spruce_log");
        put(sx, 3, 42, "minecraft:lantern");
    }

    // 2. Large Perimeter Fence & Entry Gate Archway (x = -17..=17, z = -15..=15)
    for dx in -17i32..=17 {
        for dz in [-15, 15] {
            // Wide entry gate opening at front (z = +15, x = -2..=2)
            if dz == 15 && dx.abs() <= 2 {
                continue;
            }
            let is_pillar = (dx.abs() == 17) || (dz == 15 && dx.abs() == 3) || (dx % 4 == 0);
            if is_pillar {
                put(dx, 1, dz, "minecraft:spruce_log");
                put(dx, 2, dz, "minecraft:spruce_log");
                put(dx, 3, dz, "minecraft:spruce_log");
                if dz == 15 && dx.abs() == 3 {
                    put(dx, 4, dz, "minecraft:spruce_log");
                    put(dx, 5, dz, "minecraft:lantern");
                } else {
                    put(dx, 4, dz, "minecraft:dark_oak_slab[type=bottom]");
                }
            } else {
                put(dx, 1, dz, "minecraft:dark_oak_fence[east=true,west=true]");
                put(dx, 2, dz, "minecraft:dark_oak_fence[east=true,west=true]");
                put(dx, 3, dz, "minecraft:dark_oak_fence[east=true,west=true]");
            }
        }
    }
    // Wooden overhead gate beam above driveway entrance (z = +15, y = +5)
    for dx in -3..=3 {
        put(dx, 5, 15, "minecraft:dark_oak_planks");
    }
    put(0, 4, 15, "minecraft:lantern[hanging=true]");
    for dz in -14..=14 {
        for dx in [-17, 17] {
            let is_pillar = dz % 4 == 0;
            if is_pillar {
                put(dx, 1, dz, "minecraft:spruce_log");
                put(dx, 2, dz, "minecraft:spruce_log");
                put(dx, 3, dz, "minecraft:spruce_log");
                put(dx, 4, dz, "minecraft:dark_oak_slab[type=bottom]");
            } else {
                put(dx, 1, dz, "minecraft:dark_oak_fence[north=true,south=true]");
                put(dx, 2, dz, "minecraft:dark_oak_fence[north=true,south=true]");
                put(dx, 3, dz, "minecraft:dark_oak_fence[north=true,south=true]");
            }
        }
    }

    // 3. Dense Surrounding Spruce & Dark Oak Forest Trees (outside yard + flanking dirt road!)
    let tree_spots: [(i32, i32, i32, bool); 46] = [
        // Flanking the winding dirt driveway (cinematic tunnel of tall pines!)
        (-7, 20, 10, true),
        (7, 19, 11, true),
        (-6, 26, 12, true),
        (8, 25, 10, true),
        (-8, 32, 11, true),
        (6, 31, 13, true),
        (-7, 38, 10, true),
        (7, 37, 11, true),
        (-13, 22, 12, true),
        (13, 21, 10, false),
        (-14, 30, 11, false),
        (14, 29, 12, true),
        (-12, 38, 10, true),
        (13, 39, 11, true),
        (-21, 24, 13, true),
        (21, 23, 12, true),
        (-22, 35, 11, true),
        (22, 36, 13, true),
        // Surrounding the tall perimeter fence (dark woods closing in!)
        (-22, 14, 12, true),
        (22, 13, 11, true),
        (-23, 6, 13, true),
        (23, 5, 12, false),
        (-22, -2, 11, true),
        (22, -3, 13, true),
        (-23, -10, 12, false),
        (23, -11, 11, true),
        (-21, -18, 13, true),
        (21, -18, 12, true),
        (-13, -20, 12, true),
        (-6, -21, 14, true),
        (2, -20, 13, true),
        (10, -21, 11, false),
        (16, -20, 12, true),
        (-29, 10, 13, true),
        (29, 9, 12, true),
        (-29, -6, 14, true),
        (29, -8, 13, true),
        (-28, -19, 12, true),
        (28, -18, 13, true),
        // Few gnarled trees just inside corners of the big fence yard for eerie silhouettes!
        (-13, 10, 9, true),
        (-13, -10, 10, true),
        (13, -10, 9, true),
        (12, 11, 8, false),
        // Beyond the paved highway
        (-18, 52, 12, true),
        (0, 52, 11, true),
        (18, 52, 13, true),
    ];
    for (tx, tz, height, is_spruce) in tree_spots {
        stamp_forest_tree(&mut put, tx, tz, height, is_spruce);
    }

    // Forest ground clutter (ferns, dead bushes, mossy boulders & fallen logs)
    for &(rx, rz) in &[
        (-9, 9),
        (-11, 4),
        (10, 7),
        (11, -3),
        (-10, -7),
        (-5, 19),
        (5, 22),
        (-4, 29),
        (5, 34),
    ] {
        put(rx, 1, rz, "minecraft:mossy_cobblestone");
        if (hash2(rx, rz) & 1) == 0 {
            put(rx + 1, 1, rz, "minecraft:fern");
        }
    }

    // =========================================================================
    // 4. THE 2-STORY WOODEN FOREST HOUSE + PITCHED ATTIC (x = -7..=7, z = -9..=3)
    // =========================================================================

    // 4a. Clear interior volume first so nothing overlaps
    for dx in -7..=7 {
        for dz in -9..=6 {
            for dy in 1..=18 {
                put(dx, dy, dz, "minecraft:air");
            }
        }
    }

    // 4b. Stone foundation & wooden floors
    for dx in -7..=7 {
        for dz in -9..=3 {
            let is_border = dx == -7 || dx == 7 || dz == -9 || dz == 3;
            let floor_mat = if is_border {
                "minecraft:stone_bricks"
            } else if (-5..=-1).contains(&dx) && (-5..=0).contains(&dz) {
                // Foyer / Living room muted crimson-gray carpet + clear box drop zone
                if (-3..=-2).contains(&dx) && (-1..=1).contains(&dz) {
                    "minecraft:stripped_oak_wood" // Subtle lighter wood pad marking Box Drop Zone!
                } else {
                    "minecraft:red_wool"
                }
            } else {
                "minecraft:spruce_planks"
            };
            put(dx, 0, dz, floor_mat);
        }
    }

    // Front Porch (x = -4..=4, z = 4..=6, flush at y = 0, covered overhang at y = 5)
    for dx in -4..=4 {
        for dz in 4..=6 {
            put(dx, 0, dz, "minecraft:spruce_planks");
            put(dx, 5, dz, "minecraft:dark_oak_slab[type=bottom]");
        }
    }
    for &px in &[-4, 4] {
        put(px, 1, 6, "minecraft:spruce_log");
        put(px, 2, 6, "minecraft:spruce_log");
        put(px, 3, 6, "minecraft:spruce_log");
        put(px, 4, 6, "minecraft:spruce_log");
        put(px, 1, 4, "minecraft:spruce_fence");
        put(px, 1, 5, "minecraft:spruce_fence");
    }
    put(-3, 1, 6, "minecraft:spruce_fence[east=true,west=true]");
    put(3, 1, 6, "minecraft:spruce_fence[east=true,west=true]");
    put(0, 4, 5, "minecraft:lantern[hanging=true]"); // Center porch lantern
    put(-3, 4, 5, "minecraft:lantern[hanging=true]"); // Left porch lantern
    put(3, 4, 5, "minecraft:lantern[hanging=true]"); // Right porch lantern
    // Subtle warm interior lights near front windows so the isolated house glows eerily from afar!
    put(-4, 2, 2, "minecraft:lantern");
    put(4, 2, 2, "minecraft:lantern");
    put(-4, 7, 2, "minecraft:lantern");
    put(4, 7, 2, "minecraft:lantern");
    put(0, 12, 2, "minecraft:soul_lantern"); // Eerie pale-cyan lantern inside attic gable window!

    // 4c. Exterior Walls — 1st Floor (dy = 1..=4) & 2nd Floor (dy = 6..=9), Floor Slabs (dy = 5, dy = 10)
    for dy in 1..=9 {
        let is_floor_band = dy == 5;
        for dx in -7i32..=7 {
            for dz in [-9, 3] {
                // Front doorway opening at (0, 1..=2, 3)
                if dz == 3 && dx == 0 && (dy == 1 || dy == 2) {
                    continue;
                }
                let is_corner = dx.abs() == 7;
                let is_window = !is_floor_band
                    && ((dy == 2 || dy == 3) || (dy == 7 || dy == 8))
                    && ((dz == 3 && (dx == -4 || dx == -3 || dx == 3 || dx == 4))
                        || (dz == -9 && (dx == -4 || dx == -3 || dx == 3)));
                let mat = if is_corner {
                    "minecraft:dark_oak_log"
                } else if is_floor_band {
                    "minecraft:dark_oak_planks"
                } else if is_window {
                    "minecraft:glass_pane[east=true,west=true]"
                } else {
                    "minecraft:spruce_planks"
                };
                put(dx, dy, dz, mat);
            }
        }
        for dz in -8..=2 {
            for dx in [-7, 7] {
                let is_window = !is_floor_band
                    && ((dy == 2 || dy == 3) || (dy == 7 || dy == 8))
                    && (dz == -6 || dz == -5 || dz == 0 || dz == 1);
                let mat = if is_floor_band {
                    "minecraft:dark_oak_planks"
                } else if dx == -7 && (-4..=-2).contains(&dz) {
                    // Exterior stone brick chimney on West wall!
                    "minecraft:stone_bricks"
                } else if is_window {
                    "minecraft:glass_pane[north=true,south=true]"
                } else {
                    "minecraft:spruce_planks"
                };
                put(dx, dy, dz, mat);
            }
        }
    }

    // 2nd Floor Slab (dy = 5) — leave wide clear stairwell cutout over x = 5..=6, z = -4..=0!
    for dx in -6..=6 {
        for dz in -8..=2 {
            if (5..=6).contains(&dx) && (-4..=0).contains(&dz) {
                continue;
            }
            put(dx, 5, dz, "minecraft:spruce_planks");
        }
    }
    // Safety railing along open 2nd-floor stairwell edge (x = 4, z = -4..=0)
    for dz in -4..=0 {
        put(4, 6, dz, "minecraft:spruce_fence");
    }

    // Attic Floor Slab (dy = 10) — leave clear attic stairwell cutout over x = 2..=3, z = -4..=0!
    for dx in -6..=6 {
        for dz in -8..=2 {
            if (2..=3).contains(&dx) && (-4..=0).contains(&dz) {
                continue;
            }
            put(dx, 10, dz, "minecraft:dark_oak_planks");
        }
    }

    // 4d. Pitched A-Frame Attic Roof & Gable Walls (dy = 11..=17, ridge along X = 0!)
    for step in 0..=7 {
        let dy = 10 + step;
        let x_left = -8 + step;
        let x_right = 8 - step;
        for dz in -10..=4 {
            if x_left == x_right {
                put(0, dy, dz, "minecraft:deepslate_tile_slab[type=bottom]");
            } else {
                put(x_left, dy, dz, "minecraft:deepslate_tile_stairs[facing=east]");
                put(x_right, dy, dz, "minecraft:deepslate_tile_stairs[facing=west]");
            }
        }
        // Fill front (z = +3) & rear (z = -9) triangular attic gable walls cleanly
        if step >= 1 && x_left < x_right - 1 {
            for dx in (x_left + 1)..=(x_right - 1) {
                // Iconic eerie attic gable window on the front facade (z = +3, x = -1..=1, dy = 12..=14)
                let front_win = (-1..=1).contains(&dx) && (12..=14).contains(&dy);
                let back_win = dx == 0 && (12..=13).contains(&dy);
                put(
                    dx,
                    dy,
                    3,
                    if front_win {
                        "minecraft:glass_pane[east=true,west=true]"
                    } else {
                        "minecraft:spruce_planks"
                    },
                );
                put(
                    dx,
                    dy,
                    -9,
                    if back_win {
                        "minecraft:glass_pane[east=true,west=true]"
                    } else {
                        "minecraft:spruce_planks"
                    },
                );
            }
        }
    }
    // Stone chimney rising out past roof on West side (x = -7, z = -3, dy = 10..=16)
    for dy in 10..=16 {
        put(-7, dy, -3, "minecraft:stone_bricks");
        put(-7, dy, -2, "minecraft:stone_bricks");
    }

    // 4e. 1st-Floor -> 2nd-Floor Walkable Staircase (x = 5..=6, climbing North z = 0..-4, y = 1..=5!)
    for step in 0..5 {
        let dz = -step;
        let dy = 1 + step;
        for dx in 5..=6 {
            put(dx, dy, dz, "minecraft:spruce_stairs[facing=north]");
            // Solid support underneath stair
            if dy > 1 {
                put(dx, dy - 1, dz, "minecraft:dark_oak_planks");
            }
        }
    }

    // 4f. 1st-Floor Interior Furnishings
    // Front Door (closed initially)
    put(0, 1, 3, "minecraft:dark_oak_door[facing=north,half=lower,hinge=left,open=false,powered=false]");
    put(0, 2, 3, "minecraft:dark_oak_door[facing=north,half=upper,hinge=left,open=false,powered=false]");
    // Stone fireplace + dying campfire on West wall
    put(-6, 1, -4, "minecraft:stone_bricks");
    put(-6, 2, -4, "minecraft:stone_bricks");
    put(-6, 3, -4, "minecraft:stone_bricks");
    put(-6, 1, -2, "minecraft:stone_bricks");
    put(-6, 2, -2, "minecraft:stone_bricks");
    put(-6, 3, -2, "minecraft:stone_bricks");
    put(-6, 3, -3, "minecraft:stone_brick_slab[type=bottom]");
    put(-6, 1, -3, "minecraft:campfire[lit=true]");
    // Foyer side table (Clue #0 Note sits here!)
    put(2, 1, 1, "minecraft:dark_oak_fence");
    put(3, 1, 1, "minecraft:dark_oak_slab[type=top]");
    put(2, 1, 2, "minecraft:bookshelf");
    // Kitchen counters & sink along North wall (z = -8)
    for dx in -5..=-1 {
        put(dx, 1, -8, "minecraft:oak_planks");
    }
    put(-3, 1, -8, "minecraft:cauldron");
    put(-5, 1, -8, "minecraft:furnace[facing=south]");
    // Living room warm hanging lantern
    put(-1, 4, -2, "minecraft:lantern[hanging=true]");
    put(3, 4, -6, "minecraft:lantern[hanging=true]");

    // 4g. 2nd-Floor Interior Partition, Bedroom, Clues & Attic Staircase Enclosure
    // Partition wall between Master Bedroom (x = -6..=0) and Hallway (x = 2..=6) at x = 1
    for dz in -8..=2 {
        for dy in 6..=9 {
            // Wide doorway into Bedroom at z = -6..=-5, dy = 6..=8
            if (-6..=-5).contains(&dz) && (6..=8).contains(&dy) {
                continue;
            }
            put(1, dy, dz, "minecraft:spruce_planks");
        }
    }
    // Master Bedroom furnishings (Bed at x = -5..-4, y = 6, z = -6!)
    put(-5, 6, -6, "minecraft:red_bed[facing=west,part=head]");
    put(-4, 6, -6, "minecraft:red_bed[facing=west,part=foot]");
    put(-5, 6, -5, "minecraft:dark_oak_planks");
    put(-5, 7, -5, "minecraft:lantern"); // Warm bedside lantern
    put(-5, 6, -8, "minecraft:bookshelf");
    put(-4, 6, -8, "minecraft:bookshelf");
    put(-2, 9, -4, "minecraft:lantern[hanging=true]");
    // Bedroom rug
    for dx in -4..=-1 {
        for dz in -4..=-1 {
            put(dx, 5, dz, "minecraft:gray_wool");
        }
    }

    // Attic Stairwell Enclosure (x = 2..=3, z = -4..=1) with Attic Door at (2, 6..=7, 1)!
    for dz in -4..=0 {
        for dy in 6..=9 {
            put(4, dy, dz, "minecraft:spruce_planks"); // Separates attic stairs from 1st->2nd stairwell
        }
    }
    put(3, 6, 1, "minecraft:spruce_planks");
    put(3, 7, 1, "minecraft:spruce_planks");
    put(2, 8, 1, "minecraft:spruce_planks");
    put(3, 8, 1, "minecraft:spruce_planks");
    put(2, 9, 1, "minecraft:spruce_planks");
    put(3, 9, 1, "minecraft:spruce_planks");
    put(2, 6, 1, "minecraft:dark_oak_door[facing=north,half=lower,hinge=left,open=false,powered=false]");
    put(2, 7, 1, "minecraft:dark_oak_door[facing=north,half=upper,hinge=left,open=false,powered=false]");
    put(2, 8, 2, "minecraft:lantern[hanging=true]"); // Eerie hallway landing lantern

    // 2nd-Floor -> Attic Walkable Staircase (x = 2..=3, climbing North z = 0..-4, dy = 6..=10!)
    for step in 0..5 {
        let dz = -step;
        let dy = 6 + step;
        for dx in 2..=3 {
            put(dx, dy, dz, "minecraft:spruce_stairs[facing=north]");
        }
    }

    // 4h. The Creepy Attic Interior (dy = 11..=16)
    // Safety railing beside attic stairwell opening
    for dz in -4..=0 {
        put(1, 11, dz, "minecraft:dark_oak_fence");
    }
    // Dusty old storage crates, barrels, cobwebs & flickering hanging attic lantern right behind front gable window!
    put(-4, 11, -7, "minecraft:barrel[facing=up]");
    put(-3, 11, -7, "minecraft:barrel[facing=up]");
    put(-4, 12, -7, "minecraft:cobweb");
    put(-4, 11, 1, "minecraft:barrel[facing=up]");
    put(-3, 11, 2, "minecraft:chest[facing=north]");
    put(4, 11, 1, "minecraft:barrel[facing=up]");
    put(-3, 13, 2, "minecraft:cobweb");
    put(3, 13, 2, "minecraft:cobweb");
    put(-2, 14, -4, "minecraft:cobweb");
    put(2, 14, -6, "minecraft:cobweb");
    // Dark oak overhead crossbeams
    for dz in [-6, -2, 1] {
        for dx in -2..=2 {
            put(dx, 15, dz, "minecraft:dark_oak_log[axis=x]");
        }
    }
    // Eerie hanging attic lantern near the front gable window (visible from Title Screen!)
    put(0, 14, 2, "minecraft:lantern[hanging=true]");

    blocks
}

fn is_on_dirt_driveway(dx: i32, dz: i32) -> bool {
    if !(8..=43).contains(&dz) {
        return false;
    }
    let center = if dz <= 16 {
        // Straight approach through the perimeter gate & up to the parked car!
        (dz - 15) as f32 * 0.12
    } else {
        ((dz - 15) as f32 * 0.14).sin() * 2.4
    };
    ((dx as f32) - center).abs() <= 2.35
}

fn stamp_forest_tree(
    put: &mut impl FnMut(i32, i32, i32, &str),
    tx: i32,
    tz: i32,
    height: i32,
    is_spruce: bool,
) {
    let trunk = if is_spruce {
        "minecraft:spruce_log"
    } else {
        "minecraft:dark_oak_log"
    };
    let leaves = if is_spruce {
        "minecraft:spruce_leaves[persistent=true]"
    } else {
        "minecraft:dark_oak_leaves[persistent=true]"
    };
    for dy in 1..=height {
        put(tx, dy, tz, trunk);
    }
    if is_spruce {
        // Layered narrow dark pine silhouette
        for dy in 3..=height + 1 {
            let from_top = (height + 1) - dy;
            let rad: i32 = if from_top <= 0 {
                0
            } else if from_top <= 2 {
                1
            } else if from_top % 2 == 0 {
                2
            } else {
                1
            };
            for lx in -rad..=rad {
                for lz in -rad..=rad {
                    if lx == 0 && lz == 0 && dy <= height {
                        continue;
                    }
                    if lx.abs() + lz.abs() <= rad + 1 {
                        put(tx + lx, dy, tz + lz, leaves);
                    }
                }
            }
        }
        put(tx, height + 2, tz, leaves);
    } else {
        // Broad gloomy dark oak canopy
        for dy in (height - 2)..=(height + 1) {
            let rad: i32 = if dy == height + 1 { 1 } else { 2 };
            for lx in -rad..=rad {
                for lz in -rad..=rad {
                    if lx == 0 && lz == 0 && dy <= height {
                        continue;
                    }
                    if lx.abs() + lz.abs() <= rad + 1 {
                        put(tx + lx, dy, tz + lz, leaves);
                    }
                }
            }
        }
    }
}

fn hash2(x: i32, z: i32) -> u32 {
    let mut h = (x.wrapping_mul(374_761_393) ^ z.wrapping_mul(668_265_263)) as u32;
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

// =================================================================================================
// PSYCHOLOGICAL HORROR OVERLAYS (Title Screen, Health-Only Horror HUD, Subtitles, Ending Screen)
// =================================================================================================

/// Renders the eerie **PINE HOLLOW** Title Screen over the live distant 3D forest house view.
pub fn draw_horror_title_overlay(
    ui: &mut Ui,
    rect: Rect,
    engine: &mut HorrorEngine,
) -> Option<HorrorUiAction> {
    let mut action = None;
    let painter = ui.painter();

    // Soft moody dark gradient wash on left side so distant house & flickering attic window stay prominent on right!
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(6, 8, 12, 72),
    );
    let left_panel = Rect::from_min_max(
        rect.min,
        pos2(rect.min.x + (rect.width() * 0.44).clamp(280.0, 440.0), rect.max.y),
    );
    painter.rect_filled(
        left_panel,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(7, 9, 13, 186),
    );

    // Subtle horror vignette frame border
    painter.rect_stroke(
        rect.shrink(12.0),
        CornerRadius::ZERO,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(180, 190, 210, 32)),
        StrokeKind::Inside,
    );

    // Top-right creepy VHS timestamp / recording indicator
    let rec_blink = (engine.elapsed_s * 1.8).sin() > 0.0;
    let ts_pos = pos2(rect.right() - 28.0, rect.top() + 26.0);
    if rec_blink {
        painter.circle_filled(
            pos2(ts_pos.x - 122.0, ts_pos.y + 6.0),
            4.5,
            Color32::from_rgb(218, 44, 48),
        );
    }
    painter.text(
        ts_pos,
        Align2::RIGHT_TOP,
        "REC  OCT 19  19:42",
        FontId::monospace(12.0),
        Color32::from_rgba_unmultiplied(214, 220, 226, 175),
    );

    // Left-anchored psychological horror title + menu buttons
    let x0 = rect.left() + 44.0;
    let title_y = rect.top() + (rect.height() * 0.22).clamp(64.0, 165.0);

    // Subtle occasional RGB chromatic glitch split on title letters!
    let glitch_pulse = if (engine.elapsed_s * 1.15).sin() > 0.90 {
        ((engine.elapsed_s * 57.0).sin() * 3.5).round()
    } else {
        0.0
    };
    if glitch_pulse.abs() > 0.5 {
        painter.text(
            pos2(x0 - glitch_pulse, title_y),
            Align2::LEFT_TOP,
            "PINE HOLLOW",
            FontId::monospace(38.0),
            Color32::from_rgba_unmultiplied(220, 42, 62, 160),
        );
        painter.text(
            pos2(x0 + glitch_pulse, title_y),
            Align2::LEFT_TOP,
            "PINE HOLLOW",
            FontId::monospace(38.0),
            Color32::from_rgba_unmultiplied(64, 228, 245, 160),
        );
    }
    painter.text(
        pos2(x0, title_y),
        Align2::LEFT_TOP,
        "PINE HOLLOW",
        FontId::monospace(38.0),
        Color32::from_rgb(236, 234, 228),
    );
    painter.text(
        pos2(x0 + 2.0, title_y + 46.0),
        Align2::LEFT_TOP,
        "A FIRST-PERSON PSYCHOLOGICAL HORROR ADVENTURE",
        FontId::monospace(11.0),
        Color32::from_rgb(156, 164, 176),
    );
    painter.line_segment(
        [pos2(x0, title_y + 68.0), pos2(x0 + 220.0, title_y + 68.0)],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(190, 56, 56, 155)),
    );
    painter.text(
        pos2(x0 + 2.0, title_y + 80.0),
        Align2::LEFT_TOP,
        "\"Don't open the attic after midnight.\"",
        FontId::proportional(13.5),
        Color32::from_rgba_unmultiplied(198, 202, 210, 178),
    );

    let menu_y = title_y + 132.0;
    let btn_w = 228.0;
    let btn_h = 36.0;

    egui::Area::new(ui.scope_id().with("pine_hollow_title_buttons"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(x0, menu_y))
        .show(ui.ctx(), |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            if ui
                .add_sized(
                    vec2(btn_w, btn_h),
                    egui::Button::new(
                        RichText::new("BEGIN NIGHT")
                            .monospace()
                            .strong()
                            .size(14.0)
                            .color(Color32::from_rgb(245, 242, 236)),
                    )
                    .fill(Color32::from_rgba_unmultiplied(136, 28, 34, 224))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(208, 72, 76)))
                    .corner_radius(CornerRadius::same(2)),
                )
                .clicked()
            {
                action = Some(HorrorUiAction::StartGame);
            }

            if ui
                .add_sized(
                    vec2(btn_w, 32.0),
                    egui::Button::new(
                        RichText::new(if engine.controls_hint_open {
                            "HIDE CONTROLS"
                        } else {
                            "CONTROLS"
                        })
                        .monospace()
                        .size(12.5)
                        .color(Color32::from_rgb(212, 218, 228)),
                    )
                    .fill(Color32::from_rgba_unmultiplied(24, 28, 36, 210))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(76, 84, 98)))
                    .corner_radius(CornerRadius::same(2)),
                )
                .clicked()
            {
                engine.controls_hint_open = !engine.controls_hint_open;
            }

            if ui
                .add_sized(
                    vec2(btn_w, 32.0),
                    egui::Button::new(
                        RichText::new("RETURN TO STUDIO")
                            .monospace()
                            .size(12.0)
                            .color(Color32::from_rgb(164, 170, 182)),
                    )
                    .fill(Color32::from_rgba_unmultiplied(18, 20, 26, 185))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(56, 62, 74)))
                    .corner_radius(CornerRadius::same(2)),
                )
                .clicked()
            {
                action = Some(HorrorUiAction::ReturnToStudio);
            }

            if engine.controls_hint_open {
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(12, 14, 19, 220))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(64, 70, 82)))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(btn_w - 20.0);
                        for line in [
                            "WASD + Mouse : Move & Look",
                            "F / Right-Click : Interact / Carry Box",
                            "T : Toggle Flashlight",
                            "Esc : Release Mouse / Pause",
                        ] {
                            ui.label(
                                RichText::new(line)
                                    .monospace()
                                    .size(11.0)
                                    .color(Color32::from_rgb(196, 202, 214)),
                            );
                        }
                    });
            }
        });

    action
}

/// Renders the minimal atmospheric **Health-Only Horror HUD** (NO hunger bar, NO hotbar!),
/// objective tracker, minimal reticle, interaction prompt, and narrative subtitles.
pub fn draw_horror_hud_overlay(ui: &mut Ui, rect: Rect, engine: &HorrorEngine) {
    let painter = ui.painter();

    // 1. Cinematic skip cue during Arrival
    if engine.phase == HorrorPhase::ArrivalCinematic {
        painter.text(
            pos2(rect.right() - 22.0, rect.bottom() - 22.0),
            Align2::RIGHT_BOTTOM,
            "[Space / Enter] Skip",
            FontId::monospace(11.5),
            Color32::from_rgba_unmultiplied(210, 214, 222, 175),
        );
    }

    // 2. Playable 1st-Person minimal Horror HUD
    if engine.phase.is_playable_first_person() {
        // Top-left minimal Objective pill
        let obj = engine.current_objective();
        if !obj.is_empty() {
            let box_rect = Rect::from_min_size(
                pos2(rect.left() + 18.0, rect.top() + 18.0),
                vec2((obj.len() as f32 * 7.2 + 32.0).clamp(180.0, 460.0), 42.0),
            );
            painter.rect_filled(
                box_rect,
                CornerRadius::same(2),
                Color32::from_rgba_unmultiplied(10, 12, 16, 172),
            );
            painter.line_segment(
                [box_rect.left_top(), box_rect.left_bottom()],
                Stroke::new(2.5, Color32::from_rgb(186, 52, 56)),
            );
            painter.text(
                pos2(box_rect.left() + 11.0, box_rect.top() + 7.0),
                Align2::LEFT_TOP,
                "OBJECTIVE",
                FontId::monospace(9.5),
                Color32::from_rgb(188, 92, 96),
            );
            painter.text(
                pos2(box_rect.left() + 11.0, box_rect.top() + 21.0),
                Align2::LEFT_TOP,
                obj,
                FontId::proportional(13.0),
                Color32::from_rgb(232, 234, 238),
            );
        }

        // Bottom-left HEALTH-ONLY bar + subtle ECG pulse (strictly ZERO hunger bar!)
        let hp_rect = Rect::from_min_size(
            pos2(rect.left() + 18.0, rect.bottom() - 56.0),
            vec2(188.0, 38.0),
        );
        painter.rect_filled(
            hp_rect,
            CornerRadius::same(2),
            Color32::from_rgba_unmultiplied(10, 12, 16, 176),
        );
        painter.rect_stroke(
            hp_rect,
            CornerRadius::same(2),
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(140, 148, 164, 58)),
            StrokeKind::Inside,
        );
        let pulse = ((engine.elapsed_s * (engine.heart_bpm / 60.0) * std::f32::consts::TAU).sin()
            * 0.5
            + 0.5)
            .powf(3.0);
        let heart_col = Color32::from_rgb(
            (188.0 + pulse * 62.0) as u8,
            (46.0 + pulse * 26.0) as u8,
            (52.0 + pulse * 20.0) as u8,
        );
        painter.circle_filled(
            pos2(hp_rect.left() + 16.0, hp_rect.center().y),
            4.5 + pulse * 1.4,
            heart_col,
        );
        painter.text(
            pos2(hp_rect.left() + 28.0, hp_rect.top() + 6.0),
            Align2::LEFT_TOP,
            format!("HEALTH  {}", engine.health),
            FontId::monospace(10.5),
            Color32::from_rgb(224, 226, 232),
        );
        let bar_bg = Rect::from_min_size(
            pos2(hp_rect.left() + 28.0, hp_rect.top() + 23.0),
            vec2(146.0, 7.0),
        );
        painter.rect_filled(bar_bg, CornerRadius::same(1), Color32::from_rgb(34, 24, 26));
        let hp_frac = (engine.health as f32 / engine.max_health.max(1) as f32).clamp(0.0, 1.0);
        let bar_fill = Rect::from_min_size(bar_bg.min, vec2(bar_bg.width() * hp_frac, bar_bg.height()));
        painter.rect_filled(bar_fill, CornerRadius::same(1), heart_col);

        // Bottom-right flashlight & carrying status chips
        let fl_txt = if engine.flashlight_on {
            "[T] Flashlight: ON"
        } else {
            "[T] Flashlight: OFF"
        };
        painter.text(
            pos2(rect.right() - 18.0, rect.bottom() - 22.0),
            Align2::RIGHT_BOTTOM,
            fl_txt,
            FontId::monospace(11.0),
            if engine.flashlight_on {
                Color32::from_rgb(245, 232, 178)
            } else {
                Color32::from_rgb(138, 144, 156)
            },
        );

        // Minimal Center Crosshair (2px white dot -> crisp diamond ring when targeting interactable!)
        let c = rect.center();
        if engine.active_prompt.is_some() {
            let r = 6.0;
            painter.line_segment([pos2(c.x, c.y - r), pos2(c.x + r, c.y)], Stroke::new(1.5, Color32::WHITE));
            painter.line_segment([pos2(c.x + r, c.y), pos2(c.x, c.y + r)], Stroke::new(1.5, Color32::WHITE));
            painter.line_segment([pos2(c.x, c.y + r), pos2(c.x - r, c.y)], Stroke::new(1.5, Color32::WHITE));
            painter.line_segment([pos2(c.x - r, c.y), pos2(c.x, c.y - r)], Stroke::new(1.5, Color32::WHITE));
        } else {
            painter.circle_filled(c, 2.0, Color32::from_rgba_unmultiplied(240, 242, 246, 200));
        }

        // Interaction Prompt cleanly below center reticle
        if let Some(prompt) = &engine.active_prompt {
            let pw = (prompt.len() as f32 * 7.6 + 24.0).clamp(140.0, 420.0);
            let pr = Rect::from_center_size(pos2(c.x, c.y + 34.0), vec2(pw, 26.0));
            painter.rect_filled(
                pr,
                CornerRadius::same(2),
                Color32::from_rgba_unmultiplied(8, 10, 14, 198),
            );
            painter.rect_stroke(
                pr,
                CornerRadius::same(2),
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(230, 232, 238, 96)),
                StrokeKind::Inside,
            );
            painter.text(
                pr.center(),
                Align2::CENTER_CENTER,
                prompt,
                FontId::monospace(12.0),
                Color32::from_rgb(244, 242, 234),
            );
        }
    }

    // 3. Atmospheric Narrative Subtitle Bar (bottom-center)
    if !engine.subtitle_text.is_empty() && engine.phase != HorrorPhase::JumpscareCinematic {
        let sw = (engine.subtitle_text.len() as f32 * 6.8 + 34.0).clamp(240.0, rect.width() - 80.0);
        let sr = Rect::from_center_size(pos2(rect.center().x, rect.bottom() - 84.0), vec2(sw, 34.0));
        painter.rect_filled(
            sr,
            CornerRadius::same(2),
            Color32::from_rgba_unmultiplied(6, 7, 10, 192),
        );
        painter.text(
            sr.center(),
            Align2::CENTER_CENTER,
            &engine.subtitle_text,
            FontId::proportional(13.5),
            Color32::from_rgb(236, 234, 228),
        );
    }
}

/// Renders the chilling **PINE HOLLOW** corrupted-tape ending screen.
pub fn draw_horror_ending_overlay(
    ui: &mut Ui,
    rect: Rect,
    engine: &HorrorEngine,
) -> Option<HorrorUiAction> {
    let mut action = None;
    let painter = ui.painter();

    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(6, 6, 9, 178),
    );
    let c = rect.center();
    let jitter = if (engine.elapsed_s * 3.7).sin() > 0.85 {
        2.5
    } else {
        0.0
    };
    painter.text(
        pos2(c.x - jitter, c.y - 96.0),
        Align2::CENTER_CENTER,
        "SIGNAL LOST // 03:14 AM",
        FontId::monospace(13.0),
        Color32::from_rgb(208, 62, 66),
    );
    painter.text(
        pos2(c.x, c.y - 54.0),
        Align2::CENTER_CENTER,
        "PINE HOLLOW",
        FontId::monospace(36.0),
        Color32::from_rgb(238, 236, 230),
    );
    painter.text(
        pos2(c.x, c.y - 12.0),
        Align2::CENTER_CENTER,
        "Some doors were locked from the inside for a reason.",
        FontId::proportional(14.5),
        Color32::from_rgb(176, 182, 194),
    );

    egui::Area::new(ui.scope_id().with("pine_hollow_ending_btns"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(c.x - 115.0, c.y + 28.0))
        .show(ui.ctx(), |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            if ui
                .add_sized(
                    vec2(230.0, 34.0),
                    egui::Button::new(
                        RichText::new("PLAY AGAIN")
                            .monospace()
                            .strong()
                            .size(13.0)
                            .color(Color32::WHITE),
                    )
                    .fill(Color32::from_rgb(138, 30, 36))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(208, 72, 76)))
                    .corner_radius(CornerRadius::same(2)),
                )
                .clicked()
            {
                action = Some(HorrorUiAction::RestartGame);
            }
            if ui
                .add_sized(
                    vec2(230.0, 30.0),
                    egui::Button::new(
                        RichText::new("INSPECT HOUSE IN EDITOR")
                            .monospace()
                            .size(12.0)
                            .color(Color32::from_rgb(214, 220, 230)),
                    )
                    .fill(Color32::from_rgb(30, 34, 42))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(76, 84, 98)))
                    .corner_radius(CornerRadius::same(2)),
                )
                .clicked()
            {
                action = Some(HorrorUiAction::ExploreInEditor);
            }
            if ui
                .add_sized(
                    vec2(230.0, 30.0),
                    egui::Button::new(
                        RichText::new("RETURN TO STUDIO")
                            .monospace()
                            .size(11.5)
                            .color(Color32::from_rgb(160, 166, 178)),
                    )
                    .fill(Color32::from_rgb(20, 22, 28))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(56, 62, 74)))
                    .corner_radius(CornerRadius::same(2)),
                )
                .clicked()
            {
                action = Some(HorrorUiAction::ReturnToStudio);
            }
        });

    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_full_pine_hollow_world_with_house_attic_fence_and_highway() {
        let origin = IVec3::new(0, 64, 0);
        let blocks = build_pine_hollow_world_blocks(origin);
        assert!(blocks.len() > 8000, "world should contain rich forest, road, fence & 2-story+attic house");
        assert!(blocks.iter().any(|(_, b)| b.contains("red_bed")), "bedroom bed must exist");
        assert!(blocks.iter().any(|(_, b)| b.contains("dark_oak_door")), "front & attic doors must exist");
        assert!(blocks.iter().any(|(_, b)| b.contains("spruce_stairs")), "walkable staircases must exist");
        assert!(blocks.iter().any(|(_, b)| b.contains("cobweb")), "attic cobwebs must exist");
        assert!(blocks.iter().any(|(_, b)| b.contains("smooth_quartz")), "highway lane dashes must exist");
    }

    #[test]
    fn full_narrative_flow_boxes_dusk_sleep_attic_jumpscare_ending() {
        let mut eng = HorrorEngine::new(IVec3::new(0, 64, 0));
        assert_eq!(eng.phase, HorrorPhase::TitleMenu);

        let _ = eng.start_new_run();
        assert_eq!(eng.phase, HorrorPhase::ArrivalCinematic);
        let _ = eng.skip_arrival_cinematic();
        assert_eq!(eng.phase, HorrorPhase::Act1MoveBoxes);

        // Pick up and drop all 3 moving boxes inside the living room
        for i in 0..3 {
            let bpos = eng.boxes[i].position;
            let ev_pick = eng.interact(bpos + Vec3::new(0.0, 0.0, 1.0), 180.0, 20.0);
            assert!(ev_pick.play_box_pickup, "box {i} should pick up");
            assert_eq!(eng.carried_box_idx, Some(i));

            let dz = eng.drop_zone_center;
            let ev_drop = eng.interact(dz + Vec3::new(0.0, 0.0, 1.0), 180.0, 25.0);
            assert!(ev_drop.play_box_place, "box {i} should place in drop zone");
            assert_eq!(eng.carried_box_idx, None);
        }
        assert_eq!(eng.boxes_placed_count(), 3);
        assert_eq!(eng.phase, HorrorPhase::Act2ExploreDusk);

        // Progress dusk & sleep in upstairs bedroom
        eng.dusk_progress_01 = 1.0;
        eng.ready_to_sleep = true;
        let bed = eng.bed_pos();
        let _ = eng.interact(bed + Vec3::new(1.0, 0.0, 0.0), 90.0, 10.0);
        assert_eq!(eng.phase, HorrorPhase::SleepCinematic);

        // Midnight attic thud fires and wakes player into Act 3
        let mut thud_fired = false;
        for _ in 0..60 {
            let ev = eng.step(0.1, bed, 0.0, 0.0);
            if ev.play_attic_thud {
                thud_fired = true;
            }
        }
        assert!(thud_fired, "attic thud should fire during sleep cinematic");
        assert_eq!(eng.phase, HorrorPhase::Act3MidnightAttic);
        assert!(eng.attic_door_open, "attic door should mysteriously swing open");

        // Approach the glitched entity in the attic -> triggers jumpscare -> ending
        let near_entity = eng.entity_position + Vec3::new(0.0, 0.0, -2.5);
        let _ = eng.step(0.1, near_entity, 0.0, 0.0);
        assert_eq!(eng.phase, HorrorPhase::JumpscareCinematic);

        let mut scare_fired = false;
        for _ in 0..35 {
            let ev = eng.step(0.1, near_entity, 0.0, 0.0);
            if ev.play_jumpscare {
                scare_fired = true;
            }
        }
        assert!(scare_fired, "jumpscare audio cue should trigger");
        assert_eq!(eng.phase, HorrorPhase::Ending);
    }
}
