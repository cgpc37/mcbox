//! Non-destructive runtime [`CutscenePlayer`] for in-game and preview cutscene playback.
//!
//! Reads [`SequencerDoc`] and [`Sequence`] strictly immutably — never modifies authored tracks
//! or invokes `Sequence::load_named_sequence`.

use crate::sequencer::{EnvSample, ReturnCamera, SequencerDoc, SequencerEvent, SequencerEventKind, lerp_camera_pose};
use crate::{CameraPose, Sequence};
use serde::{Deserialize, Serialize};

/// Lifecycle state of a [`CutscenePlayer`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CutsceneState {
    #[default]
    Idle,
    BlendingIn,
    Playing,
    BlendingOut,
    Finished,
}

/// Output produced by [`CutscenePlayer::tick`] for one simulation/render frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CutsceneFrame {
    pub camera: Option<CameraPose>,
    pub letterbox: f32,
    pub fade: f32,
    pub fired: Vec<SequencerEvent>,
    pub finished: bool,
    pub actor_time: f64,
    pub env: EnvSample,
}

/// Non-destructive cutscene playback controller with smooth camera blend-in/out, letterbox/fade
/// envelopes, skip support, and one-shot event firing.
#[derive(Clone, Debug, Default)]
pub struct CutscenePlayer {
    clip: Option<String>,
    t: f64,
    prev_t: f64,
    state: CutsceneState,
    from_pose: Option<CameraPose>,
    blend_out_from_pose: Option<CameraPose>,
    last_camera_pose: Option<CameraPose>,
    blend_elapsed: f64,
    skippable: bool,
    blend_out_s: f32,
    event_fade: f32,
    event_fade_start: f32,
    event_fade_target: f32,
    event_fade_elapsed: f32,
    event_fade_duration: f32,
}

impl CutscenePlayer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Current playback lifecycle state.
    pub fn state(&self) -> CutsceneState {
        self.state
    }

    /// Returns `true` while the cutscene is blending in, playing, or blending out.
    pub fn is_active(&self) -> bool {
        matches!(
            self.state,
            CutsceneState::BlendingIn | CutsceneState::Playing | CutsceneState::BlendingOut
        )
    }

    /// Returns `true` when the cutscene is active and its clip definition locks gameplay input.
    pub fn locks_input(&self, doc: &SequencerDoc) -> bool {
        if !self.is_active() {
            return false;
        }
        self.clip
            .as_deref()
            .and_then(|name| doc.clip(name))
            .is_some_and(|c| c.lock_input)
    }

    /// Name of the currently playing clip (or `None` when idle).
    pub fn active_clip_name(&self) -> Option<&str> {
        if self.state == CutsceneState::Idle {
            None
        } else {
            self.clip.as_deref()
        }
    }

    /// Current timeline clock (in seconds) within the active clip.
    pub fn current_time(&self) -> f64 {
        self.t
    }

    /// Starts playing the named [`crate::CutsceneClipDef`] from `doc`, capturing `gameplay_pose`
    /// as the blend-in origin. Returns `false` if no clip with `clip_name` exists.
    pub fn start(&mut self, doc: &SequencerDoc, clip_name: &str, gameplay_pose: CameraPose) -> bool {
        let Some(clip) = doc.clip(clip_name) else {
            return false;
        };
        let start = clip.start.max(0.0);
        self.clip = Some(clip.name.clone());
        self.t = start;
        // Place `prev_t` epsilon before `start` so events authored right at `clip.start` fire once.
        self.prev_t = start - 1e-6;
        self.from_pose = Some(gameplay_pose);
        self.blend_out_from_pose = None;
        self.last_camera_pose = Some(gameplay_pose);
        self.blend_elapsed = 0.0;
        self.skippable = clip.skippable;
        self.blend_out_s = clip.blend_out_s.max(0.0);
        self.event_fade = 0.0;
        self.event_fade_start = 0.0;
        self.event_fade_target = 0.0;
        self.event_fade_elapsed = 0.0;
        self.event_fade_duration = 0.0;
        self.state = if clip.blend_in_s > 1e-4 {
            CutsceneState::BlendingIn
        } else {
            CutsceneState::Playing
        };
        true
    }

    /// Skips the active cutscene if it is skippable, jumping cleanly into [`CutsceneState::BlendingOut`]
    /// (or straight to [`CutsceneState::Finished`] if `blend_out_s == 0`).
    pub fn skip(&mut self) {
        if !self.is_active() || !self.skippable {
            return;
        }
        if self.state == CutsceneState::BlendingOut {
            return;
        }
        self.blend_out_from_pose = self.last_camera_pose.or(self.from_pose);
        self.blend_elapsed = 0.0;
        if self.blend_out_s > 1e-4 {
            self.state = CutsceneState::BlendingOut;
        } else {
            self.state = CutsceneState::Finished;
        }
    }

    /// Immediately stops playback and resets the player to [`CutsceneState::Idle`].
    pub fn stop(&mut self) {
        *self = Self::default();
    }

    /// Advances cutscene playback by `dt` seconds without mutating `doc` or `seq`.
    pub fn tick(
        &mut self,
        doc: &SequencerDoc,
        seq: &Sequence,
        dt: f64,
        gameplay_pose: CameraPose,
    ) -> CutsceneFrame {
        let dt = dt.max(0.0);
        if matches!(self.state, CutsceneState::Idle | CutsceneState::Finished) {
            return CutsceneFrame {
                camera: None,
                letterbox: 0.0,
                fade: 0.0,
                fired: Vec::new(),
                finished: self.state == CutsceneState::Finished,
                actor_time: self.t,
                env: EnvSample::default(),
            };
        }

        let Some(clip) = self.clip.as_deref().and_then(|name| doc.clip(name)) else {
            self.state = CutsceneState::Finished;
            return CutsceneFrame {
                finished: true,
                actor_time: self.t,
                ..Default::default()
            };
        };

        self.skippable = clip.skippable;
        self.blend_out_s = clip.blend_out_s.max(0.0);
        let clip_start = clip.start.max(0.0);
        let clip_end = clip.end.max(clip_start);
        let blend_in_s = f64::from(clip.blend_in_s.max(0.0));
        let blend_out_s = f64::from(clip.blend_out_s.max(0.0));

        match self.state {
            CutsceneState::BlendingIn => {
                self.blend_elapsed += dt;
                let u = if blend_in_s <= 1e-6 {
                    1.0
                } else {
                    (self.blend_elapsed / blend_in_s).clamp(0.0, 1.0) as f32
                };
                let smooth = smoothstep(u);
                let env = doc.sample_env(clip_start);
                let target_pose = doc.active_camera_pose(seq, clip_start);
                let camera = target_pose.map(|to| {
                    let from = self.from_pose.unwrap_or(gameplay_pose);
                    lerp_camera_pose(from, to, smooth)
                });
                if let Some(cam) = camera {
                    self.last_camera_pose = Some(cam);
                }

                let target_letterbox = env.letterbox.unwrap_or(clip.letterbox_aspect).max(0.0);
                let letterbox = target_letterbox * smooth;
                let fade = env.fade.map(|v| v.clamp(0.0, 1.0) * smooth).unwrap_or(0.0);

                if self.blend_elapsed >= blend_in_s - 1e-9 {
                    self.state = CutsceneState::Playing;
                    self.blend_elapsed = 0.0;
                }

                CutsceneFrame {
                    camera,
                    letterbox,
                    fade,
                    fired: Vec::new(),
                    finished: false,
                    actor_time: clip_start,
                    env,
                }
            }
            CutsceneState::Playing => {
                let prev = self.prev_t;
                let next_t = (self.t + dt).min(clip_end);
                let fired: Vec<SequencerEvent> = doc
                    .events_crossed(prev, next_t, false)
                    .into_iter()
                    .filter(|e| e.time >= clip_start - 1e-6 && e.time <= clip_end + 1e-6)
                    .cloned()
                    .collect();

                for ev in &fired {
                    if let SequencerEventKind::Fade { to_black, seconds } = ev.kind {
                        self.event_fade_start = self.event_fade;
                        self.event_fade_target = to_black.clamp(0.0, 1.0);
                        self.event_fade_elapsed = 0.0;
                        self.event_fade_duration = seconds.max(0.0);
                        if self.event_fade_duration <= 1e-4 {
                            self.event_fade = self.event_fade_target;
                        }
                    }
                }
                self.advance_event_fade(dt as f32);

                self.t = next_t;
                self.prev_t = next_t;

                let env = doc.sample_env(self.t);
                let camera = doc.active_camera_pose(seq, self.t);
                if let Some(cam) = camera {
                    self.last_camera_pose = Some(cam);
                }

                let letterbox = env.letterbox.unwrap_or(clip.letterbox_aspect).max(0.0);
                let fade = env.fade.unwrap_or(self.event_fade).clamp(0.0, 1.0);

                let mut finished = false;
                if self.t >= clip_end - 1e-9 {
                    self.blend_out_from_pose = camera.or(self.last_camera_pose);
                    self.blend_elapsed = 0.0;
                    if blend_out_s > 1e-4 {
                        self.state = CutsceneState::BlendingOut;
                    } else {
                        self.state = CutsceneState::Finished;
                        finished = true;
                    }
                }

                CutsceneFrame {
                    camera,
                    letterbox,
                    fade,
                    fired,
                    finished,
                    actor_time: self.t,
                    env,
                }
            }
            CutsceneState::BlendingOut => {
                self.blend_elapsed += dt;
                let u = if blend_out_s <= 1e-6 {
                    1.0
                } else {
                    (self.blend_elapsed / blend_out_s).clamp(0.0, 1.0) as f32
                };
                let smooth = smoothstep(u);
                let env = doc.sample_env(self.t);
                let return_pose = match clip.return_camera {
                    ReturnCamera::Player => gameplay_pose,
                    ReturnCamera::Previous => self.from_pose.unwrap_or(gameplay_pose),
                };
                let from_pose = self
                    .blend_out_from_pose
                    .or(self.last_camera_pose)
                    .or_else(|| doc.active_camera_pose(seq, self.t));
                let camera = from_pose.map(|from| lerp_camera_pose(from, return_pose, smooth));
                if let Some(cam) = camera {
                    self.last_camera_pose = Some(cam);
                }

                let target_letterbox = env.letterbox.unwrap_or(clip.letterbox_aspect).max(0.0);
                let base_fade = env.fade.unwrap_or(self.event_fade).clamp(0.0, 1.0);
                let finished = self.blend_elapsed >= blend_out_s - 1e-9;
                let letterbox = if finished {
                    0.0
                } else {
                    target_letterbox * (1.0 - smooth)
                };
                let fade = if finished {
                    0.0
                } else {
                    base_fade * (1.0 - smooth)
                };

                if finished {
                    self.state = CutsceneState::Finished;
                }

                CutsceneFrame {
                    camera,
                    letterbox,
                    fade,
                    fired: Vec::new(),
                    finished,
                    actor_time: self.t,
                    env,
                }
            }
            CutsceneState::Idle | CutsceneState::Finished => CutsceneFrame {
                finished: self.state == CutsceneState::Finished,
                actor_time: self.t,
                ..Default::default()
            },
        }
    }

    fn advance_event_fade(&mut self, dt: f32) {
        if self.event_fade_duration > 1e-4 {
            self.event_fade_elapsed += dt.max(0.0);
            let u = (self.event_fade_elapsed / self.event_fade_duration).clamp(0.0, 1.0);
            self.event_fade =
                self.event_fade_start + (self.event_fade_target - self.event_fade_start) * u;
            if u >= 1.0 {
                self.event_fade = self.event_fade_target;
                self.event_fade_duration = 0.0;
            }
        }
    }
}

fn smoothstep(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}
