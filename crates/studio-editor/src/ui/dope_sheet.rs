//! Master Sequencer & Animation Dope Sheet:
//! - Collapsible track groups: **Cameras & Cuts | Events & Subtitles | Environment | Actors | Audio**
//! - Interactive camera cuts & typed sequencer events stored in `Sequence.extensions["sequencer"]`
//! - Frame ruler with named markers (`M`) & sequencer event flags, Blender-style Start/End range
//! - Click / Shift+click / cross-actor box selection, drag-to-retime (keys, cuts, events)
//! - Keying shortcuts: `I` (Key Selected), `Shift+I` (Key All Bones), `Alt+I` (Delete Key)
//! - `Ctrl+C`/`Ctrl+V`, `Delete`, and WAV waveform lanes.

use super::theme;
use super::{
    AudioBrowserTab, AudioPickerTarget, Selection, StudioCommand, StudioState, Workspace,
};
use crate::audio_waveform::{AudioDecodeState, AudioWaveform, generate_demo_wav};
use egui::{Align2, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, Vec2};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;
use studio_timeline::{
    AudioBus, AudioSource, AudioTrackClip, BoneId, BoneMask, CameraPose, Channel, Interpolation,
    Keyframe, NlaStrip, Sequence, SequencerDoc, SequencerEventKind, Vec3Track,
};

pub use studio_timeline::EnvChannelId;

/// A named timeline marker persisted in `sequence.extensions["markers"]`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineMarker {
    pub id: u64,
    pub frame: u32,
    pub name: String,
}

/// Top-level collapsible track groups in the Master Sequencer Dope Sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DopeGroup {
    CamerasAndCuts,
    EventsAndSubtitles,
    Environment,
    Actors,
    Audio,
}

impl DopeGroup {
    pub fn label(self) -> &'static str {
        match self {
            Self::CamerasAndCuts => "Cameras & Cuts",
            Self::EventsAndSubtitles => "Events & Subtitles",
            Self::Environment => "Environment",
            Self::Actors => "Actors",
            Self::Audio => "Audio",
        }
    }

    pub fn accent(self) -> Color32 {
        match self {
            Self::CamerasAndCuts => theme::AMBER,
            Self::EventsAndSubtitles => theme::ACCENT_GREEN_BRIGHT,
            Self::Environment => Color32::from_rgb(186, 146, 248),
            Self::Actors => theme::CYAN,
            Self::Audio => Color32::from_rgb(96, 210, 198),
        }
    }
}

/// Identifies a single track row in the Master Sequencer Dope Sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DopeTrackId {
    Camera,
    CameraCut,
    Event,
    Env(EnvChannelId),
    ActorRootPos(usize),
    ActorBoneRot { actor: usize, bone: BoneId },
    LimbBend { actor: usize, bone: BoneId },
    IkTarget { actor: usize, bone: BoneId },
    Audio(usize),
}

/// Reference to a single keyframe diamond in the Dope Sheet (snapped to frame index).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DopeKeyRef {
    pub track: DopeTrackId,
    pub frame: u32,
}

/// Stored keyframe payload used for copy/paste and retiming.
#[derive(Clone, Debug)]
pub enum CopiedTrackValue {
    Vec3 {
        value: Vec3,
        interp: Interpolation,
        in_tan: [[f32; 2]; 3],
        out_tan: [[f32; 2]; 3],
    },
    Scalar {
        value: f32,
        interp: Interpolation,
        in_tan: [f32; 2],
        out_tan: [f32; 2],
    },
    Camera {
        pose: CameraPose,
        interp: Interpolation,
    },
}

/// One keyframe entry inside the Dope Sheet clipboard.
#[derive(Clone, Debug)]
pub struct CopiedKeyEntry {
    pub track: DopeTrackId,
    pub frame_offset: i32,
    pub payload: CopiedTrackValue,
}

/// Keyframe clipboard supporting multi-track `Ctrl+C` / `Ctrl+V`.
#[derive(Clone, Debug, Default)]
pub struct KeyClipboard {
    pub entries: Vec<CopiedKeyEntry>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AudioDragMode {
    #[default]
    Move,
    TrimLeft,
    TrimRight,
}

/// Interactive state for the Master Sequencer Dope Sheet panel.
#[derive(Clone, Debug, Default)]
pub struct DopeSheetState {
    pub collapsed_actors: BTreeSet<usize>,
    pub collapsed_nla_actors: BTreeSet<usize>,
    pub collapsed_groups: BTreeSet<DopeGroup>,
    pub selected_keys: BTreeSet<DopeKeyRef>,
    pub selected_cut_ids: BTreeSet<u32>,
    pub selected_event_ids: BTreeSet<u32>,
    pub selected_audio_clip_ids: BTreeSet<u64>,
    /// Selected non-destructive NLA strip `(actor_idx, strip_id)`.
    pub selected_nla_strip: Option<(usize, u64)>,
    pub drag_nla_strip: Option<(usize, u64)>,
    pub drag_nla_start_x: f32,
    pub drag_nla_orig_start_s: f32,
    pub active_env_channel: Option<EnvChannelId>,
    pub clipboard: KeyClipboard,
    pub show_all_bones: bool,
    pub box_select_start: Option<Pos2>,
    pub box_select_current: Option<Pos2>,
    pub drag_retime_start_x: Option<f32>,
    pub drag_retime_delta_frames: i32,
    pub drag_seq_start_x: Option<f32>,
    pub drag_seq_delta_frames: i32,
    pub drag_audio_clip_id: Option<u64>,
    pub drag_audio_mode: AudioDragMode,
    pub drag_audio_start_x: f32,
    pub drag_audio_orig_start_time: f64,
    pub drag_audio_orig_trim_in: f64,
    pub drag_audio_orig_trim_out: f64,
    pub context_audio_clip_id: Option<u64>,
    pub renaming_marker_id: Option<u64>,
    pub rename_marker_buf: String,
    pub next_marker_id: u64,
    pub add_event_open: bool,
    pub add_event_kind: usize,
    pub add_event_primary: String,
    pub add_event_secondary: String,
    pub add_event_number: f32,
    pub add_event_label: String,
}

impl DopeSheetState {
    pub fn with_defaults(actor_count: usize) -> Self {
        let mut collapsed_actors = BTreeSet::new();
        // Keep Actor 0 expanded, collapse secondary actors so initial 1440x860 view is clean
        for i in 1..actor_count {
            collapsed_actors.insert(i);
        }
        Self {
            collapsed_actors,
            next_marker_id: 1,
            add_event_number: 2.5,
            ..Default::default()
        }
    }
}

fn frame_to_time(frame: u32, fps: f64) -> f64 {
    frame as f64 / fps.max(1.0)
}

fn time_to_frame(time: f64, fps: f64) -> u32 {
    (time * fps.max(1.0)).round().max(0.0) as u32
}

fn frame_eps(fps: f64) -> f64 {
    0.45 / fps.max(1.0)
}

fn channel_key_frames(ch: &Channel, fps: f64) -> Vec<u32> {
    let mut frames: Vec<u32> = ch
        .keys
        .iter()
        .map(|k| time_to_frame(k.time, fps))
        .collect();
    frames.sort_unstable();
    frames.dedup();
    frames
}

fn vec3_key_frames(track: &Vec3Track, fps: f64) -> Vec<u32> {
    let mut frames: Vec<u32> = track
        .key_times()
        .into_iter()
        .map(|t| time_to_frame(t, fps))
        .collect();
    frames.sort_unstable();
    frames.dedup();
    frames
}

pub fn camera_key_frames(seq: &Sequence) -> Vec<u32> {
    let fps = seq.fps.max(1.0);
    let mut times = seq.camera.position.key_times();
    times.extend(seq.camera.target.key_times());
    times.extend(seq.camera.fov.keys.iter().map(|k| k.time));
    times.extend(seq.camera.roll.keys.iter().map(|k| k.time));
    let mut frames: Vec<u32> = times.into_iter().map(|t| time_to_frame(t, fps)).collect();
    frames.sort_unstable();
    frames.dedup();
    frames
}

fn read_channel_key_near(ch: &Channel, t: f64, eps: f64) -> Option<Keyframe> {
    ch.keys
        .iter()
        .copied()
        .find(|k| (k.time - t).abs() <= eps)
}

fn capture_scalar_channel(ch: &Channel, t: f64, eps: f64, default: f32) -> CopiedTrackValue {
    let k = read_channel_key_near(ch, t, eps);
    CopiedTrackValue::Scalar {
        value: k.map(|k| k.value).unwrap_or_else(|| ch.sample(t, default)),
        interp: k.map(|k| k.interpolation).unwrap_or(Interpolation::SmoothStep),
        in_tan: k.map(|k| k.in_tangent).unwrap_or([-0.33, 0.0]),
        out_tan: k.map(|k| k.out_tangent).unwrap_or([0.33, 0.0]),
    }
}

fn write_scalar_channel(ch: &mut Channel, time: f64, payload: &CopiedTrackValue) {
    if let CopiedTrackValue::Scalar {
        value,
        interp,
        in_tan,
        out_tan,
    } = *payload
    {
        ch.set_key(time, value, interp);
        if let Some(k) = ch.keys.iter_mut().find(|k| (k.time - time).abs() < 1e-4) {
            k.in_tangent = in_tan;
            k.out_tangent = out_tan;
        }
    }
}

fn capture_track_value(seq: &Sequence, track: DopeTrackId, frame: u32) -> Option<CopiedTrackValue> {
    let fps = seq.fps.max(1.0);
    let t = frame_to_time(frame, fps);
    let eps = frame_eps(fps);
    match track {
        DopeTrackId::Camera => {
            let pose = seq.camera.sample(t);
            let interp = read_channel_key_near(&seq.camera.position.x, t, eps)
                .map(|k| k.interpolation)
                .unwrap_or(Interpolation::CatmullRom);
            Some(CopiedTrackValue::Camera { pose, interp })
        }
        DopeTrackId::Env(env_id) => {
            let doc = SequencerDoc::from_sequence(seq);
            let ch = doc.env.channel(env_id);
            read_channel_key_near(ch, t, eps)?;
            Some(capture_scalar_channel(
                ch,
                t,
                eps,
                env_id.default_key_value(),
            ))
        }
        DopeTrackId::ActorRootPos(actor) => {
            let rig = seq.actors.get(actor)?;
            Some(capture_vec3_track(&rig.root_position, t, eps))
        }
        DopeTrackId::ActorBoneRot { actor, bone } => {
            let rig = seq.actors.get(actor)?;
            let tr = rig.bone_rotations_deg.get(&bone)?;
            Some(capture_vec3_track(tr, t, eps))
        }
        DopeTrackId::LimbBend { actor, bone } => {
            let rig = seq.actors.get(actor)?;
            let ch = rig.limb_bends_deg.get(&bone)?;
            read_channel_key_near(ch, t, eps)?;
            Some(capture_scalar_channel(ch, t, eps, 0.0))
        }
        DopeTrackId::IkTarget { actor, bone } => {
            let rig = seq.actors.get(actor)?;
            let tr = rig.ik_targets.get(&bone)?;
            Some(capture_vec3_track(tr, t, eps))
        }
        DopeTrackId::CameraCut | DopeTrackId::Event | DopeTrackId::Audio(_) => None,
    }
}

fn capture_vec3_track(tr: &Vec3Track, t: f64, eps: f64) -> CopiedTrackValue {
    let v = tr.sample(t, Vec3::ZERO);
    let kx = read_channel_key_near(&tr.x, t, eps);
    let ky = read_channel_key_near(&tr.y, t, eps);
    let kz = read_channel_key_near(&tr.z, t, eps);
    let interp = kx
        .or(ky)
        .or(kz)
        .map(|k| k.interpolation)
        .unwrap_or(Interpolation::SmoothStep);
    let def_in = [-0.33, 0.0];
    let def_out = [0.33, 0.0];
    CopiedTrackValue::Vec3 {
        value: v,
        interp,
        in_tan: [
            kx.map(|k| k.in_tangent).unwrap_or(def_in),
            ky.map(|k| k.in_tangent).unwrap_or(def_in),
            kz.map(|k| k.in_tangent).unwrap_or(def_in),
        ],
        out_tan: [
            kx.map(|k| k.out_tangent).unwrap_or(def_out),
            ky.map(|k| k.out_tangent).unwrap_or(def_out),
            kz.map(|k| k.out_tangent).unwrap_or(def_out),
        ],
    }
}

fn write_vec3_track(tr: &mut Vec3Track, time: f64, payload: &CopiedTrackValue) {
    if let CopiedTrackValue::Vec3 {
        value,
        interp,
        in_tan,
        out_tan,
    } = *payload
    {
        tr.set_key(time, value, interp);
        for (idx, ch) in [&mut tr.x, &mut tr.y, &mut tr.z].into_iter().enumerate() {
            if let Some(k) = ch.keys.iter_mut().find(|k| (k.time - time).abs() < 1e-4) {
                k.in_tangent = in_tan[idx];
                k.out_tangent = out_tan[idx];
            }
        }
    }
}

fn write_track_value(
    seq: &mut Sequence,
    track: DopeTrackId,
    frame: u32,
    payload: &CopiedTrackValue,
) {
    let time = frame_to_time(frame, seq.fps);
    match (track, payload) {
        (DopeTrackId::Camera, CopiedTrackValue::Camera { pose, interp }) => {
            seq.camera.set_key(time, *pose, *interp);
        }
        (DopeTrackId::Env(env_id), CopiedTrackValue::Scalar { .. }) => {
            let mut doc = SequencerDoc::from_sequence(seq);
            write_scalar_channel(doc.env.channel_mut(env_id), time, payload);
            doc.write_to(seq);
        }
        (DopeTrackId::ActorRootPos(actor), _) => {
            if let Some(rig) = seq.actors.get_mut(actor) {
                write_vec3_track(&mut rig.root_position, time, payload);
            }
        }
        (DopeTrackId::ActorBoneRot { actor, bone }, _) => {
            if let Some(rig) = seq.actors.get_mut(actor) {
                let tr = rig.bone_rotations_deg.entry(bone).or_default();
                write_vec3_track(tr, time, payload);
            }
        }
        (DopeTrackId::LimbBend { actor, bone }, CopiedTrackValue::Scalar { .. }) => {
            if let Some(rig) = seq.actors.get_mut(actor) {
                let ch = rig.limb_bends_deg.entry(bone).or_default();
                write_scalar_channel(ch, time, payload);
            }
        }
        (DopeTrackId::IkTarget { actor, bone }, _) => {
            if let Some(rig) = seq.actors.get_mut(actor) {
                let tr = rig.ik_targets.entry(bone).or_default();
                write_vec3_track(tr, time, payload);
            }
        }
        _ => {}
    }
}

fn remove_track_key(seq: &mut Sequence, track: DopeTrackId, frame: u32) -> bool {
    let fps = seq.fps.max(1.0);
    let t = frame_to_time(frame, fps);
    let eps = frame_eps(fps);
    match track {
        DopeTrackId::Camera => {
            let mut removed = false;
            removed |= seq.camera.position.x.remove_key_near(t, eps);
            removed |= seq.camera.position.y.remove_key_near(t, eps);
            removed |= seq.camera.position.z.remove_key_near(t, eps);
            removed |= seq.camera.target.x.remove_key_near(t, eps);
            removed |= seq.camera.target.y.remove_key_near(t, eps);
            removed |= seq.camera.target.z.remove_key_near(t, eps);
            removed |= seq.camera.fov.remove_key_near(t, eps);
            removed |= seq.camera.roll.remove_key_near(t, eps);
            removed
        }
        DopeTrackId::Env(env_id) => {
            let mut doc = SequencerDoc::from_sequence(seq);
            let removed = doc.env.channel_mut(env_id).remove_key_near(t, eps);
            if removed {
                doc.write_to(seq);
            }
            removed
        }
        DopeTrackId::ActorRootPos(actor) => {
            let Some(rig) = seq.actors.get_mut(actor) else {
                return false;
            };
            let mut removed = false;
            removed |= rig.root_position.x.remove_key_near(t, eps);
            removed |= rig.root_position.y.remove_key_near(t, eps);
            removed |= rig.root_position.z.remove_key_near(t, eps);
            removed
        }
        DopeTrackId::ActorBoneRot { actor, bone } => {
            let Some(rig) = seq.actors.get_mut(actor) else {
                return false;
            };
            let Some(tr) = rig.bone_rotations_deg.get_mut(&bone) else {
                return false;
            };
            let mut removed = false;
            removed |= tr.x.remove_key_near(t, eps);
            removed |= tr.y.remove_key_near(t, eps);
            removed |= tr.z.remove_key_near(t, eps);
            removed
        }
        DopeTrackId::LimbBend { actor, bone } => {
            let Some(rig) = seq.actors.get_mut(actor) else {
                return false;
            };
            let Some(ch) = rig.limb_bends_deg.get_mut(&bone) else {
                return false;
            };
            ch.remove_key_near(t, eps)
        }
        DopeTrackId::IkTarget { actor, bone } => {
            let Some(rig) = seq.actors.get_mut(actor) else {
                return false;
            };
            let Some(tr) = rig.ik_targets.get_mut(&bone) else {
                return false;
            };
            let mut removed = false;
            removed |= tr.x.remove_key_near(t, eps);
            removed |= tr.y.remove_key_near(t, eps);
            removed |= tr.z.remove_key_near(t, eps);
            removed
        }
        DopeTrackId::CameraCut | DopeTrackId::Event | DopeTrackId::Audio(_) => false,
    }
}

/// Retimes selected sequencer events (by ID) and camera cuts (by ID) by `delta_frames`,
/// clamping timestamps to `[0.0, duration]` while preserving each cut's span when possible.
///
/// Returns the total number of events and cuts shifted.
pub fn retime_events_and_cuts(
    doc: &mut SequencerDoc,
    selected_event_ids: &BTreeSet<u32>,
    selected_cut_ids: &BTreeSet<u32>,
    delta_frames: i32,
    fps: f64,
    duration: f64,
) -> usize {
    if delta_frames == 0 || (selected_event_ids.is_empty() && selected_cut_ids.is_empty()) {
        return 0;
    }
    let delta_s = delta_frames as f64 / fps.max(1.0);
    let max_t = duration.max(0.0);
    let mut moved = 0usize;

    for ev in &mut doc.events {
        if selected_event_ids.contains(&ev.id) {
            ev.time = (ev.time + delta_s).clamp(0.0, max_t);
            moved += 1;
        }
    }
    if !selected_event_ids.is_empty() {
        doc.events
            .sort_by(|a, b| a.time.total_cmp(&b.time).then_with(|| a.id.cmp(&b.id)));
    }

    for cut in &mut doc.cuts {
        if selected_cut_ids.contains(&cut.id) {
            let span = (cut.end - cut.start).max(0.0);
            let new_start = (cut.start + delta_s).clamp(0.0, (max_t - span).max(0.0));
            cut.start = new_start;
            cut.end = (new_start + span).min(max_t);
            moved += 1;
        }
    }
    if !selected_cut_ids.is_empty() {
        doc.cuts
            .sort_by(|a, b| a.start.total_cmp(&b.start).then_with(|| a.id.cmp(&b.id)));
    }

    moved
}

/// Retimes all `selected` keyframes by `delta_frames` (clamped to `[0, total_frames]`),
/// returning the updated selection set.
pub fn retime_selected_keys(
    seq: &mut Sequence,
    selected: &BTreeSet<DopeKeyRef>,
    delta_frames: i32,
) -> BTreeSet<DopeKeyRef> {
    if delta_frames == 0 || selected.is_empty() {
        return selected.clone();
    }
    let max_frame = seq.total_frames() as i64;
    let mut staged: Vec<(DopeKeyRef, u32, CopiedTrackValue)> = Vec::with_capacity(selected.len());
    for &kref in selected {
        if let Some(payload) = capture_track_value(seq, kref.track, kref.frame) {
            let new_frame = (kref.frame as i64 + delta_frames as i64).clamp(0, max_frame) as u32;
            staged.push((kref, new_frame, payload));
        }
    }
    for (old_ref, _, _) in &staged {
        remove_track_key(seq, old_ref.track, old_ref.frame);
    }
    let mut new_selected = BTreeSet::new();
    for (old_ref, new_frame, payload) in staged {
        write_track_value(seq, old_ref.track, new_frame, &payload);
        new_selected.insert(DopeKeyRef {
            track: old_ref.track,
            frame: new_frame,
        });
    }
    new_selected
}

/// Copies all `selected` keyframes relative to the earliest selected frame.
pub fn copy_selected_keys(seq: &Sequence, selected: &BTreeSet<DopeKeyRef>) -> KeyClipboard {
    let Some(min_frame) = selected.iter().map(|k| k.frame).min() else {
        return KeyClipboard::default();
    };
    let mut entries = Vec::with_capacity(selected.len());
    for &kref in selected {
        if let Some(payload) = capture_track_value(seq, kref.track, kref.frame) {
            entries.push(CopiedKeyEntry {
                track: kref.track,
                frame_offset: (kref.frame as i64 - min_frame as i64) as i32,
                payload,
            });
        }
    }
    KeyClipboard { entries }
}

/// Pastes clipboard entries starting at `target_frame` and returns the newly created key refs.
pub fn paste_keys_at_frame(
    seq: &mut Sequence,
    clipboard: &KeyClipboard,
    target_frame: u32,
) -> BTreeSet<DopeKeyRef> {
    let max_frame = seq.total_frames() as i64;
    let mut pasted = BTreeSet::new();
    for entry in &clipboard.entries {
        let dest_frame =
            (target_frame as i64 + entry.frame_offset as i64).clamp(0, max_frame) as u32;
        write_track_value(seq, entry.track, dest_frame, &entry.payload);
        pasted.insert(DopeKeyRef {
            track: entry.track,
            frame: dest_frame,
        });
    }
    pasted
}

/// Deletes all `selected` keyframes from `seq`, returning how many keys were removed.
pub fn delete_selected_keys(seq: &mut Sequence, selected: &BTreeSet<DopeKeyRef>) -> usize {
    let mut count = 0;
    for &kref in selected {
        if remove_track_key(seq, kref.track, kref.frame) {
            count += 1;
        }
    }
    count
}

/// Inserts a keyframe at the current playhead for the active selection (or active environment channel).
pub fn key_selected_at_playhead(state: &mut StudioState) -> bool {
    let t = state.sequence.current_time;
    let interp = state.active_interpolation;
    let frame = state.sequence.current_frame();

    if let Some(env_id) = state.dope_sheet.active_env_channel {
        let mut doc = SequencerDoc::from_sequence(&state.sequence);
        let ch = doc.env.channel_mut(env_id);
        let val = ch.sample(t, env_id.default_key_value());
        ch.set_key(t, val, interp);
        doc.write_to(&mut state.sequence);
        state.status_message = format!("Keyed {} @ frame {frame}", env_id.label());
        return true;
    }

    match state.selection {
        Selection::DirectorCamera => {
            let pose = state.sequence.camera.sample(t);
            state.sequence.camera.set_key(t, pose, interp);
            state.status_message = format!("Keyed Director Camera @ frame {frame}");
            true
        }
        Selection::ActorBone { actor, bone } => {
            if let Some(rig) = state.sequence.actors.get_mut(actor) {
                if bone == BoneId::Root {
                    let pos = rig.root_position.sample(t, Vec3::ZERO);
                    rig.root_position.set_key(t, pos, interp);
                }
                let rot = rig.bone_rotation_at(bone, t);
                rig.set_bone_rotation(bone, t, rot, interp);
                if bone.is_limb() {
                    let bend = rig.limb_bend_at(bone, t);
                    rig.set_limb_bend(bone, t, bend, interp);
                }
                state.status_message =
                    format!("Keyed {}::{} @ frame {frame}", rig.name, bone.label());
                return true;
            }
            false
        }
        Selection::IkTarget { actor, bone } => {
            if let Some(rig) = state.sequence.actors.get_mut(actor) {
                let target = rig.ik_target_at(bone, t);
                rig.set_ik_target(bone, t, target, interp);
                state.status_message = format!(
                    "Keyed {}::{} IK Target @ frame {frame}",
                    rig.name,
                    bone.label()
                );
                return true;
            }
            false
        }
        _ => false,
    }
}

/// Keys root position, all 7 bone rotations, and all 4 limb bends of the active actor at the playhead.
pub fn key_all_bones_at_playhead(state: &mut StudioState) -> bool {
    let actor_idx = state
        .selected_actor_bone()
        .map(|(a, _)| a)
        .or(match state.selection {
            Selection::IkTarget { actor, .. } => Some(actor),
            _ => None,
        })
        .unwrap_or(0);
    let t = state.sequence.current_time;
    let interp = state.active_interpolation;
    let frame = state.sequence.current_frame();

    let Some(rig) = state.sequence.actors.get_mut(actor_idx) else {
        return false;
    };
    let pos = rig.root_position.sample(t, Vec3::ZERO);
    rig.root_position.set_key(t, pos, interp);
    for bone in BoneId::ALL {
        let rot = rig.bone_rotation_at(bone, t);
        rig.set_bone_rotation(bone, t, rot, interp);
        if bone.is_limb() {
            let bend = rig.limb_bend_at(bone, t);
            rig.set_limb_bend(bone, t, bend, interp);
            if rig.is_ik_enabled(bone) {
                let target = rig.ik_target_at(bone, t);
                rig.set_ik_target(bone, t, target, interp);
            }
        }
    }
    state.status_message = format!("Keyed all bones of {} @ frame {frame}", rig.name);
    true
}

/// Deletes the keyframe at the current playhead frame for the active selection (or active env channel).
pub fn delete_key_at_playhead(state: &mut StudioState) -> bool {
    let frame = state.sequence.current_frame();
    if let Some(env_id) = state.dope_sheet.active_env_channel {
        let removed = remove_track_key(&mut state.sequence, DopeTrackId::Env(env_id), frame);
        if removed {
            state.status_message = format!("Deleted {} key @ frame {frame}", env_id.label());
        }
        return removed;
    }

    let removed = match state.selection {
        Selection::DirectorCamera => {
            remove_track_key(&mut state.sequence, DopeTrackId::Camera, frame)
        }
        Selection::ActorBone { actor, bone } => {
            let mut r = remove_track_key(
                &mut state.sequence,
                DopeTrackId::ActorBoneRot { actor, bone },
                frame,
            );
            if bone == BoneId::Root {
                r |= remove_track_key(&mut state.sequence, DopeTrackId::ActorRootPos(actor), frame);
            }
            if bone.is_limb() {
                r |= remove_track_key(
                    &mut state.sequence,
                    DopeTrackId::LimbBend { actor, bone },
                    frame,
                );
            }
            r
        }
        Selection::IkTarget { actor, bone } => remove_track_key(
            &mut state.sequence,
            DopeTrackId::IkTarget { actor, bone },
            frame,
        ),
        _ => false,
    };
    if removed {
        state.status_message = format!("Deleted keyframe @ frame {frame}");
    }
    removed
}

enum DopeRow {
    GroupHeader {
        group: DopeGroup,
        collapsed: bool,
        badge: String,
    },
    Camera {
        frames: Vec<u32>,
    },
    CameraCuts,
    EventsLane,
    EnvCurve {
        channel: EnvChannelId,
        frames: Vec<u32>,
    },
    ActorHeader {
        actor: usize,
        name: String,
        collapsed: bool,
        summary_frames: Vec<u32>,
    },
    ActorNlaClips {
        actor: usize,
        collapsed: bool,
    },
    ActorRootPos {
        actor: usize,
        frames: Vec<u32>,
    },
    ActorBoneRot {
        actor: usize,
        bone: BoneId,
        frames: Vec<u32>,
    },
    LimbBend {
        actor: usize,
        bone: BoneId,
        frames: Vec<u32>,
    },
    IkTarget {
        actor: usize,
        bone: BoneId,
        frames: Vec<u32>,
    },
    AudioTrackLane {
        track_id: u64,
    },
}

fn event_color(kind: &SequencerEventKind) -> Color32 {
    match kind {
        SequencerEventKind::FireLogicEvent { .. } => theme::ACCENT_GREEN_BRIGHT,
        SequencerEventKind::Subtitle { .. } => theme::CYAN,
        SequencerEventKind::PlaySfx { .. } => theme::AMBER,
        SequencerEventKind::SetVar { .. } => Color32::from_rgb(206, 152, 245),
        SequencerEventKind::PlayActorPose { .. } => Color32::from_rgb(245, 132, 168),
        SequencerEventKind::Fade { .. } => Color32::from_rgb(200, 206, 218),
    }
}

fn env_color(ch: EnvChannelId) -> Color32 {
    match ch {
        EnvChannelId::TimeOfDay => Color32::from_rgb(248, 198, 78),
        EnvChannelId::PostFxBlend => Color32::from_rgb(186, 146, 248),
        EnvChannelId::Fade => Color32::from_rgb(176, 186, 204),
        EnvChannelId::Letterbox => Color32::from_rgb(92, 212, 196),
    }
}

fn cut_color(camera_id: u32) -> Color32 {
    const PALETTE: [Color32; 6] = [
        Color32::from_rgb(76, 134, 224),
        Color32::from_rgb(228, 148, 56),
        Color32::from_rgb(84, 186, 114),
        Color32::from_rgb(178, 114, 228),
        Color32::from_rgb(226, 98, 128),
        Color32::from_rgb(76, 188, 206),
    ];
    PALETTE[(camera_id as usize) % PALETTE.len()]
}

fn nla_mask_short(mask: BoneMask) -> &'static str {
    match mask {
        BoneMask::FullBody => "Full",
        BoneMask::UpperBody => "Upper",
        BoneMask::LowerBody => "Lower",
        BoneMask::ArmsOnly => "Arms",
    }
}

fn nla_strip_color(mask: BoneMask) -> Color32 {
    match mask {
        BoneMask::FullBody => Color32::from_rgb(72, 166, 224),
        BoneMask::UpperBody => Color32::from_rgb(184, 126, 240),
        BoneMask::LowerBody => Color32::from_rgb(82, 198, 132),
        BoneMask::ArmsOnly => Color32::from_rgb(236, 148, 72),
    }
}

pub fn draw_dope_sheet(state: &mut StudioState, ui: &mut egui::Ui) {
    state.sequence.ensure_audio_tracks_and_ids();
    let total_frames = state.sequence.total_frames().max(1);
    if state.play_range.1 == 0 || state.play_range.1 > total_frames {
        state.play_range.1 = total_frames;
    }
    if state.play_range.0 > state.play_range.1 {
        state.play_range.0 = 0;
    }

    let mut seq_doc = SequencerDoc::from_sequence(&state.sequence);
    let mut seq_doc_dirty = false;

    // Keyboard shortcuts when not editing text
    if !ui.ctx().egui_wants_keyboard_input() && !state.is_playing_experience() {
        let (copy, paste, del, add_marker, key_sel, key_all, del_key) = ui.input(|i| {
            let i_pressed = i.key_pressed(Key::I);
            (
                i.modifiers.ctrl && i.key_pressed(Key::C),
                i.modifiers.ctrl && i.key_pressed(Key::V),
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                !i.modifiers.ctrl && !i.modifiers.alt && i.key_pressed(Key::M),
                i_pressed && !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.shift,
                i_pressed && i.modifiers.shift && !i.modifiers.ctrl && !i.modifiers.alt,
                i_pressed && i.modifiers.alt && !i.modifiers.ctrl && !i.modifiers.shift,
            )
        });

        if copy && !state.dope_sheet.selected_keys.is_empty() {
            state.dope_sheet.clipboard =
                copy_selected_keys(&state.sequence, &state.dope_sheet.selected_keys);
            state.status_message = format!(
                "Copied {} keyframes",
                state.dope_sheet.clipboard.entries.len()
            );
        }
        if paste && !state.dope_sheet.clipboard.entries.is_empty() {
            let cur_f = state.sequence.current_frame();
            let pasted =
                paste_keys_at_frame(&mut state.sequence, &state.dope_sheet.clipboard, cur_f);
            state.status_message = format!("Pasted {} keyframes at frame {cur_f}", pasted.len());
            state.dope_sheet.selected_keys = pasted;
            seq_doc = SequencerDoc::from_sequence(&state.sequence);
        }
        if del {
            let mut removed = 0usize;
            if !state.dope_sheet.selected_keys.is_empty() {
                removed +=
                    delete_selected_keys(&mut state.sequence, &state.dope_sheet.selected_keys);
                state.dope_sheet.selected_keys.clear();
                seq_doc = SequencerDoc::from_sequence(&state.sequence);
            }
            if !state.dope_sheet.selected_audio_clip_ids.is_empty() {
                let before = state.sequence.audio_clips.len();
                let sel_ids = state.dope_sheet.selected_audio_clip_ids.clone();
                state.begin_doc_edit("Delete Audio Clips");
                state.sequence.audio_clips.retain(|c| !sel_ids.contains(&c.id));
                if let Selection::AudioClip(id) = state.selection
                    && sel_ids.contains(&id)
                {
                    state.set_single_selection(Selection::WorldStage);
                }
                state.dope_sheet.selected_audio_clip_ids.clear();
                state.commit_doc_edit();
                removed += before.saturating_sub(state.sequence.audio_clips.len());
            }
            if !state.dope_sheet.selected_event_ids.is_empty() {
                let before = seq_doc.events.len();
                seq_doc
                    .events
                    .retain(|e| !state.dope_sheet.selected_event_ids.contains(&e.id));
                let n = before.saturating_sub(seq_doc.events.len());
                removed += n;
                if n > 0 {
                    seq_doc_dirty = true;
                }
                state.dope_sheet.selected_event_ids.clear();
            }
            if !state.dope_sheet.selected_cut_ids.is_empty() {
                let before = seq_doc.cuts.len();
                seq_doc
                    .cuts
                    .retain(|c| !state.dope_sheet.selected_cut_ids.contains(&c.id));
                let n = before.saturating_sub(seq_doc.cuts.len());
                removed += n;
                if n > 0 {
                    seq_doc_dirty = true;
                }
                state.dope_sheet.selected_cut_ids.clear();
            }
            if let Some((actor_idx, strip_id)) = state.dope_sheet.selected_nla_strip.take()
                && actor_idx < state.sequence.actors.len()
            {
                let before = state.sequence.actors[actor_idx].nla_strips.len();
                state.begin_doc_edit("Delete NLA Strip");
                state.sequence.actors[actor_idx]
                    .nla_strips
                    .retain(|s| s.id != strip_id);
                let after = state.sequence.actors[actor_idx].nla_strips.len();
                state.commit_doc_edit();
                removed += before.saturating_sub(after);
            }
            if removed > 0 {
                state.status_message = format!("Deleted {removed} timeline item(s)");
            }
        }
        if add_marker {
            state.add_marker_at_playhead();
        }
        if key_sel {
            key_selected_at_playhead(state);
            seq_doc = SequencerDoc::from_sequence(&state.sequence);
        } else if key_all {
            key_all_bones_at_playhead(state);
        } else if del_key {
            delete_key_at_playhead(state);
            seq_doc = SequencerDoc::from_sequence(&state.sequence);
        }
    }

    // 2-Tier Clean Header (Zero Clipping)
    // Tier 1: Sequence title, timeline transport, loop/speed/range, and right-aligned "Audio / View" popover
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let name_w = 108.0f32.min((ui.available_width() * 0.22).max(64.0));
        ui.allocate_ui_with_layout(
            Vec2::new(name_w, 22.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_max_width(name_w);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&state.sequence.name)
                            .strong()
                            .size(12.0)
                            .color(theme::TEXT_PRIMARY),
                    )
                    .truncate(),
                )
                .on_hover_text(&state.sequence.name);
            },
        );

        ui.separator();

        // Timeline transport controls
        if ui
            .small_button("|<")
            .on_hover_text("Jump playhead to playback range start")
            .clicked()
        {
            state.sequence.playing = false;
            state.sequence.current_time =
                frame_to_time(state.play_range.0, state.sequence.fps).min(state.sequence.duration);
        }
        if ui
            .small_button("<")
            .on_hover_text("Step back 1 frame")
            .clicked()
        {
            state.sequence.playing = false;
            state.sequence.step_frames(-1);
        }
        let is_playing = state.sequence.playing;
        let play_tip = if is_playing {
            "Pause Timeline (Space)"
        } else {
            "Play Timeline (Space)"
        };
        if theme::icon_button(ui, 22.0, is_playing, true, play_tip, |painter, rect, col| {
            if is_playing {
                theme::paint_stop(painter, rect, col);
            } else {
                theme::paint_play(painter, rect, col);
            }
        })
        .clicked()
        {
            state.sequence.playing = !state.sequence.playing;
        }
        if ui
            .small_button(">")
            .on_hover_text("Step forward 1 frame")
            .clicked()
        {
            state.sequence.playing = false;
            state.sequence.step_frames(1);
        }

        ui.separator();
        ui.checkbox(&mut state.sequence.looping, "Loop");
        ui.add(
            egui::DragValue::new(&mut state.sequence.time_scale)
                .range(0.1..=4.0)
                .speed(0.05)
                .suffix("x"),
        )
        .on_hover_text("Timeline playback speed multiplier");

        ui.separator();
        let mut r_start = state.play_range.0;
        let mut r_end = state.play_range.1;
        if ui
            .add(
                egui::DragValue::new(&mut r_start)
                    .range(0..=r_end)
                    .prefix("In "),
            )
            .on_hover_text("Playback range start frame")
            .changed()
        {
            state.play_range.0 = r_start.min(state.play_range.1);
        }
        if ui
            .add(
                egui::DragValue::new(&mut r_end)
                    .range(r_start..=total_frames)
                    .prefix("Out "),
            )
            .on_hover_text("Playback range end frame")
            .changed()
        {
            state.play_range.1 = r_end.clamp(state.play_range.0, total_frames);
        }

        // Right-aligned "Audio / View" popover (eliminates audio path clipping)
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.menu_button(
                egui::RichText::new("Audio / View")
                    .size(11.0)
                    .color(theme::TEXT_PRIMARY),
                |ui| {
                    ui.set_min_width(236.0);
                    ui.label(
                        egui::RichText::new("Track Display")
                            .strong()
                            .size(11.0)
                            .color(theme::TEXT_SECONDARY),
                    );
                    ui.checkbox(&mut state.dope_sheet.show_all_bones, "Show All Bones");
                    ui.separator();
                    ui.label(
                        egui::RichText::new("Audio Clips (WAV / OGG / MP3 / FLAC)")
                            .strong()
                            .size(11.0)
                            .color(theme::TEXT_SECONDARY),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut state.audio_path_input)
                            .desired_width(220.0)
                            .hint_text("path/to/audio.wav (.ogg / .mp3 / .flac)"),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if theme::styled_button(ui, "Add Clip", theme::ButtonRole::Primary)
                            .on_hover_text(
                                "Append audio file at current playhead without clearing existing tracks",
                            )
                            .clicked()
                        {
                            let p = PathBuf::from(state.audio_path_input.trim());
                            let name = p
                                .file_name()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_else(|| "Audio Clip".to_string());
                            let key = p.display().to_string();
                            let track_id = state.sequence.audio_tracks.first().map_or(1, |t| t.id);
                            let start_t = state.sequence.current_time.max(0.0);
                            if let Ok(wf) = AudioWaveform::load_wav(&p, 256) {
                                state.cached_waveforms.insert(key.clone(), wf);
                            }
                            state.begin_doc_edit("Add Audio Clip");
                            let clip = AudioTrackClip::new_custom(0, track_id, name.clone(), key, start_t);
                            let new_id = state.sequence.add_audio_clip(clip);
                            state.set_single_selection(Selection::AudioClip(new_id));
                            state.dope_sheet.selected_audio_clip_ids.clear();
                            state.dope_sheet.selected_audio_clip_ids.insert(new_id);
                            state.commit_doc_edit();
                            state.status_message = format!("Added audio clip '{name}' @ {start_t:.2}s");
                            ui.close();
                        }
                        if theme::styled_button(ui, "Demo Beat", theme::ButtonRole::Secondary)
                            .on_hover_text("Generate a 120 BPM demo WAV (.local/demo_beat.wav) on Music track")
                            .clicked()
                        {
                            let p = PathBuf::from(".local/demo_beat.wav");
                            let dur_s = state.sequence.duration.clamp(2.0, 15.0) as f32;
                            match generate_demo_wav(&p, dur_s)
                                .and_then(|()| AudioWaveform::load_wav(&p, 256))
                            {
                                Ok(wf) => {
                                    let key = p.display().to_string();
                                    state.audio_path_input = key.clone();
                                    state.cached_waveforms.insert(key.clone(), wf);
                                    let music_track = state
                                        .sequence
                                        .audio_tracks
                                        .iter()
                                        .find(|t| t.bus == AudioBus::Music)
                                        .or_else(|| state.sequence.audio_tracks.first())
                                        .map_or(1, |t| t.id);
                                    state.begin_doc_edit("Add Demo Beat WAV");
                                    let clip = AudioTrackClip::new_custom(
                                        0,
                                        music_track,
                                        "demo_beat.wav",
                                        key,
                                        state.sequence.current_time.max(0.0),
                                    );
                                    let new_id = state.sequence.add_audio_clip(clip);
                                    state.set_single_selection(Selection::AudioClip(new_id));
                                    state.commit_doc_edit();
                                    state.status_message =
                                        "Demo Beat WAV generated and added to Music track".to_string();
                                }
                                Err(e) => state.status_message = format!("WAV error: {e}"),
                            }
                            ui.close();
                        }
                    });
                    ui.add_space(4.0);
                    if ui
                        .button("Open Audio & MC Sound Browser")
                        .clicked()
                    {
                        state.open_audio_browser_for(AudioBrowserTab::MinecraftSounds, None);
                        ui.close();
                    }
                },
            );
        });
    });

    // Tier 2: Keyframe & Marker/Event authoring strip
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        if ui
            .small_button("Key")
            .on_hover_text("Insert keyframe at playhead for the selected track (I)")
            .clicked()
        {
            key_selected_at_playhead(state);
            seq_doc = SequencerDoc::from_sequence(&state.sequence);
        }
        if ui
            .small_button("KeyAll")
            .on_hover_text("Key Root + all bone rotations + limb bends of active actor (Shift+I)")
            .clicked()
        {
            key_all_bones_at_playhead(state);
        }
        if ui
            .small_button("Del")
            .on_hover_text("Delete keyframe at current frame for the selected track (Alt+I)")
            .clicked()
        {
            delete_key_at_playhead(state);
            seq_doc = SequencerDoc::from_sequence(&state.sequence);
        }
        ui.separator();
        if ui
            .selectable_label(state.dope_sheet.add_event_open, "+ Event")
            .on_hover_text("Insert a typed Sequencer event (Logic, Subtitle, SFX, Var, Pose, Fade)")
            .clicked()
        {
            state.dope_sheet.add_event_open = !state.dope_sheet.add_event_open;
        }
        if ui
            .small_button("+ Marker")
            .on_hover_text(
                "Add a named marker at the current frame (M); double-click marker flag to rename",
            )
            .clicked()
        {
            state.add_marker_at_playhead();
        }
        ui.separator();
        if ui
            .small_button("+ Audio File")
            .on_hover_text("Import a custom .wav / .ogg / .mp3 / .flac clip at the playhead")
            .clicked()
        {
            let track_id = state.sequence.audio_tracks.first().map(|t| t.id);
            state
                .pending_commands
                .push(StudioCommand::BrowseAudioFileForClip {
                    clip_id: None,
                    track_id,
                    start_time: state.sequence.current_time.max(0.0),
                });
        }
        if ui
            .small_button("+ MC Sound")
            .on_hover_text("Browse & insert legal sounds from your local Minecraft installation")
            .clicked()
        {
            let track_id = state.sequence.audio_tracks.first().map_or(1, |t| t.id);
            state.open_audio_browser_for(
                AudioBrowserTab::MinecraftSounds,
                Some(AudioPickerTarget::InsertOnTrack {
                    track_id,
                    start_time: state.sequence.current_time.max(0.0),
                }),
            );
        }
        if ui
            .small_button("+ Track")
            .on_hover_text("Add a new audio track lane")
            .clicked()
        {
            state.begin_doc_edit("Add Audio Track");
            let n = state.sequence.audio_tracks.len() + 1;
            let new_tid = state.sequence.add_audio_track(format!("Audio {n}"), AudioBus::Sfx);
            state.set_single_selection(Selection::AudioTrack(new_tid));
            state.commit_doc_edit();
            state.status_message = format!("Added audio track 'Audio {n}'");
        }
        ui.separator();
        ui.menu_button(
            egui::RichText::new("+ Add Clip")
                .size(11.0)
                .color(theme::CYAN),
            |ui| {
                ui.set_min_width(190.0);
                let target_actor = match state.selection {
                    Selection::ActorBone { actor, .. } | Selection::IkTarget { actor, .. }
                        if actor < state.sequence.actors.len() =>
                    {
                        actor
                    }
                    _ => state
                        .dope_sheet
                        .selected_nla_strip
                        .map(|(a, _)| a)
                        .filter(|&a| a < state.sequence.actors.len())
                        .unwrap_or(0),
                };
                if let Some(rig) = state.sequence.actors.get(target_actor) {
                    ui.label(
                        egui::RichText::new(format!("Add NLA Clip to {}", rig.name))
                            .strong()
                            .size(10.5)
                            .color(theme::TEXT_SECONDARY),
                    );
                    ui.separator();
                    let clips_list: Vec<(String, String, f32, bool)> = state
                        .clip_library
                        .clips
                        .iter()
                        .map(|c| (c.id.clone(), c.name.clone(), c.duration_s, c.looping))
                        .collect();
                    let mut chosen: Option<(String, String, f32, bool)> = None;
                    egui::ScrollArea::vertical()
                        .max_height(240.0)
                        .show(ui, |ui| {
                            for entry in &clips_list {
                                if ui
                                    .button(format!("{} ({:.2}s)", entry.1, entry.2))
                                    .clicked()
                                {
                                    chosen = Some(entry.clone());
                                    ui.close();
                                }
                            }
                        });
                    if let Some((clip_id, clip_name, clip_dur, clip_loop)) = chosen {
                        let start_s = (state.sequence.current_time as f32).max(0.0);
                        state.begin_doc_edit("Add NLA Clip Strip");
                        let strip = NlaStrip {
                            id: 0,
                            clip_id,
                            start_s,
                            duration_s: clip_dur.max(0.1),
                            trim_in_s: 0.0,
                            speed: 1.0,
                            repeat: clip_loop,
                            blend_in_s: 0.12_f32.min(clip_dur * 0.25),
                            blend_out_s: 0.12_f32.min(clip_dur * 0.25),
                            weight: 1.0,
                            mask: BoneMask::FullBody,
                            muted: false,
                        };
                        let sid = state.sequence.actors[target_actor].add_nla_strip(strip);
                        state.dope_sheet.selected_nla_strip = Some((target_actor, sid));
                        state.commit_doc_edit();
                        state.status_message = format!("Added NLA strip '{clip_name}' @ {start_s:.2}s");
                    }
                } else {
                    ui.label("No actors in scene");
                }
            },
        );

        let sel_total = state.dope_sheet.selected_keys.len()
            + state.dope_sheet.selected_event_ids.len()
            + state.dope_sheet.selected_cut_ids.len()
            + state.dope_sheet.selected_audio_clip_ids.len();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(format!(
                    "f{}/{} ({:.2}s)",
                    state.sequence.current_frame(),
                    total_frames,
                    state.sequence.current_time
                ))
                .monospace()
                .size(10.5)
                .color(theme::TEXT_MUTED),
            );
            if sel_total > 0 {
                theme::status_pill(ui, &format!("{sel_total} sel"), theme::PillTone::Success);
            }
        });
    });

    // Inline "+ Event" creator bar
    if state.dope_sheet.add_event_open {
        const EVENT_KINDS: [&str; 6] = [
            "Logic Event",
            "Subtitle",
            "Play SFX",
            "Set Var",
            "Actor Pose",
            "Fade",
        ];
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                theme::ACCENT_GREEN_BRIGHT,
                format!("New Event @ f{}:", state.sequence.current_frame()),
            );
            egui::ComboBox::from_id_salt("dope_add_event_kind")
                .selected_text(EVENT_KINDS[state.dope_sheet.add_event_kind.min(5)])
                .width(96.0)
                .show_ui(ui, |ui| {
                    for (idx, label) in EVENT_KINDS.iter().enumerate() {
                        ui.selectable_value(&mut state.dope_sheet.add_event_kind, idx, *label);
                    }
                });
            match state.dope_sheet.add_event_kind {
                0 => {
                    ui.add(
                        egui::TextEdit::singleline(&mut state.dope_sheet.add_event_primary)
                            .desired_width(120.0)
                            .hint_text("event_name"),
                    );
                }
                1 => {
                    ui.add(
                        egui::TextEdit::singleline(&mut state.dope_sheet.add_event_primary)
                            .desired_width(82.0)
                            .hint_text("Speaker"),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut state.dope_sheet.add_event_secondary)
                            .desired_width(150.0)
                            .hint_text("Subtitle text..."),
                    );
                    ui.add(
                        egui::DragValue::new(&mut state.dope_sheet.add_event_number)
                            .range(0.2..=20.0)
                            .speed(0.1)
                            .suffix("s"),
                    );
                }
                2 => {
                    ui.add(
                        egui::TextEdit::singleline(&mut state.dope_sheet.add_event_primary)
                            .desired_width(120.0)
                            .hint_text("sound_id"),
                    );
                    ui.add(
                        egui::DragValue::new(&mut state.dope_sheet.add_event_number)
                            .range(0.0..=1.0)
                            .speed(0.05)
                            .prefix("Vol "),
                    );
                }
                3 => {
                    ui.add(
                        egui::TextEdit::singleline(&mut state.dope_sheet.add_event_primary)
                            .desired_width(90.0)
                            .hint_text("var_name"),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut state.dope_sheet.add_event_secondary)
                            .desired_width(90.0)
                            .hint_text("JSON value"),
                    );
                }
                4 => {
                    ui.add(
                        egui::TextEdit::singleline(&mut state.dope_sheet.add_event_primary)
                            .desired_width(95.0)
                            .hint_text("Actor name"),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut state.dope_sheet.add_event_secondary)
                            .desired_width(95.0)
                            .hint_text("Pose name"),
                    );
                }
                _ => {
                    ui.add(
                        egui::DragValue::new(&mut state.dope_sheet.add_event_number)
                            .range(0.0..=1.0)
                            .speed(0.05)
                            .prefix("Black "),
                    );
                }
            }
            ui.add(
                egui::TextEdit::singleline(&mut state.dope_sheet.add_event_label)
                    .desired_width(96.0)
                    .hint_text("Label (opt)"),
            );
            if ui.small_button("Insert").clicked() {
                let p = state.dope_sheet.add_event_primary.trim().to_string();
                let s = state.dope_sheet.add_event_secondary.trim().to_string();
                let n = state.dope_sheet.add_event_number;
                let kind = match state.dope_sheet.add_event_kind {
                    0 => SequencerEventKind::FireLogicEvent {
                        name: if p.is_empty() {
                            "seq_cue".to_string()
                        } else {
                            p
                        },
                    },
                    1 => SequencerEventKind::Subtitle {
                        speaker: if p.is_empty() {
                            "Narrator".to_string()
                        } else {
                            p
                        },
                        text: if s.is_empty() {
                            "Subtitle line".to_string()
                        } else {
                            s
                        },
                        seconds: n.clamp(0.2, 30.0),
                    },
                    2 => SequencerEventKind::PlaySfx {
                        sound: if p.is_empty() {
                            "minecraft:ui.button.click".to_string()
                        } else {
                            p
                        },
                        volume: n.clamp(0.0, 1.0),
                    },
                    3 => {
                        let parsed = serde_json::from_str(&s);
                        let value = parsed.unwrap_or(serde_json::Value::String(s));
                        SequencerEventKind::SetVar {
                            name: if p.is_empty() {
                                "flag".to_string()
                            } else {
                                p
                            },
                            value,
                        }
                    }
                    4 => SequencerEventKind::PlayActorPose {
                        actor: if p.is_empty() {
                            state
                                .sequence
                                .actors
                                .first()
                                .map(|a| a.name.clone())
                                .unwrap_or_else(|| "Actor".to_string())
                        } else {
                            p
                        },
                        pose: if s.is_empty() { "Wave".to_string() } else { s },
                    },
                    _ => SequencerEventKind::Fade {
                        to_black: n.clamp(0.0, 1.0),
                        seconds: 0.6,
                    },
                };
                let label = state.dope_sheet.add_event_label.trim().to_string();
                let id = seq_doc.add_event(state.sequence.current_time, kind, label);
                seq_doc_dirty = true;
                state.dope_sheet.selected_event_ids.clear();
                state.dope_sheet.selected_event_ids.insert(id);
                state.dope_sheet.add_event_open = false;
                state.status_message = format!(
                    "Inserted sequencer event #{id} @ frame {}",
                    state.sequence.current_frame()
                );
            }
            if ui.small_button("Close").clicked() {
                state.dope_sheet.add_event_open = false;
            }
        });
    }

    // Inline marker rename bar
    if let Some(marker_id) = state.dope_sheet.renaming_marker_id {
        ui.horizontal(|ui| {
            ui.colored_label(theme::ACCENT_GREEN_BRIGHT, "Rename Marker:");
            let resp = ui.add(
                egui::TextEdit::singleline(&mut state.dope_sheet.rename_marker_buf)
                    .desired_width(180.0),
            );
            resp.request_focus();
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            let esc = ui.input(|i| i.key_pressed(Key::Escape));
            if ui.small_button("Save").clicked() || enter {
                let new_name = state.dope_sheet.rename_marker_buf.trim().to_string();
                if !new_name.is_empty()
                    && let Some(m) = state.markers.iter_mut().find(|m| m.id == marker_id)
                {
                    m.name = new_name;
                    state.sync_extensions_to_sequence();
                }
                state.dope_sheet.renaming_marker_id = None;
            }
            if ui.small_button("Cancel").clicked() || esc {
                state.dope_sheet.renaming_marker_id = None;
            }
            if ui.small_button("Delete").clicked() {
                state.markers.retain(|m| m.id != marker_id);
                state.sync_extensions_to_sequence();
                state.dope_sheet.renaming_marker_id = None;
            }
        });
    }

    // Inline NLA Clip Strip Inspector Bar (when an NLA strip is selected)
    if let Some((nla_actor, nla_strip_id)) = state.dope_sheet.selected_nla_strip
        && nla_actor < state.sequence.actors.len()
        && state.sequence.actors[nla_actor]
            .nla_strips
            .iter()
            .any(|s| s.id == nla_strip_id)
    {
        let clip_choices: Vec<(String, String)> = state
            .clip_library
            .clips
            .iter()
            .map(|c| (c.id.clone(), c.name.clone()))
            .collect();
        let seq_dur = state.sequence.duration as f32;
        let mut delete_strip = false;
        let mut open_in_clip_studio: Option<String> = None;

        egui::Frame::new()
            .fill(Color32::from_rgb(26, 31, 40))
            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
            .corner_radius(egui::CornerRadius::same(3))
            .inner_margin(egui::Margin::symmetric(6, 3))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 3.0);
                    let rig = &mut state.sequence.actors[nla_actor];
                    let Some(strip) = rig.nla_strips.iter_mut().find(|s| s.id == nla_strip_id) else {
                        return;
                    };
                    let clip_label = clip_choices
                        .iter()
                        .find(|(id, _)| id.eq_ignore_ascii_case(&strip.clip_id))
                        .map(|(_, n)| n.as_str())
                        .unwrap_or(strip.clip_id.as_str());

                    ui.label(
                        egui::RichText::new("NLA:")
                            .strong()
                            .size(10.5)
                            .color(theme::CYAN),
                    );
                    egui::ComboBox::from_id_salt(("nla_strip_clip_combo", nla_actor, nla_strip_id))
                        .width(106.0)
                        .selected_text(clip_label)
                        .show_ui(ui, |ui| {
                            for (cid, cname) in &clip_choices {
                                ui.selectable_value(&mut strip.clip_id, cid.clone(), cname);
                            }
                        });

                    ui.add(
                        egui::DragValue::new(&mut strip.start_s)
                            .range(0.0..=seq_dur.max(10.0))
                            .speed(0.05)
                            .prefix("Start ")
                            .suffix("s"),
                    );
                    ui.add(
                        egui::DragValue::new(&mut strip.duration_s)
                            .range(0.05..=60.0)
                            .speed(0.05)
                            .prefix("Dur ")
                            .suffix("s"),
                    );
                    ui.add(
                        egui::DragValue::new(&mut strip.speed)
                            .range(0.1..=4.0)
                            .speed(0.05)
                            .prefix("Spd ")
                            .suffix("x"),
                    );
                    ui.add(
                        egui::DragValue::new(&mut strip.blend_in_s)
                            .range(0.0..=5.0)
                            .speed(0.02)
                            .prefix("In ")
                            .suffix("s"),
                    );
                    ui.add(
                        egui::DragValue::new(&mut strip.blend_out_s)
                            .range(0.0..=5.0)
                            .speed(0.02)
                            .prefix("Out ")
                            .suffix("s"),
                    );
                    egui::ComboBox::from_id_salt(("nla_strip_mask_combo", nla_actor, nla_strip_id))
                        .width(78.0)
                        .selected_text(strip.mask.label())
                        .show_ui(ui, |ui| {
                            for mask in BoneMask::ALL {
                                ui.selectable_value(&mut strip.mask, mask, mask.label());
                            }
                        });
                    ui.checkbox(&mut strip.repeat, "Repeat");
                    ui.checkbox(&mut strip.muted, "Mute");
                    let edit_clip_id = strip.clip_id.clone();

                    ui.separator();
                    ui.checkbox(&mut rig.override_additive, "Override Additive")
                        .on_hover_text(
                            "Layer scene keyframes additively on top of NLA strips (unchecked = keyframes replace NLA)",
                        );

                    if ui
                        .small_button("Edit Clip")
                        .on_hover_text("Jump straight to Clip Studio editing this base clip")
                        .clicked()
                    {
                        open_in_clip_studio = Some(edit_clip_id);
                    }
                    if ui.small_button("Delete").clicked() {
                        delete_strip = true;
                    }
                });
            });

        if delete_strip {
            state.begin_doc_edit("Delete NLA Strip");
            state.sequence.actors[nla_actor]
                .nla_strips
                .retain(|s| s.id != nla_strip_id);
            state.dope_sheet.selected_nla_strip = None;
            state.commit_doc_edit();
        } else if let Some(cid) = open_in_clip_studio {
            state.set_workspace(Workspace::Animate);
            state.anim_stage.open_clip_in_studio(&cid);
            state.status_message = format!("Editing clip '{cid}' in Clip Studio");
        }
    }

    ui.separator();

    // Build visible rows grouped by collapsible sections
    let fps = state.sequence.fps.max(1.0);
    let mut rows: Vec<DopeRow> = Vec::new();

    // 1. Cameras & Cuts group
    let cam_collapsed = state
        .dope_sheet
        .collapsed_groups
        .contains(&DopeGroup::CamerasAndCuts);
    rows.push(DopeRow::GroupHeader {
        group: DopeGroup::CamerasAndCuts,
        collapsed: cam_collapsed,
        badge: format!("{} cams | {} cuts", seq_doc.cameras.len(), seq_doc.cuts.len()),
    });
    if !cam_collapsed {
        rows.push(DopeRow::Camera {
            frames: camera_key_frames(&state.sequence),
        });
        rows.push(DopeRow::CameraCuts);
    }

    // 2. Audio Multi-Track Group (placed immediately below Cameras & Cuts so waveforms are visible without scrolling)
    let audio_collapsed = state
        .dope_sheet
        .collapsed_groups
        .contains(&DopeGroup::Audio);
    rows.push(DopeRow::GroupHeader {
        group: DopeGroup::Audio,
        collapsed: audio_collapsed,
        badge: format!(
            "{} tracks · {} clips",
            state.sequence.audio_tracks.len(),
            state.sequence.audio_clips.len()
        ),
    });
    if !audio_collapsed {
        for track in &state.sequence.audio_tracks {
            rows.push(DopeRow::AudioTrackLane { track_id: track.id });
        }
    }

    // 3. Events & Subtitles group
    let evt_collapsed = state
        .dope_sheet
        .collapsed_groups
        .contains(&DopeGroup::EventsAndSubtitles);
    rows.push(DopeRow::GroupHeader {
        group: DopeGroup::EventsAndSubtitles,
        collapsed: evt_collapsed,
        badge: format!("{} events", seq_doc.events.len()),
    });
    if !evt_collapsed {
        rows.push(DopeRow::EventsLane);
    }

    // 3. Environment group
    let env_collapsed = state
        .dope_sheet
        .collapsed_groups
        .contains(&DopeGroup::Environment);
    let env_key_total: usize = EnvChannelId::ALL
        .iter()
        .map(|id| seq_doc.env.channel(*id).keys.len())
        .sum();
    rows.push(DopeRow::GroupHeader {
        group: DopeGroup::Environment,
        collapsed: env_collapsed,
        badge: format!("{env_key_total} keys"),
    });
    if !env_collapsed {
        for ch_id in EnvChannelId::ALL {
            rows.push(DopeRow::EnvCurve {
                channel: ch_id,
                frames: channel_key_frames(seq_doc.env.channel(ch_id), fps),
            });
        }
    }

    // 4. Actors group
    let actors_collapsed = state
        .dope_sheet
        .collapsed_groups
        .contains(&DopeGroup::Actors);
    rows.push(DopeRow::GroupHeader {
        group: DopeGroup::Actors,
        collapsed: actors_collapsed,
        badge: format!("{} actors", state.sequence.actors.len()),
    });
    if !actors_collapsed {
        for (actor_idx, rig) in state.sequence.actors.iter().enumerate() {
            let collapsed = state.dope_sheet.collapsed_actors.contains(&actor_idx);
            let root_frames = vec3_key_frames(&rig.root_position, fps);
            let mut summary: BTreeSet<u32> = root_frames.iter().copied().collect();
            for bone in BoneId::ALL {
                if let Some(tr) = rig.bone_rotations_deg.get(&bone) {
                    summary.extend(vec3_key_frames(tr, fps));
                }
                if let Some(ch) = rig.limb_bends_deg.get(&bone) {
                    summary.extend(channel_key_frames(ch, fps));
                }
                if let Some(tr) = rig.ik_targets.get(&bone) {
                    summary.extend(vec3_key_frames(tr, fps));
                }
            }
            rows.push(DopeRow::ActorHeader {
                actor: actor_idx,
                name: rig.name.clone(),
                collapsed,
                summary_frames: summary.into_iter().collect(),
            });

            if !collapsed {
                let nla_collapsed = state.dope_sheet.collapsed_nla_actors.contains(&actor_idx);
                rows.push(DopeRow::ActorNlaClips {
                    actor: actor_idx,
                    collapsed: nla_collapsed,
                });
                rows.push(DopeRow::ActorRootPos {
                    actor: actor_idx,
                    frames: root_frames,
                });
                for bone in BoneId::ALL {
                    let frames = rig
                        .bone_rotations_deg
                        .get(&bone)
                        .map(|tr| vec3_key_frames(tr, fps))
                        .unwrap_or_default();
                    if state.dope_sheet.show_all_bones || !frames.is_empty() {
                        rows.push(DopeRow::ActorBoneRot {
                            actor: actor_idx,
                            bone,
                            frames,
                        });
                    }
                    if bone.is_limb() {
                        let bend_frames = rig
                            .limb_bends_deg
                            .get(&bone)
                            .map(|ch| channel_key_frames(ch, fps))
                            .unwrap_or_default();
                        if state.dope_sheet.show_all_bones || !bend_frames.is_empty() {
                            rows.push(DopeRow::LimbBend {
                                actor: actor_idx,
                                bone,
                                frames: bend_frames,
                            });
                        }
                        let ik_frames = rig
                            .ik_targets
                            .get(&bone)
                            .map(|tr| vec3_key_frames(tr, fps))
                            .unwrap_or_default();
                        if state.dope_sheet.show_all_bones
                            || rig.is_ik_enabled(bone)
                            || !ik_frames.is_empty()
                        {
                            rows.push(DopeRow::IkTarget {
                                actor: actor_idx,
                                bone,
                                frames: ik_frames,
                            });
                        }
                    }
                }
            }
        }
    }

    let label_w = 176.0f32;
    let ruler_h = 26.0f32;
    let row_h = 22.0f32;
    let avail_w = ui.available_width().max(300.0);
    let track_w = (avail_w - label_w - 22.0).max(80.0);
    let px_per_frame = track_w / total_frames as f32;
    let dur = state.sequence.duration.max(0.001);

    // 1. Frame Ruler + Markers + Event flags
    let (ruler_rect, ruler_resp) =
        ui.allocate_exact_size(Vec2::new(avail_w, ruler_h), Sense::click_and_drag());
    let track_left = ruler_rect.left() + label_w;
    let frame_to_x = |frame: u32| track_left + (frame as f32 / total_frames as f32) * track_w;
    let time_to_x = |time: f64| track_left + ((time / dur).clamp(0.0, 1.0) as f32) * track_w;
    let x_to_frame = |x: f32| -> u32 {
        (((x - track_left) / track_w).clamp(0.0, 1.0) * total_frames as f32).round() as u32
    };

    let rp = ui.painter();
    rp.rect_filled(ruler_rect, 3.0, Color32::from_rgb(24, 27, 32));
    rp.line_segment(
        [
            Pos2::new(track_left, ruler_rect.top()),
            Pos2::new(track_left, ruler_rect.bottom()),
        ],
        Stroke::new(1.0, theme::BORDER_SUBTLE),
    );
    rp.text(
        Pos2::new(ruler_rect.left() + 8.0, ruler_rect.center().y),
        Align2::LEFT_CENTER,
        format!("Frame {} / {}", state.sequence.current_frame(), total_frames),
        FontId::monospace(10.5),
        theme::TEXT_SECONDARY,
    );

    // Playback range shading on ruler
    let range_x0 = frame_to_x(state.play_range.0);
    let range_x1 = frame_to_x(state.play_range.1);
    if range_x0 > track_left {
        rp.rect_filled(
            Rect::from_min_max(
                Pos2::new(track_left, ruler_rect.top()),
                Pos2::new(range_x0, ruler_rect.bottom()),
            ),
            0.0,
            theme::RANGE_OUTSIDE_SHADE,
        );
    }
    if range_x1 < track_left + track_w {
        rp.rect_filled(
            Rect::from_min_max(
                Pos2::new(range_x1, ruler_rect.top()),
                Pos2::new(track_left + track_w, ruler_rect.bottom()),
            ),
            0.0,
            theme::RANGE_OUTSIDE_SHADE,
        );
    }

    let major_step: u32 = if px_per_frame >= 6.0 {
        10
    } else if px_per_frame >= 2.2 {
        30
    } else if px_per_frame >= 1.0 {
        60
    } else {
        120
    };
    let minor_step = (major_step / 2).max(1);
    let mut f = 0u32;
    while f <= total_frames {
        let x = frame_to_x(f);
        let is_major = f.is_multiple_of(major_step);
        let tick_h = if is_major { 9.0 } else { 5.0 };
        rp.line_segment(
            [
                Pos2::new(x, ruler_rect.bottom() - tick_h),
                Pos2::new(x, ruler_rect.bottom()),
            ],
            Stroke::new(
                1.0,
                if is_major {
                    theme::BORDER_STRONG
                } else {
                    theme::BORDER_SUBTLE
                },
            ),
        );
        if is_major {
            let near_right = x + 26.0 > ruler_rect.right();
            let (tx, align) = if near_right {
                (x - 3.0, Align2::RIGHT_TOP)
            } else {
                (x + 2.0, Align2::LEFT_TOP)
            };
            rp.text(
                Pos2::new(tx, ruler_rect.top() + 2.0),
                align,
                format!("{f}"),
                FontId::monospace(9.5),
                theme::TEXT_MUTED,
            );
        }
        f = f.saturating_add(minor_step);
    }

    rp.line_segment(
        [
            Pos2::new(range_x0, ruler_rect.top()),
            Pos2::new(range_x0, ruler_rect.bottom()),
        ],
        Stroke::new(2.0, theme::RANGE_BRACKET_ORANGE),
    );
    rp.line_segment(
        [
            Pos2::new(range_x1, ruler_rect.top()),
            Pos2::new(range_x1, ruler_rect.bottom()),
        ],
        Stroke::new(2.0, theme::RANGE_BRACKET_ORANGE),
    );

    // Event indicator flags along the top edge of the ruler
    for ev in &seq_doc.events {
        let ex = time_to_x(ev.time);
        let col = event_color(&ev.kind);
        let flag = vec![
            Pos2::new(ex, ruler_rect.top() + 2.0),
            Pos2::new(ex + 6.0, ruler_rect.top() + 6.0),
            Pos2::new(ex, ruler_rect.top() + 10.0),
        ];
        rp.add(egui::Shape::convex_polygon(
            flag,
            col,
            Stroke::new(0.8, Color32::BLACK),
        ));
    }

    // Named markers on ruler
    let mut marker_to_rename: Option<(u64, String)> = None;
    let mut marker_to_delete: Option<u64> = None;
    for marker in &state.markers {
        let mx = frame_to_x(marker.frame.min(total_frames));
        let flag = vec![
            Pos2::new(mx, ruler_rect.bottom() - 2.0),
            Pos2::new(mx - 5.0, ruler_rect.bottom() - 10.0),
            Pos2::new(mx + 5.0, ruler_rect.bottom() - 10.0),
        ];
        rp.add(egui::Shape::convex_polygon(
            flag,
            theme::ACCENT_GREEN,
            Stroke::new(1.0, Color32::BLACK),
        ));
        rp.text(
            Pos2::new(mx + 6.0, ruler_rect.bottom() - 9.0),
            Align2::LEFT_CENTER,
            &marker.name,
            FontId::proportional(10.0),
            theme::ACCENT_GREEN_BRIGHT,
        );

        let hit_rect = Rect::from_min_max(
            Pos2::new(mx - 6.0, ruler_rect.top()),
            Pos2::new(mx + 54.0, ruler_rect.bottom()),
        );
        if let Some(pos) = ruler_resp.interact_pointer_pos()
            && hit_rect.contains(pos)
        {
            if ruler_resp.double_clicked() {
                marker_to_rename = Some((marker.id, marker.name.clone()));
            } else if ruler_resp.clicked_by(egui::PointerButton::Secondary) {
                marker_to_delete = Some(marker.id);
            }
        }
    }
    if let Some((id, name)) = marker_to_rename {
        state.dope_sheet.renaming_marker_id = Some(id);
        state.dope_sheet.rename_marker_buf = name;
    } else if let Some(id) = marker_to_delete {
        state.markers.retain(|m| m.id != id);
        state.sync_extensions_to_sequence();
        state.status_message = "Marker deleted".to_string();
    } else if (ruler_resp.clicked_by(egui::PointerButton::Primary)
        || ruler_resp.dragged_by(egui::PointerButton::Primary))
        && let Some(pos) = ruler_resp.interact_pointer_pos()
        && pos.x >= track_left
    {
        let target_f = x_to_frame(pos.x);
        state.sequence.current_time = frame_to_time(target_f, fps).min(state.sequence.duration);
        state.sequence.playing = false;
    }

    // Playhead cap on ruler
    let play_x = time_to_x(state.sequence.current_time);
    let cap = vec![
        Pos2::new(play_x - 5.5, ruler_rect.top() + 1.0),
        Pos2::new(play_x + 5.5, ruler_rect.top() + 1.0),
        Pos2::new(play_x, ruler_rect.bottom() - 1.0),
    ];
    rp.add(egui::Shape::convex_polygon(
        cap,
        theme::DANGER_RED,
        Stroke::new(1.0, Color32::BLACK),
    ));

    // 2. Scrollable Dope Sheet Rows
    let row_height_of = |row: &DopeRow| -> f32 {
        match row {
            DopeRow::AudioTrackLane { .. } => 34.0,
            DopeRow::ActorNlaClips { collapsed: false, .. } => 26.0,
            _ => row_h,
        }
    };
    let total_h: f32 = rows.iter().map(row_height_of).sum::<f32>().max(80.0) + 10.0;

    egui::ScrollArea::vertical()
        .id_salt("dope_sheet_rows_scroll")
        .show(ui, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(Vec2::new(avail_w, total_h), Sense::click_and_drag());
            let row_track_left = rect.left() + label_w;
            let row_frame_to_x =
                |frame: u32| row_track_left + (frame as f32 / total_frames as f32) * track_w;
            let row_time_to_x =
                |time: f64| row_track_left + ((time / dur).clamp(0.0, 1.0) as f32) * track_w;

            let mut key_hits: Vec<(DopeKeyRef, Pos2, Color32)> = Vec::new();
            let mut cut_hits: Vec<(u32, Rect)> = Vec::new();
            let mut event_hits: Vec<(u32, Pos2)> = Vec::new();
            let mut audio_clip_hits: Vec<(u64, Rect, Rect, Rect)> = Vec::new(); // (clip_id, body, left_edge, right_edge)
            let mut nla_strip_hits: Vec<(usize, u64, String, Rect)> = Vec::new();
            let mut audio_lane_rects: Vec<(u64, Rect)> = Vec::new();
            let mut audio_mute_toggle: Option<u64> = None;
            let mut audio_solo_toggle: Option<u64> = None;
            let mut audio_select_track: Option<u64> = None;
            let mut events_lane_rect: Option<Rect> = None;
            let mut toggle_actor: Option<usize> = None;
            let mut toggle_nla_actor: Option<usize> = None;
            let mut toggle_group: Option<DopeGroup> = None;

            let seq_drag_dx = if state.dope_sheet.drag_seq_start_x.is_some() {
                state.dope_sheet.drag_seq_delta_frames as f32 * px_per_frame
            } else {
                0.0
            };

            let painter = ui.painter();
            painter.rect_filled(rect, 3.0, Color32::from_rgb(22, 24, 29));

            // Vertical grid lines
            let mut gf = 0u32;
            while gf <= total_frames {
                let gx = row_frame_to_x(gf);
                painter.line_segment(
                    [Pos2::new(gx, rect.top()), Pos2::new(gx, rect.bottom())],
                    Stroke::new(1.0, Color32::from_rgb(31, 35, 42)),
                );
                gf = gf.saturating_add(major_step);
            }

            let mut y_cursor = rect.top() + 2.0;
            for (idx, row) in rows.iter().enumerate() {
                let h = row_height_of(row);
                let y0 = y_cursor;
                y_cursor += h;
                let cy = y0 + h * 0.5;
                let row_rect = Rect::from_min_size(
                    Pos2::new(rect.left(), y0),
                    Vec2::new(rect.width(), h - 1.0),
                );
                let label_rect =
                    Rect::from_min_size(Pos2::new(rect.left(), y0), Vec2::new(label_w, h));
                let track_rect = Rect::from_min_size(
                    Pos2::new(row_track_left, y0),
                    Vec2::new(track_w, h - 1.0),
                );

                let bg = match row {
                    DopeRow::GroupHeader { .. } => Color32::from_rgb(38, 43, 52),
                    DopeRow::ActorHeader { .. } => Color32::from_rgb(31, 35, 43),
                    _ if idx % 2 == 1 => Color32::from_rgb(25, 28, 34),
                    _ => Color32::TRANSPARENT,
                };
                if bg != Color32::TRANSPARENT {
                    painter.rect_filled(row_rect, 2.0, bg);
                }

                match row {
                    DopeRow::GroupHeader {
                        group,
                        collapsed,
                        badge,
                    } => {
                        let chevron_rect = Rect::from_center_size(
                            Pos2::new(rect.left() + 11.0, cy),
                            Vec2::splat(10.0),
                        );
                        if *collapsed {
                            theme::paint_chevron_right(painter, chevron_rect, group.accent());
                        } else {
                            theme::paint_chevron_down(painter, chevron_rect, group.accent());
                        }
                        painter.text(
                            Pos2::new(rect.left() + 20.0, cy),
                            Align2::LEFT_CENTER,
                            group.label(),
                            FontId::proportional(11.5),
                            group.accent(),
                        );
                        painter.text(
                            Pos2::new(row_track_left + 6.0, cy),
                            Align2::LEFT_CENTER,
                            badge,
                            FontId::monospace(9.5),
                            theme::TEXT_MUTED,
                        );
                        if response.clicked_by(egui::PointerButton::Primary)
                            && let Some(p) = response.interact_pointer_pos()
                            && label_rect.contains(p)
                        {
                            toggle_group = Some(*group);
                        }
                    }
                    DopeRow::Camera { frames } => {
                        let sel_row = state.selection == Selection::DirectorCamera
                            && state.dope_sheet.active_env_channel.is_none();
                        painter.text(
                            Pos2::new(rect.left() + 14.0, cy),
                            Align2::LEFT_CENTER,
                            "Director Camera",
                            FontId::proportional(11.0),
                            if sel_row {
                                theme::AMBER
                            } else {
                                theme::TEXT_PRIMARY
                            },
                        );
                        if response.clicked()
                            && let Some(p) = response.interact_pointer_pos()
                            && label_rect.contains(p)
                        {
                            state.dope_sheet.active_env_channel = None;
                            state.selection = Selection::DirectorCamera;
                        }
                        for &kf in frames {
                            key_hits.push((
                                DopeKeyRef {
                                    track: DopeTrackId::Camera,
                                    frame: kf,
                                },
                                Pos2::new(row_frame_to_x(kf), cy),
                                theme::AMBER,
                            ));
                        }
                    }
                    DopeRow::CameraCuts => {
                        painter.text(
                            Pos2::new(rect.left() + 14.0, cy),
                            Align2::LEFT_CENTER,
                            "Camera Cuts",
                            FontId::proportional(11.0),
                            theme::TEXT_SECONDARY,
                        );
                        for cut in &seq_doc.cuts {
                            let is_sel = state.dope_sheet.selected_cut_ids.contains(&cut.id);
                            let dx = if is_sel { seq_drag_dx } else { 0.0 };
                            let x0 = (row_time_to_x(cut.start) + dx)
                                .clamp(row_track_left, row_track_left + track_w);
                            let x1 = (row_time_to_x(cut.end) + dx)
                                .clamp(x0 + 6.0, row_track_left + track_w);
                            let bar = Rect::from_min_max(
                                Pos2::new(x0, y0 + 2.0),
                                Pos2::new(x1, y0 + h - 3.0),
                            );
                            let col = cut_color(cut.camera_id);
                            painter.rect_filled(bar, 3.0, col.gamma_multiply(0.55));
                            if cut.blend_s > 1e-4 {
                                let bw = ((f64::from(cut.blend_s) / dur) as f32 * track_w)
                                    .min(bar.width());
                                let blend_rect = Rect::from_min_max(
                                    bar.left_top(),
                                    Pos2::new(bar.left() + bw, bar.bottom()),
                                );
                                painter.rect_filled(
                                    blend_rect,
                                    2.0,
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 42),
                                );
                            }
                            painter.rect_stroke(
                                bar,
                                3.0,
                                Stroke::new(
                                    if is_sel { 1.6 } else { 1.0 },
                                    if is_sel { Color32::WHITE } else { col },
                                ),
                                egui::StrokeKind::Inside,
                            );
                            let cam_name = seq_doc
                                .camera(cut.camera_id)
                                .map(|c| c.name.as_str())
                                .unwrap_or("Cam");
                            let cut_label = if cut.blend_s > 1e-4 {
                                format!("{cam_name} ({:.1}s)", cut.blend_s)
                            } else {
                                cam_name.to_string()
                            };
                            if bar.width() > 26.0 {
                                painter.text(
                                    Pos2::new(bar.left() + 4.0, bar.center().y),
                                    Align2::LEFT_CENTER,
                                    cut_label,
                                    FontId::proportional(10.0),
                                    Color32::WHITE,
                                );
                            }
                            cut_hits.push((cut.id, bar));
                        }
                    }
                    DopeRow::EventsLane => {
                        events_lane_rect = Some(track_rect);
                        painter.text(
                            Pos2::new(rect.left() + 14.0, cy),
                            Align2::LEFT_CENTER,
                            "Events / Subtitles",
                            FontId::proportional(11.0),
                            theme::TEXT_SECONDARY,
                        );

                        // Sort events left-to-right by screen X so label collision avoidance is deterministic
                        let mut ordered_events: Vec<(f32, usize)> = seq_doc
                            .events
                            .iter()
                            .enumerate()
                            .map(|(i, ev)| {
                                let is_sel = state.dope_sheet.selected_event_ids.contains(&ev.id);
                                let dx = if is_sel { seq_drag_dx } else { 0.0 };
                                let ex = (row_time_to_x(ev.time) + dx)
                                    .clamp(row_track_left, row_track_left + track_w);
                                (ex, i)
                            })
                            .collect();
                        ordered_events.sort_by(|a, b| {
                            a.0.total_cmp(&b.0)
                                .then_with(|| seq_doc.events[a.1].id.cmp(&seq_doc.events[b.1].id))
                        });

                        // First pass: non-overlapping event labels tracked via `last_label_right_x`
                        let label_font = FontId::proportional(9.5);
                        let mut last_label_right_x = f32::NEG_INFINITY;
                        let lane_right = track_rect.right() - 2.0;
                        for &(ex, ev_idx) in &ordered_events {
                            let ev = &seq_doc.events[ev_idx];
                            let is_sel = state.dope_sheet.selected_event_ids.contains(&ev.id);
                            let col = event_color(&ev.kind);
                            let text_col = if is_sel { Color32::WHITE } else { col };
                            let label_text =
                                format!("[{}] {}", ev.kind.kind_tag(), ev.display_label());
                            let galley =
                                painter.layout_no_wrap(label_text, label_font.clone(), text_col);
                            let label_left_x = ex + 8.0;
                            if let Some(clip_right) = place_event_label(
                                label_left_x,
                                galley.size().x,
                                lane_right,
                                &mut last_label_right_x,
                            ) {
                                let clip = Rect::from_min_max(
                                    Pos2::new(label_left_x, y0),
                                    Pos2::new(clip_right, y0 + h),
                                );
                                painter.with_clip_rect(clip).galley(
                                    Pos2::new(label_left_x, cy - galley.size().y * 0.5),
                                    galley,
                                    text_col,
                                );
                            }
                        }

                        // Second pass: paint every event diamond on top so every event remains visible & clickable
                        for &(ex, ev_idx) in &ordered_events {
                            let ev = &seq_doc.events[ev_idx];
                            let is_sel = state.dope_sheet.selected_event_ids.contains(&ev.id);
                            let center = Pos2::new(ex, cy);
                            let col = event_color(&ev.kind);
                            let r = if is_sel { 6.0 } else { 5.0 };
                            let diamond = vec![
                                Pos2::new(center.x, center.y - r),
                                Pos2::new(center.x + r, center.y),
                                Pos2::new(center.x, center.y + r),
                                Pos2::new(center.x - r, center.y),
                            ];
                            painter.add(egui::Shape::convex_polygon(
                                diamond,
                                if is_sel {
                                    theme::ACCENT_GREEN_BRIGHT
                                } else {
                                    col
                                },
                                Stroke::new(
                                    if is_sel { 1.5 } else { 1.0 },
                                    if is_sel {
                                        Color32::WHITE
                                    } else {
                                        Color32::BLACK
                                    },
                                ),
                            ));
                            event_hits.push((ev.id, center));
                        }
                    }
                    DopeRow::EnvCurve { channel, frames } => {
                        let sel_row = state.dope_sheet.active_env_channel == Some(*channel);
                        let col = env_color(*channel);
                        painter.text(
                            Pos2::new(rect.left() + 14.0, cy),
                            Align2::LEFT_CENTER,
                            channel.label(),
                            FontId::proportional(11.0),
                            if sel_row { col } else { theme::TEXT_SECONDARY },
                        );
                        if response.clicked()
                            && let Some(p) = response.interact_pointer_pos()
                            && label_rect.contains(p)
                        {
                            state.dope_sheet.active_env_channel = Some(*channel);
                        }
                        for &kf in frames {
                            key_hits.push((
                                DopeKeyRef {
                                    track: DopeTrackId::Env(*channel),
                                    frame: kf,
                                },
                                Pos2::new(row_frame_to_x(kf), cy),
                                col,
                            ));
                        }
                    }
                    DopeRow::ActorHeader {
                        actor,
                        name,
                        collapsed,
                        summary_frames,
                    } => {
                        let chevron_rect = Rect::from_center_size(
                            Pos2::new(rect.left() + 17.0, cy),
                            Vec2::splat(9.5),
                        );
                        if *collapsed {
                            theme::paint_chevron_right(painter, chevron_rect, theme::TEXT_SECONDARY);
                        } else {
                            theme::paint_chevron_down(painter, chevron_rect, theme::TEXT_PRIMARY);
                        }
                        painter.text(
                            Pos2::new(rect.left() + 26.0, cy),
                            Align2::LEFT_CENTER,
                            name,
                            FontId::proportional(11.5),
                            theme::TEXT_PRIMARY,
                        );
                        if response.clicked_by(egui::PointerButton::Primary)
                            && let Some(p) = response.interact_pointer_pos()
                            && label_rect.contains(p)
                        {
                            toggle_actor = Some(*actor);
                        }
                        let summary_col = Color32::from_rgb(138, 152, 170);
                        for &kf in summary_frames {
                            let sx = row_frame_to_x(kf);
                            painter.circle_filled(Pos2::new(sx, cy), 2.8, summary_col);
                        }
                    }
                    DopeRow::ActorNlaClips { actor, collapsed } => {
                        let Some(rig) = state.sequence.actors.get(*actor) else {
                            continue;
                        };
                        let chevron_rect = Rect::from_center_size(
                            Pos2::new(rect.left() + 26.0, cy),
                            Vec2::splat(8.5),
                        );
                        if *collapsed {
                            theme::paint_chevron_right(painter, chevron_rect, theme::CYAN);
                        } else {
                            theme::paint_chevron_down(painter, chevron_rect, theme::CYAN);
                        }
                        let nla_title = if rig.nla_strips.is_empty() {
                            "NLA Clips".to_string()
                        } else {
                            format!("NLA Clips ({})", rig.nla_strips.len())
                        };
                        painter.text(
                            Pos2::new(rect.left() + 34.0, cy),
                            Align2::LEFT_CENTER,
                            nla_title,
                            FontId::proportional(10.5),
                            theme::CYAN,
                        );
                        if response.clicked_by(egui::PointerButton::Primary)
                            && let Some(p) = response.interact_pointer_pos()
                            && label_rect.contains(p)
                        {
                            toggle_nla_actor = Some(*actor);
                        }

                        if !*collapsed {
                            for strip in &rig.nla_strips {
                                let x0 = row_time_to_x(f64::from(strip.start_s))
                                    .clamp(row_track_left, row_track_left + track_w - 8.0);
                                let x1 = row_time_to_x(f64::from(strip.start_s + strip.duration_s))
                                    .clamp(x0 + 14.0, row_track_left + track_w);
                                let bar = Rect::from_min_max(
                                    Pos2::new(x0, y0 + 2.0),
                                    Pos2::new(x1, y0 + h - 3.0),
                                );
                                let is_sel =
                                    state.dope_sheet.selected_nla_strip == Some((*actor, strip.id));
                                let base_col = nla_strip_color(strip.mask);
                                let fill_alpha = if strip.muted { 42 } else if is_sel { 130 } else { 88 };
                                painter.rect_filled(
                                    bar,
                                    3.0,
                                    Color32::from_rgba_unmultiplied(
                                        base_col.r(),
                                        base_col.g(),
                                        base_col.b(),
                                        fill_alpha,
                                    ),
                                );

                                // Fade-in and fade-out ramp diagonals
                                if strip.blend_in_s > 0.005 {
                                    let fw = ((strip.blend_in_s / strip.duration_s.max(0.05))
                                        * bar.width())
                                    .min(bar.width() * 0.5);
                                    painter.line_segment(
                                        [
                                            Pos2::new(bar.left(), bar.bottom()),
                                            Pos2::new(bar.left() + fw, bar.top()),
                                        ],
                                        Stroke::new(
                                            1.2,
                                            Color32::from_rgba_unmultiplied(255, 255, 255, 165),
                                        ),
                                    );
                                }
                                if strip.blend_out_s > 0.005 {
                                    let fw = ((strip.blend_out_s / strip.duration_s.max(0.05))
                                        * bar.width())
                                    .min(bar.width() * 0.5);
                                    painter.line_segment(
                                        [
                                            Pos2::new(bar.right() - fw, bar.top()),
                                            Pos2::new(bar.right(), bar.bottom()),
                                        ],
                                        Stroke::new(
                                            1.2,
                                            Color32::from_rgba_unmultiplied(255, 255, 255, 165),
                                        ),
                                    );
                                }

                                painter.rect_stroke(
                                    bar,
                                    3.0,
                                    Stroke::new(
                                        if is_sel { 1.8 } else { 1.0 },
                                        if is_sel { Color32::WHITE } else { base_col },
                                    ),
                                    egui::StrokeKind::Inside,
                                );

                                if bar.width() > 24.0 {
                                    let clip_name = state
                                        .clip_library
                                        .find(&strip.clip_id)
                                        .map(|c| c.name.as_str())
                                        .unwrap_or(strip.clip_id.as_str());
                                    let loop_tag = if strip.repeat { " [Loop]" } else { "" };
                                    let mute_tag = if strip.muted { " [M]" } else { "" };
                                    let lbl = format!(
                                        "{clip_name} [{}]{loop_tag}{mute_tag}",
                                        nla_mask_short(strip.mask)
                                    );
                                    painter.with_clip_rect(bar.shrink(2.0)).text(
                                        Pos2::new(bar.left() + 4.0, bar.center().y),
                                        Align2::LEFT_CENTER,
                                        lbl,
                                        FontId::proportional(9.5),
                                        if strip.muted {
                                            theme::TEXT_MUTED
                                        } else {
                                            Color32::WHITE
                                        },
                                    );
                                }
                                nla_strip_hits.push((*actor, strip.id, strip.clip_id.clone(), bar));
                            }
                            if rig.nla_strips.is_empty() {
                                painter.text(
                                    Pos2::new(row_track_left + 8.0, cy),
                                    Align2::LEFT_CENTER,
                                    "Click + Add Clip above or '+ Add to Scene NLA' in Clip Studio",
                                    FontId::proportional(9.5),
                                    theme::TEXT_MUTED,
                                );
                            }
                        }
                    }
                    DopeRow::ActorRootPos { actor, frames } => {
                        let sel_row = state.dope_sheet.active_env_channel.is_none()
                            && matches!(
                                state.selection,
                                Selection::ActorBone { actor: a, bone: BoneId::Root } if a == *actor
                            );
                        painter.text(
                            Pos2::new(rect.left() + 24.0, cy),
                            Align2::LEFT_CENTER,
                            "Root Position",
                            FontId::proportional(11.0),
                            if sel_row {
                                theme::CYAN
                            } else {
                                theme::TEXT_SECONDARY
                            },
                        );
                        if response.clicked()
                            && let Some(p) = response.interact_pointer_pos()
                            && label_rect.contains(p)
                        {
                            state.dope_sheet.active_env_channel = None;
                            state.selection = Selection::ActorBone {
                                actor: *actor,
                                bone: BoneId::Root,
                            };
                        }
                        for &kf in frames {
                            key_hits.push((
                                DopeKeyRef {
                                    track: DopeTrackId::ActorRootPos(*actor),
                                    frame: kf,
                                },
                                Pos2::new(row_frame_to_x(kf), cy),
                                theme::CYAN,
                            ));
                        }
                    }
                    DopeRow::ActorBoneRot {
                        actor,
                        bone,
                        frames,
                    } => {
                        let sel_row = state.dope_sheet.active_env_channel.is_none()
                            && matches!(
                                state.selection,
                                Selection::ActorBone { actor: a, bone: b } if a == *actor && b == *bone
                            );
                        painter.text(
                            Pos2::new(rect.left() + 24.0, cy),
                            Align2::LEFT_CENTER,
                            bone.label(),
                            FontId::proportional(11.0),
                            if sel_row {
                                theme::ACCENT_GREEN_BRIGHT
                            } else {
                                theme::TEXT_SECONDARY
                            },
                        );
                        if response.clicked()
                            && let Some(p) = response.interact_pointer_pos()
                            && label_rect.contains(p)
                        {
                            state.dope_sheet.active_env_channel = None;
                            state.selection = Selection::ActorBone {
                                actor: *actor,
                                bone: *bone,
                            };
                        }
                        let col = match bone {
                            BoneId::Head => Color32::from_rgb(122, 224, 134),
                            BoneId::RightArm | BoneId::LeftArm => Color32::from_rgb(242, 114, 114),
                            BoneId::RightLeg | BoneId::LeftLeg => Color32::from_rgb(128, 178, 250),
                            _ => Color32::from_rgb(206, 152, 245),
                        };
                        for &kf in frames {
                            key_hits.push((
                                DopeKeyRef {
                                    track: DopeTrackId::ActorBoneRot {
                                        actor: *actor,
                                        bone: *bone,
                                    },
                                    frame: kf,
                                },
                                Pos2::new(row_frame_to_x(kf), cy),
                                col,
                            ));
                        }
                    }
                    DopeRow::LimbBend {
                        actor,
                        bone,
                        frames,
                    } => {
                        painter.text(
                            Pos2::new(rect.left() + 30.0, cy),
                            Align2::LEFT_CENTER,
                            format!("{} Bend", bone.label()),
                            FontId::proportional(10.5),
                            theme::TEXT_MUTED,
                        );
                        if response.clicked()
                            && let Some(p) = response.interact_pointer_pos()
                            && label_rect.contains(p)
                        {
                            state.dope_sheet.active_env_channel = None;
                            state.selection = Selection::ActorBone {
                                actor: *actor,
                                bone: *bone,
                            };
                        }
                        let col = Color32::from_rgb(238, 168, 92);
                        for &kf in frames {
                            key_hits.push((
                                DopeKeyRef {
                                    track: DopeTrackId::LimbBend {
                                        actor: *actor,
                                        bone: *bone,
                                    },
                                    frame: kf,
                                },
                                Pos2::new(row_frame_to_x(kf), cy),
                                col,
                            ));
                        }
                    }
                    DopeRow::IkTarget {
                        actor,
                        bone,
                        frames,
                    } => {
                        let sel_row = state.dope_sheet.active_env_channel.is_none()
                            && matches!(
                                state.selection,
                                Selection::IkTarget { actor: a, bone: b } if a == *actor && b == *bone
                            );
                        painter.text(
                            Pos2::new(rect.left() + 30.0, cy),
                            Align2::LEFT_CENTER,
                            format!("{} IK", bone.label()),
                            FontId::proportional(10.5),
                            if sel_row {
                                theme::AMBER
                            } else {
                                theme::TEXT_MUTED
                            },
                        );
                        if response.clicked()
                            && let Some(p) = response.interact_pointer_pos()
                            && label_rect.contains(p)
                        {
                            state.dope_sheet.active_env_channel = None;
                            state.selection = Selection::IkTarget {
                                actor: *actor,
                                bone: *bone,
                            };
                        }
                        let col = Color32::from_rgb(250, 210, 96);
                        for &kf in frames {
                            key_hits.push((
                                DopeKeyRef {
                                    track: DopeTrackId::IkTarget {
                                        actor: *actor,
                                        bone: *bone,
                                    },
                                    frame: kf,
                                },
                                Pos2::new(row_frame_to_x(kf), cy),
                                col,
                            ));
                        }
                    }
                    DopeRow::AudioTrackLane { track_id } => {
                        audio_lane_rects.push((*track_id, track_rect));
                        let Some(track) = state.sequence.audio_track_by_id(*track_id).cloned() else {
                            continue;
                        };
                        let audible = state.sequence.is_audio_track_audible(*track_id);
                        let [br, bg_c, bb] = track.bus.accent_rgb();
                        let bus_col = Color32::from_rgb(br, bg_c, bb);
                        let is_track_sel = state.selection == Selection::AudioTrack(*track_id);

                        // Subtle lane background + left bus accent bar
                        painter.rect_filled(
                            row_rect,
                            2.0,
                            if is_track_sel {
                                Color32::from_rgb(30, 42, 56)
                            } else {
                                Color32::from_rgb(20, 26, 32)
                            },
                        );
                        painter.rect_filled(
                            Rect::from_min_size(Pos2::new(rect.left() + 2.0, y0 + 2.0), Vec2::new(3.0, h - 5.0)),
                            1.0,
                            if audible { bus_col } else { theme::TEXT_MUTED },
                        );

                        // Track name + bus tag
                        painter.text(
                            Pos2::new(rect.left() + 10.0, cy),
                            Align2::LEFT_CENTER,
                            format!("{} [{}]", track.name, track.bus.short_tag()),
                            FontId::proportional(10.5),
                            if audible { theme::TEXT_PRIMARY } else { theme::TEXT_MUTED },
                        );

                        // Compact M (Mute) and S (Solo) pills in right side of label column
                        let s_rect = Rect::from_min_size(
                            Pos2::new(row_track_left - 22.0, cy - 8.5),
                            Vec2::new(17.0, 17.0),
                        );
                        let m_rect = Rect::from_min_size(
                            Pos2::new(row_track_left - 42.0, cy - 8.5),
                            Vec2::new(17.0, 17.0),
                        );
                        painter.rect_filled(
                            m_rect,
                            2.5,
                            if track.muted {
                                Color32::from_rgb(176, 62, 62)
                            } else {
                                Color32::from_rgb(38, 42, 48)
                            },
                        );
                        painter.text(
                            m_rect.center(),
                            Align2::CENTER_CENTER,
                            "M",
                            FontId::monospace(9.5),
                            if track.muted { Color32::WHITE } else { theme::TEXT_SECONDARY },
                        );
                        painter.rect_filled(
                            s_rect,
                            2.5,
                            if track.solo {
                                theme::ACCENT_BLUE
                            } else {
                                Color32::from_rgb(38, 42, 48)
                            },
                        );
                        painter.text(
                            s_rect.center(),
                            Align2::CENTER_CENTER,
                            "S",
                            FontId::monospace(9.5),
                            if track.solo { Color32::WHITE } else { theme::TEXT_SECONDARY },
                        );

                        if response.clicked_by(egui::PointerButton::Primary)
                            && let Some(p) = response.interact_pointer_pos()
                            && label_rect.contains(p)
                        {
                            if m_rect.contains(p) {
                                audio_mute_toggle = Some(*track_id);
                            } else if s_rect.contains(p) {
                                audio_solo_toggle = Some(*track_id);
                            } else {
                                audio_select_track = Some(*track_id);
                            }
                        }

                        // Draw all clips residing on this audio track
                        let mut track_has_clip = false;
                        for clip in state.sequence.audio_clips.iter().filter(|c| c.track_id == *track_id) {
                            track_has_clip = true;
                            let wf = state.waveform_for_clip(clip);
                            let decoded_dur = wf.map(|w| w.duration_secs);
                            let eff_dur = clip.effective_duration(decoded_dur);
                            let x0 = row_time_to_x(clip.start_time)
                                .clamp(row_track_left, row_track_left + track_w - 8.0);
                            let x1 = row_time_to_x(clip.start_time + eff_dur)
                                .clamp(x0 + 18.0, row_track_left + track_w);
                            let bar = Rect::from_min_max(
                                Pos2::new(x0, y0 + 2.0),
                                Pos2::new(x1, y0 + h - 3.0),
                            );
                            let is_sel = state.selection == Selection::AudioClip(clip.id)
                                || state.dope_sheet.selected_audio_clip_ids.contains(&clip.id);
                            let src = clip.effective_source();
                            let base_col = match &src {
                                AudioSource::CustomFile { .. } => Color32::from_rgb(56, 168, 194),
                                AudioSource::MinecraftEvent { .. } => Color32::from_rgb(76, 176, 114),
                                AudioSource::StudioSfx { .. } => Color32::from_rgb(206, 152, 64),
                            };
                            let alpha_mul = if !audible || clip.muted { 0.32 } else { 0.85 };
                            let fill = Color32::from_rgba_unmultiplied(
                                base_col.r(),
                                base_col.g(),
                                base_col.b(),
                                (62.0 * alpha_mul) as u8,
                            );
                            painter.rect_filled(bar, 3.0, fill);

                            // Waveform peaks inside bar (scaled by volume + fade envelope!)
                            if let Some(wf) = wf {
                                let n = wf.peaks.len().max(1);
                                let total_src = wf.duration_secs.max(0.001);
                                let trim_start_frac = (clip.trim_in / total_src).clamp(0.0, 0.99);
                                let trim_end_frac = ((total_src - clip.trim_out) / total_src)
                                    .clamp(trim_start_frac + 0.01, 1.0);
                                let span_frac = (trim_end_frac - trim_start_frac).max(0.01);
                                let wave_h = (bar.height() * 0.42).max(4.0);
                                let wave_cy = bar.center().y + 3.0;
                                let cols = ((bar.width() / 2.2).ceil() as usize).clamp(4, 240);
                                let wave_col = Color32::from_rgba_unmultiplied(
                                    base_col.r(),
                                    base_col.g(),
                                    base_col.b(),
                                    (210.0 * alpha_mul) as u8,
                                );
                                for ci in 0..cols {
                                    let u = (ci as f32 + 0.5) / cols as f32;
                                    let t_in_clip = f64::from(u) * eff_dur;
                                    let mut fade_mul = 1.0f32;
                                    if clip.fade_in_s > 0.001 && t_in_clip < f64::from(clip.fade_in_s) {
                                        fade_mul *= (t_in_clip / f64::from(clip.fade_in_s)) as f32;
                                    }
                                    if clip.fade_out_s > 0.001
                                        && t_in_clip > eff_dur - f64::from(clip.fade_out_s)
                                    {
                                        fade_mul *= ((eff_dur - t_in_clip).max(0.0)
                                            / f64::from(clip.fade_out_s)) as f32;
                                    }
                                    let src_u = if clip.looping {
                                        let loop_dur = (total_src * span_frac).max(0.05);
                                        trim_start_frac + ((t_in_clip % loop_dur) / loop_dur) * span_frac
                                    } else {
                                        trim_start_frac + f64::from(u) * span_frac
                                    };
                                    let bin = ((src_u * n as f64) as usize).min(n - 1);
                                    let peak = (wf.peaks[bin] * clip.volume.clamp(0.0, 1.5) * fade_mul)
                                        .clamp(0.0, 1.0);
                                    let x = bar.left() + u * bar.width();
                                    let ph = (peak * wave_h).max(1.0);
                                    painter.line_segment(
                                        [Pos2::new(x, wave_cy - ph), Pos2::new(x, wave_cy + ph)],
                                        Stroke::new(1.3, wave_col),
                                    );
                                }
                            }

                            // Fade-in & fade-out ramp diagonal lines
                            if clip.fade_in_s > 0.01 {
                                let fw = ((f64::from(clip.fade_in_s) / eff_dur.max(0.05)) as f32 * bar.width())
                                    .min(bar.width() * 0.5);
                                painter.line_segment(
                                    [Pos2::new(bar.left(), bar.bottom()), Pos2::new(bar.left() + fw, bar.top())],
                                    Stroke::new(1.2, Color32::from_rgba_unmultiplied(255, 255, 255, 160)),
                                );
                            }
                            if clip.fade_out_s > 0.01 {
                                let fw = ((f64::from(clip.fade_out_s) / eff_dur.max(0.05)) as f32 * bar.width())
                                    .min(bar.width() * 0.5);
                                painter.line_segment(
                                    [Pos2::new(bar.right() - fw, bar.top()), Pos2::new(bar.right(), bar.bottom())],
                                    Stroke::new(1.2, Color32::from_rgba_unmultiplied(255, 255, 255, 160)),
                                );
                            }

                            // Outer border
                            painter.rect_stroke(
                                bar,
                                3.0,
                                Stroke::new(
                                    if is_sel { 1.8 } else { 1.0 },
                                    if is_sel { theme::ACCENT_BLUE } else { base_col },
                                ),
                                egui::StrokeKind::Inside,
                            );

                            // Clip header badge + title
                            if bar.width() > 28.0 {
                                let status_suffix = match state.audio_decode_states.get(&clip.cache_key()) {
                                    Some(AudioDecodeState::Loading) => " ...",
                                    Some(AudioDecodeState::Failed(_)) if clip.fallback_sfx.is_some() => " (synth)",
                                    _ => "",
                                };
                                let label = format!(
                                    "[{}] {}{}",
                                    src.source_badge(),
                                    clip.name,
                                    status_suffix
                                );
                                painter.with_clip_rect(bar.shrink(2.0)).text(
                                    Pos2::new(bar.left() + 4.0, bar.top() + 7.5),
                                    Align2::LEFT_CENTER,
                                    label,
                                    FontId::proportional(9.5),
                                    if !audible || clip.muted {
                                        theme::TEXT_MUTED
                                    } else {
                                        Color32::WHITE
                                    },
                                );
                            }

                            // Trim edge hit zones (6px on left/right inside bar)
                            let edge_w = 6.0f32.min(bar.width() * 0.25);
                            let left_edge = Rect::from_min_max(
                                bar.left_top(),
                                Pos2::new(bar.left() + edge_w, bar.bottom()),
                            );
                            let right_edge = Rect::from_min_max(
                                Pos2::new(bar.right() - edge_w, bar.top()),
                                bar.right_bottom(),
                            );
                            audio_clip_hits.push((clip.id, bar, left_edge, right_edge));
                        }

                        if !track_has_clip && *track_id == state.sequence.audio_tracks.first().map_or(1, |t| t.id) {
                            painter.text(
                                Pos2::new(row_track_left + 10.0, cy),
                                Align2::LEFT_CENTER,
                                "Drop .wav / .ogg / .mp3 here, or click + Audio File / + MC Sound above",
                                FontId::proportional(10.0),
                                theme::TEXT_MUTED,
                            );
                        }
                    }
                }
            }

            if let Some(g) = toggle_group
                && !state.dope_sheet.collapsed_groups.remove(&g)
            {
                state.dope_sheet.collapsed_groups.insert(g);
            }
            if let Some(a) = toggle_actor
                && !state.dope_sheet.collapsed_actors.remove(&a)
            {
                state.dope_sheet.collapsed_actors.insert(a);
            }
            if let Some(a) = toggle_nla_actor
                && !state.dope_sheet.collapsed_nla_actors.remove(&a)
            {
                state.dope_sheet.collapsed_nla_actors.insert(a);
            }
            if let Some(tid) = audio_mute_toggle {
                state.begin_doc_edit("Toggle Audio Track Mute");
                if let Some(t) = state.sequence.audio_track_by_id_mut(tid) {
                    t.muted = !t.muted;
                }
                state.commit_doc_edit();
            }
            if let Some(tid) = audio_solo_toggle {
                state.begin_doc_edit("Toggle Audio Track Solo");
                if let Some(t) = state.sequence.audio_track_by_id_mut(tid) {
                    t.solo = !t.solo;
                }
                state.commit_doc_edit();
            }
            if let Some(tid) = audio_select_track {
                state.set_single_selection(Selection::AudioTrack(tid));
            }

            // Label / track divider
            painter.line_segment(
                [
                    Pos2::new(row_track_left, rect.top()),
                    Pos2::new(row_track_left, rect.bottom()),
                ],
                Stroke::new(1.0, theme::BORDER_SUBTLE),
            );

            // Playback range shading across all tracks
            let r_x0 = row_frame_to_x(state.play_range.0);
            let r_x1 = row_frame_to_x(state.play_range.1);
            if r_x0 > row_track_left {
                painter.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(row_track_left, rect.top()),
                        Pos2::new(r_x0, rect.bottom()),
                    ),
                    0.0,
                    theme::RANGE_OUTSIDE_SHADE,
                );
            }
            if r_x1 < row_track_left + track_w {
                painter.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(r_x1, rect.top()),
                        Pos2::new(row_track_left + track_w, rect.bottom()),
                    ),
                    0.0,
                    theme::RANGE_OUTSIDE_SHADE,
                );
            }
            painter.line_segment(
                [Pos2::new(r_x0, rect.top()), Pos2::new(r_x0, rect.bottom())],
                Stroke::new(1.2, theme::RANGE_BRACKET_ORANGE.gamma_multiply(0.7)),
            );
            painter.line_segment(
                [Pos2::new(r_x1, rect.top()), Pos2::new(r_x1, rect.bottom())],
                Stroke::new(1.2, theme::RANGE_BRACKET_ORANGE.gamma_multiply(0.7)),
            );

            // Hit-testing helpers
            let shift = ui.input(|i| i.modifiers.shift);
            let find_hit_key = |p: Pos2| -> Option<DopeKeyRef> {
                key_hits
                    .iter()
                    .filter_map(|(kref, kp, _)| {
                        let d = p.distance(*kp);
                        (d <= 8.5).then_some((d, *kref))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, k)| k)
            };
            let find_hit_event = |p: Pos2| -> Option<u32> {
                event_hits
                    .iter()
                    .filter_map(|&(id, ep)| {
                        let d = p.distance(ep);
                        (d <= 9.5).then_some((d, id))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, id)| id)
            };
            let find_hit_cut = |p: Pos2| -> Option<u32> {
                cut_hits
                    .iter()
                    .rev()
                    .find(|(_, r)| r.contains(p))
                    .map(|(id, _)| *id)
            };
            let find_hit_audio_clip = |p: Pos2| -> Option<(u64, AudioDragMode)> {
                audio_clip_hits.iter().rev().find_map(|&(id, bar, le, re)| {
                    if !bar.contains(p) {
                        return None;
                    }
                    let mode = if le.contains(p) {
                        AudioDragMode::TrimLeft
                    } else if re.contains(p) {
                        AudioDragMode::TrimRight
                    } else {
                        AudioDragMode::Move
                    };
                    Some((id, mode))
                })
            };
            let find_hit_nla_strip = |p: Pos2| -> Option<(usize, u64, String)> {
                nla_strip_hits
                    .iter()
                    .rev()
                    .find(|(_, _, _, r)| r.contains(p))
                    .map(|(a, id, cid, _)| (*a, *id, cid.clone()))
            };

            if response.clicked_by(egui::PointerButton::Secondary)
                && let Some(pos) = response.interact_pointer_pos()
            {
                state.dope_sheet.context_audio_clip_id = find_hit_audio_clip(pos).map(|(id, _)| id);
            }

            // Context menu on Audio Clips or Events lane
            response.context_menu(|ui| {
                if let Some(clip_id) = state.dope_sheet.context_audio_clip_id
                    && let Some(clip_snap) = state.sequence.audio_clip_by_id(clip_id).cloned()
                {
                    ui.label(
                        egui::RichText::new(format!("Audio Clip: {}", clip_snap.name))
                            .strong()
                            .size(11.0),
                    );
                    if ui.button("▶ Play Preview").clicked() {
                        state.pending_commands.push(StudioCommand::PreviewAudioSource {
                            source: clip_snap.effective_source(),
                            volume: clip_snap.volume,
                            pitch: clip_snap.pitch,
                        });
                        ui.close();
                    }
                    if ui.button("Replace with Audio File...").clicked() {
                        state
                            .pending_commands
                            .push(StudioCommand::BrowseAudioFileForClip {
                                clip_id: Some(clip_id),
                                track_id: Some(clip_snap.track_id),
                                start_time: clip_snap.start_time,
                            });
                        ui.close();
                    }
                    if ui.button("Replace with Legal MC Sound...").clicked() {
                        state.open_audio_browser_for(
                            AudioBrowserTab::MinecraftSounds,
                            Some(AudioPickerTarget::ReplaceClip(clip_id)),
                        );
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Split at Playhead").clicked() {
                        let dec_dur = state
                            .waveform_for_clip(&clip_snap)
                            .map(|w| w.duration_secs);
                        state.begin_doc_edit("Split Audio Clip");
                        let t = state.sequence.current_time;
                        if let Some(new_id) =
                            state.sequence.split_audio_clip_at(clip_id, t, dec_dur)
                        {
                            state.set_single_selection(Selection::AudioClip(new_id));
                        }
                        state.commit_doc_edit();
                        ui.close();
                    }
                    if ui.button("Duplicate Clip").clicked() {
                        state.set_single_selection(Selection::AudioClip(clip_id));
                        state.duplicate_selected();
                        ui.close();
                    }
                    if ui
                        .button(if clip_snap.muted { "Unmute Clip" } else { "Mute Clip" })
                        .clicked()
                    {
                        state.begin_doc_edit("Toggle Clip Mute");
                        if let Some(c) = state.sequence.audio_clip_by_id_mut(clip_id) {
                            c.muted = !c.muted;
                        }
                        state.commit_doc_edit();
                        ui.close();
                    }
                    if ui.button("Delete Clip").clicked() {
                        state.begin_doc_edit("Delete Audio Clip");
                        state.sequence.audio_clips.retain(|c| c.id != clip_id);
                        state.dope_sheet.selected_audio_clip_ids.remove(&clip_id);
                        if state.selection == Selection::AudioClip(clip_id) {
                            state.set_single_selection(Selection::WorldStage);
                        }
                        state.commit_doc_edit();
                        ui.close();
                    }
                    return;
                }
                let target_t = state.sequence.current_time;
                ui.label(format!("Insert Event @ {:.2}s", target_t));
                if ui.button("Fire Logic Event").clicked() {
                    seq_doc.add_event(
                        target_t,
                        SequencerEventKind::FireLogicEvent {
                            name: "seq_event".into(),
                        },
                        "Logic Event",
                    );
                    seq_doc_dirty = true;
                    ui.close();
                }
                if ui.button("Subtitle").clicked() {
                    seq_doc.add_event(
                        target_t,
                        SequencerEventKind::Subtitle {
                            speaker: "Narrator".into(),
                            text: "New subtitle line".into(),
                            seconds: 3.0,
                        },
                        "Subtitle",
                    );
                    seq_doc_dirty = true;
                    ui.close();
                }
                if ui.button("Play SFX").clicked() {
                    seq_doc.add_event(
                        target_t,
                        SequencerEventKind::PlaySfx {
                            sound: "minecraft:entity.experience_orb.pickup".into(),
                            volume: 1.0,
                        },
                        "SFX",
                    );
                    seq_doc_dirty = true;
                    ui.close();
                }
                if ui.button("Fade to Black").clicked() {
                    seq_doc.add_event(
                        target_t,
                        SequencerEventKind::Fade {
                            to_black: 1.0,
                            seconds: 0.75,
                        },
                        "Fade Out",
                    );
                    seq_doc_dirty = true;
                    ui.close();
                }
                ui.separator();
                if ui.button("Custom Event Bar...").clicked() {
                    state.dope_sheet.add_event_open = true;
                    ui.close();
                }
            });

            // Secondary click on an event or cut focuses/opens quickly
            if response.clicked_by(egui::PointerButton::Secondary)
                && let Some(pos) = response.interact_pointer_pos()
                && pos.x >= row_track_left
                && events_lane_rect.is_some_and(|r| r.contains(pos))
            {
                let target_f = x_to_frame(pos.x);
                state.sequence.current_time =
                    frame_to_time(target_f, fps).min(state.sequence.duration);
            }

            // Double-click an NLA strip -> jump straight into Clip Studio editing that base clip!
            if response.double_clicked_by(egui::PointerButton::Primary)
                && let Some(pos) = response.interact_pointer_pos()
                && pos.x >= row_track_left
                && let Some((actor_idx, strip_id, clip_id)) = find_hit_nla_strip(pos)
            {
                state.dope_sheet.selected_nla_strip = Some((actor_idx, strip_id));
                state.set_workspace(Workspace::Animate);
                state.anim_stage.open_clip_in_studio(&clip_id);
                state.status_message = format!("Opened NLA base clip '{clip_id}' in Clip Studio");
            }

            // Primary click: keyframe / event / cut / NLA strip / audio clip / scrub
            if response.clicked_by(egui::PointerButton::Primary)
                && let Some(pos) = response.interact_pointer_pos()
                && pos.x >= row_track_left
            {
                if let Some(hit) = find_hit_key(pos) {
                    if !shift {
                        state.dope_sheet.selected_keys.clear();
                        state.dope_sheet.selected_cut_ids.clear();
                        state.dope_sheet.selected_event_ids.clear();
                        state.dope_sheet.selected_keys.insert(hit);
                    } else if !state.dope_sheet.selected_keys.remove(&hit) {
                        state.dope_sheet.selected_keys.insert(hit);
                    }
                    sync_selection_from_track(state, hit.track);
                } else if let Some(ev_id) = find_hit_event(pos) {
                    if !shift {
                        state.dope_sheet.selected_keys.clear();
                        state.dope_sheet.selected_cut_ids.clear();
                        state.dope_sheet.selected_event_ids.clear();
                        state.dope_sheet.selected_event_ids.insert(ev_id);
                    } else if !state.dope_sheet.selected_event_ids.remove(&ev_id) {
                        state.dope_sheet.selected_event_ids.insert(ev_id);
                    }
                } else if let Some(cut_id) = find_hit_cut(pos) {
                    if !shift {
                        state.dope_sheet.selected_keys.clear();
                        state.dope_sheet.selected_event_ids.clear();
                        state.dope_sheet.selected_cut_ids.clear();
                        state.dope_sheet.selected_cut_ids.insert(cut_id);
                    } else if !state.dope_sheet.selected_cut_ids.remove(&cut_id) {
                        state.dope_sheet.selected_cut_ids.insert(cut_id);
                    }
                } else if let Some((actor_idx, strip_id, _)) = find_hit_nla_strip(pos) {
                    state.dope_sheet.selected_keys.clear();
                    state.dope_sheet.selected_event_ids.clear();
                    state.dope_sheet.selected_cut_ids.clear();
                    state.dope_sheet.selected_audio_clip_ids.clear();
                    state.dope_sheet.selected_nla_strip = Some((actor_idx, strip_id));
                } else if let Some((clip_id, _)) = find_hit_audio_clip(pos) {
                    if !shift {
                        state.dope_sheet.selected_keys.clear();
                        state.dope_sheet.selected_event_ids.clear();
                        state.dope_sheet.selected_cut_ids.clear();
                        state.dope_sheet.selected_audio_clip_ids.clear();
                        state.dope_sheet.selected_audio_clip_ids.insert(clip_id);
                    } else if !state.dope_sheet.selected_audio_clip_ids.remove(&clip_id) {
                        state.dope_sheet.selected_audio_clip_ids.insert(clip_id);
                    }
                    state.set_single_selection(Selection::AudioClip(clip_id));
                } else {
                    if !shift {
                        state.dope_sheet.selected_keys.clear();
                        state.dope_sheet.selected_cut_ids.clear();
                        state.dope_sheet.selected_event_ids.clear();
                        state.dope_sheet.selected_audio_clip_ids.clear();
                        state.dope_sheet.selected_nla_strip = None;
                    }
                    let target_f = x_to_frame(pos.x);
                    state.sequence.current_time =
                        frame_to_time(target_f, fps).min(state.sequence.duration);
                    state.sequence.playing = false;
                }
            }

            // Primary drag start: retime keys, retime cuts/events, drag/trim audio clips, or box select
            if response.drag_started_by(egui::PointerButton::Primary)
                && let Some(pos) = response.interact_pointer_pos()
                && pos.x >= row_track_left
            {
                if let Some(hit) = find_hit_key(pos) {
                    if !state.dope_sheet.selected_keys.contains(&hit) {
                        if !shift {
                            state.dope_sheet.selected_keys.clear();
                        }
                        state.dope_sheet.selected_keys.insert(hit);
                    }
                    state.dope_sheet.drag_retime_start_x = Some(pos.x);
                    state.dope_sheet.drag_retime_delta_frames = 0;
                    state.dope_sheet.drag_seq_start_x = None;
                    state.dope_sheet.box_select_start = None;
                } else if let Some(ev_id) = find_hit_event(pos) {
                    if !state.dope_sheet.selected_event_ids.contains(&ev_id) {
                        if !shift {
                            state.dope_sheet.selected_event_ids.clear();
                            state.dope_sheet.selected_cut_ids.clear();
                        }
                        state.dope_sheet.selected_event_ids.insert(ev_id);
                    }
                    state.dope_sheet.drag_seq_start_x = Some(pos.x);
                    state.dope_sheet.drag_seq_delta_frames = 0;
                    state.dope_sheet.drag_retime_start_x = None;
                    state.dope_sheet.box_select_start = None;
                } else if let Some(cut_id) = find_hit_cut(pos) {
                    if !state.dope_sheet.selected_cut_ids.contains(&cut_id) {
                        if !shift {
                            state.dope_sheet.selected_cut_ids.clear();
                            state.dope_sheet.selected_event_ids.clear();
                        }
                        state.dope_sheet.selected_cut_ids.insert(cut_id);
                    }
                    state.dope_sheet.drag_seq_start_x = Some(pos.x);
                    state.dope_sheet.drag_seq_delta_frames = 0;
                    state.dope_sheet.drag_retime_start_x = None;
                    state.dope_sheet.drag_audio_clip_id = None;
                    state.dope_sheet.box_select_start = None;
                } else if let Some((actor_idx, strip_id, _)) = find_hit_nla_strip(pos) {
                    let orig_start_s = state
                        .sequence
                        .actors
                        .get(actor_idx)
                        .and_then(|r| r.nla_strips.iter().find(|s| s.id == strip_id))
                        .map(|s| s.start_s);
                    if let Some(orig_start_s) = orig_start_s {
                        state.begin_doc_edit("Move NLA Clip Strip");
                        state.dope_sheet.selected_nla_strip = Some((actor_idx, strip_id));
                        state.dope_sheet.drag_nla_strip = Some((actor_idx, strip_id));
                        state.dope_sheet.drag_nla_start_x = pos.x;
                        state.dope_sheet.drag_nla_orig_start_s = orig_start_s;
                        state.dope_sheet.drag_retime_start_x = None;
                        state.dope_sheet.drag_seq_start_x = None;
                        state.dope_sheet.drag_audio_clip_id = None;
                        state.dope_sheet.box_select_start = None;
                    }
                } else if let Some((clip_id, mode)) = find_hit_audio_clip(pos) {
                    if let Some(clip) = state.sequence.audio_clip_by_id(clip_id).cloned() {
                        let locked = state
                            .sequence
                            .audio_track_by_id(clip.track_id)
                            .is_some_and(|t| t.locked);
                        if !locked {
                            state.begin_doc_edit("Edit Timeline Audio Clip");
                            state.dope_sheet.selected_audio_clip_ids.clear();
                            state.dope_sheet.selected_audio_clip_ids.insert(clip_id);
                            state.set_single_selection(Selection::AudioClip(clip_id));
                            state.dope_sheet.drag_audio_clip_id = Some(clip_id);
                            state.dope_sheet.drag_audio_mode = mode;
                            state.dope_sheet.drag_audio_start_x = pos.x;
                            state.dope_sheet.drag_audio_orig_start_time = clip.start_time;
                            state.dope_sheet.drag_audio_orig_trim_in = clip.trim_in;
                            state.dope_sheet.drag_audio_orig_trim_out = clip.trim_out;
                            state.dope_sheet.drag_retime_start_x = None;
                            state.dope_sheet.drag_seq_start_x = None;
                            state.dope_sheet.box_select_start = None;
                        }
                    }
                } else {
                    state.dope_sheet.box_select_start = Some(pos);
                    state.dope_sheet.box_select_current = Some(pos);
                    state.dope_sheet.drag_retime_start_x = None;
                    state.dope_sheet.drag_seq_start_x = None;
                    state.dope_sheet.drag_audio_clip_id = None;
                }
            }

            if response.dragged_by(egui::PointerButton::Primary)
                && let Some(pos) = response.interact_pointer_pos()
            {
                if let Some(start_x) = state.dope_sheet.drag_retime_start_x {
                    state.dope_sheet.drag_retime_delta_frames =
                        ((pos.x - start_x) / px_per_frame.max(0.1)).round() as i32;
                } else if let Some(start_x) = state.dope_sheet.drag_seq_start_x {
                    state.dope_sheet.drag_seq_delta_frames =
                        ((pos.x - start_x) / px_per_frame.max(0.1)).round() as i32;
                } else if let Some((actor_idx, strip_id)) = state.dope_sheet.drag_nla_strip {
                    let dt = ((pos.x - state.dope_sheet.drag_nla_start_x)
                        / track_w.max(1.0))
                        * (dur as f32);
                    if let Some(strip) = state
                        .sequence
                        .actors
                        .get_mut(actor_idx)
                        .and_then(|r| r.nla_strips.iter_mut().find(|s| s.id == strip_id))
                    {
                        strip.start_s =
                            (state.dope_sheet.drag_nla_orig_start_s + dt).clamp(0.0, dur as f32);
                    }
                } else if let Some(clip_id) = state.dope_sheet.drag_audio_clip_id {
                    let dt = f64::from(pos.x - state.dope_sheet.drag_audio_start_x)
                        / f64::from(track_w.max(1.0))
                        * dur;
                    let dec_dur = state
                        .sequence
                        .audio_clip_by_id(clip_id)
                        .and_then(|c| state.waveform_for_clip(c).map(|w| w.duration_secs));
                    let hovered_track = audio_lane_rects
                        .iter()
                        .find(|(_, r)| pos.y >= r.top() && pos.y <= r.bottom())
                        .map(|(tid, _)| *tid);
                    if let Some(clip) = state.sequence.audio_clip_by_id_mut(clip_id) {
                        let pitch = f64::from(clip.pitch.clamp(0.25, 4.0));
                        let total_src = dec_dur.or(clip.duration).unwrap_or(2.0).max(0.1);
                        match state.dope_sheet.drag_audio_mode {
                            AudioDragMode::Move => {
                                clip.start_time = (state.dope_sheet.drag_audio_orig_start_time + dt)
                                    .clamp(0.0, dur);
                                if let Some(tid) = hovered_track {
                                    clip.track_id = tid;
                                }
                            }
                            AudioDragMode::TrimLeft => {
                                let max_trim = (total_src - clip.trim_out - 0.08).max(0.0);
                                let next_trim = (state.dope_sheet.drag_audio_orig_trim_in + dt * pitch)
                                    .clamp(0.0, max_trim);
                                let actual_dt = (next_trim - state.dope_sheet.drag_audio_orig_trim_in) / pitch;
                                clip.trim_in = next_trim;
                                clip.start_time = (state.dope_sheet.drag_audio_orig_start_time + actual_dt)
                                    .clamp(0.0, dur);
                            }
                            AudioDragMode::TrimRight => {
                                if clip.looping {
                                    let base = clip.duration.unwrap_or(total_src);
                                    let _ = base;
                                    let next_len = (clip.effective_duration(dec_dur) + dt).clamp(0.1, dur);
                                    clip.duration = Some(next_len);
                                } else {
                                    let max_trim = (total_src - clip.trim_in - 0.08).max(0.0);
                                    clip.trim_out = (state.dope_sheet.drag_audio_orig_trim_out - dt * pitch)
                                        .clamp(0.0, max_trim);
                                }
                            }
                        }
                    }
                } else if state.dope_sheet.box_select_start.is_some() {
                    state.dope_sheet.box_select_current = Some(pos);
                }
            }

            if response.drag_stopped() {
                if state.dope_sheet.drag_nla_strip.take().is_some() {
                    state.commit_doc_edit();
                }
                if state.dope_sheet.drag_audio_clip_id.take().is_some() {
                    state.commit_doc_edit();
                }
                if state.dope_sheet.drag_retime_start_x.take().is_some() {
                    let delta = state.dope_sheet.drag_retime_delta_frames;
                    state.dope_sheet.drag_retime_delta_frames = 0;
                    if delta != 0 {
                        let next_sel = retime_selected_keys(
                            &mut state.sequence,
                            &state.dope_sheet.selected_keys,
                            delta,
                        );
                        state.status_message =
                            format!("Retimed {} keyframes by {:+}f", next_sel.len(), delta);
                        state.dope_sheet.selected_keys = next_sel;
                        seq_doc = SequencerDoc::from_sequence(&state.sequence);
                    }
                }
                if state.dope_sheet.drag_seq_start_x.take().is_some() {
                    let delta = state.dope_sheet.drag_seq_delta_frames;
                    state.dope_sheet.drag_seq_delta_frames = 0;
                    if delta != 0 {
                        let moved = retime_events_and_cuts(
                            &mut seq_doc,
                            &state.dope_sheet.selected_event_ids,
                            &state.dope_sheet.selected_cut_ids,
                            delta,
                            fps,
                            state.sequence.duration,
                        );
                        if moved > 0 {
                            seq_doc_dirty = true;
                            state.status_message =
                                format!("Retimed {moved} sequencer item(s) by {:+}f", delta);
                        }
                    }
                }
                if let (Some(a), Some(b)) = (
                    state.dope_sheet.box_select_start.take(),
                    state.dope_sheet.box_select_current.take(),
                ) {
                    let sel_rect = Rect::from_two_pos(a, b);
                    if sel_rect.width() > 3.0 || sel_rect.height() > 3.0 {
                        if !shift {
                            state.dope_sheet.selected_keys.clear();
                            state.dope_sheet.selected_event_ids.clear();
                            state.dope_sheet.selected_cut_ids.clear();
                        }
                        for (kref, kp, _) in &key_hits {
                            if sel_rect.contains(*kp) {
                                state.dope_sheet.selected_keys.insert(*kref);
                            }
                        }
                        for &(ev_id, ep) in &event_hits {
                            if sel_rect.contains(ep) {
                                state.dope_sheet.selected_event_ids.insert(ev_id);
                            }
                        }
                        for &(cut_id, cr) in &cut_hits {
                            if sel_rect.intersects(cr) {
                                state.dope_sheet.selected_cut_ids.insert(cut_id);
                            }
                        }
                    }
                }
            }

            // Paint keyframe diamonds
            let drag_dx = if state.dope_sheet.drag_retime_start_x.is_some() {
                state.dope_sheet.drag_retime_delta_frames as f32 * px_per_frame
            } else {
                0.0
            };
            for (kref, kp, base_col) in &key_hits {
                let is_sel = state.dope_sheet.selected_keys.contains(kref);
                let center = if is_sel {
                    Pos2::new(
                        (kp.x + drag_dx).clamp(row_track_left, row_track_left + track_w),
                        kp.y,
                    )
                } else {
                    *kp
                };
                let r = if is_sel { 5.4 } else { 4.2 };
                let fill = if is_sel {
                    theme::ACCENT_GREEN_BRIGHT
                } else {
                    *base_col
                };
                let stroke = if is_sel {
                    Stroke::new(1.4, Color32::WHITE)
                } else {
                    Stroke::new(1.0, Color32::BLACK)
                };
                let diamond = vec![
                    Pos2::new(center.x, center.y - r),
                    Pos2::new(center.x + r, center.y),
                    Pos2::new(center.x, center.y + r),
                    Pos2::new(center.x - r, center.y),
                ];
                painter.add(egui::Shape::convex_polygon(diamond, fill, stroke));
            }

            // Live retime delta pill (for keys or cuts/events)
            let active_delta = if state.dope_sheet.drag_retime_start_x.is_some() {
                state.dope_sheet.drag_retime_delta_frames
            } else if state.dope_sheet.drag_seq_start_x.is_some() {
                state.dope_sheet.drag_seq_delta_frames
            } else {
                0
            };
            if active_delta != 0
                && let Some(mp) = ui.input(|i| i.pointer.hover_pos())
            {
                let label = format!("{active_delta:+}f");
                let pill = Rect::from_min_size(mp + Vec2::new(10.0, -18.0), Vec2::new(42.0, 18.0));
                painter.rect_filled(pill, 4.0, theme::BG_OVERLAY_PILL);
                painter.rect_stroke(
                    pill,
                    4.0,
                    Stroke::new(1.0, theme::ACCENT_GREEN),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    pill.center(),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::monospace(10.5),
                    theme::ACCENT_GREEN_BRIGHT,
                );
            }

            // Box selection marquee
            if let (Some(a), Some(b)) = (
                state.dope_sheet.box_select_start,
                state.dope_sheet.box_select_current,
            ) {
                let sel_rect = Rect::from_two_pos(a, b);
                painter.rect_filled(sel_rect, 2.0, theme::ACCENT_GREEN_FILL);
                painter.rect_stroke(
                    sel_rect,
                    2.0,
                    Stroke::new(1.2, theme::ACCENT_GREEN),
                    egui::StrokeKind::Inside,
                );
            }

            // Playhead vertical line
            let row_play_x = row_time_to_x(state.sequence.current_time);
            painter.line_segment(
                [
                    Pos2::new(row_play_x, rect.top()),
                    Pos2::new(row_play_x, rect.bottom()),
                ],
                Stroke::new(2.0, theme::DANGER_RED),
            );

            // Hover tooltip showing full event details even when adjacent labels are collapsed to avoid overlap
            if let Some(hp) = response.hover_pos() {
                if let Some(ev_id) = find_hit_event(hp)
                    && let Some(ev) = seq_doc.events.iter().find(|e| e.id == ev_id)
                {
                    let f = time_to_frame(ev.time, fps);
                    let tip = format!(
                        "[{}] {}\nTime: {:.2}s (frame {f})",
                        ev.kind.kind_tag(),
                        ev.display_label(),
                        ev.time
                    );
                    let _ = response.on_hover_text_at_pointer(tip);
                } else if let Some(cut_id) = find_hit_cut(hp)
                    && let Some(cut) = seq_doc.cuts.iter().find(|c| c.id == cut_id)
                {
                    let cname = seq_doc
                        .camera(cut.camera_id)
                        .map(|c| c.name.as_str())
                        .unwrap_or("Camera");
                    let tip = format!(
                        "Camera Cut: {cname}\nRange: {:.2}s .. {:.2}s (blend {:.2}s)",
                        cut.start, cut.end, cut.blend_s
                    );
                    let _ = response.on_hover_text_at_pointer(tip);
                } else if let Some((clip_id, _)) = find_hit_audio_clip(hp)
                    && let Some(clip) = state.sequence.audio_clip_by_id(clip_id)
                {
                    let src = clip.effective_source();
                    let dur_s = clip.effective_duration(
                        state.waveform_for_clip(clip).map(|w| w.duration_secs),
                    );
                    let tip = format!(
                        "[{}] {}\nSource: {}\nStart: {:.2}s | Dur: {:.2}s | Vol: {:.0}% | Pitch: {:.2}x\nDrag body to move · Drag edges to trim · Right-click for options",
                        src.source_badge(),
                        clip.name,
                        src.display_label(),
                        clip.start_time,
                        dur_s,
                        clip.volume * 100.0,
                        clip.pitch
                    );
                    let _ = response.on_hover_text_at_pointer(tip);
                }
            }
        });

    if seq_doc_dirty {
        seq_doc.write_to(&mut state.sequence);
    }
}

/// Computes horizontal label visibility for sorted event markers so adjacent labels
/// never overlap each other or overflow past `track_right`.
/// Returns `Some(clip_right_x)` when the label at `label_left_x` with measured `label_width`
/// fits without overlapping `last_label_right_x`, updating `last_label_right_x`.
fn place_event_label(
    label_left_x: f32,
    label_width: f32,
    track_right: f32,
    last_label_right_x: &mut f32,
) -> Option<f32> {
    const MIN_GAP: f32 = 6.0;
    const MIN_VISIBLE_W: f32 = 18.0;
    if label_left_x < *last_label_right_x + MIN_GAP {
        return None;
    }
    let avail = track_right - label_left_x;
    if avail < MIN_VISIBLE_W {
        return None;
    }
    let clip_right = label_left_x + label_width.min(avail);
    *last_label_right_x = clip_right;
    Some(clip_right)
}

fn sync_selection_from_track(state: &mut StudioState, track: DopeTrackId) {
    match track {
        DopeTrackId::Camera | DopeTrackId::CameraCut => {
            state.dope_sheet.active_env_channel = None;
            state.selection = Selection::DirectorCamera;
        }
        DopeTrackId::Env(env_id) => {
            state.dope_sheet.active_env_channel = Some(env_id);
        }
        DopeTrackId::ActorRootPos(actor) => {
            state.dope_sheet.active_env_channel = None;
            state.selection = Selection::ActorBone {
                actor,
                bone: BoneId::Root,
            };
        }
        DopeTrackId::ActorBoneRot { actor, bone } | DopeTrackId::LimbBend { actor, bone } => {
            state.dope_sheet.active_env_channel = None;
            state.selection = Selection::ActorBone { actor, bone };
        }
        DopeTrackId::IkTarget { actor, bone } => {
            state.dope_sheet.active_env_channel = None;
            state.selection = Selection::IkTarget { actor, bone };
        }
        DopeTrackId::Event | DopeTrackId::Audio(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_timeline::CameraTrack;

    #[test]
    fn dope_sheet_retime_events_and_cuts() {
        let mut doc = SequencerDoc::default();
        let cam_id = doc.add_camera("CamA", CameraTrack::default(), 50.0);
        let cut_id = doc.add_cut(cam_id, 1.0, 2.5, 0.2);
        let ev1 = doc.add_event(
            0.5,
            SequencerEventKind::FireLogicEvent {
                name: "intro_cue".into(),
            },
            "Cue 1",
        );
        let ev2 = doc.add_event(
            3.0,
            SequencerEventKind::Subtitle {
                speaker: "Elder".into(),
                text: "Hello".into(),
                seconds: 2.0,
            },
            "Sub 1",
        );

        let mut sel_ev = BTreeSet::new();
        sel_ev.insert(ev1);
        let mut sel_cuts = BTreeSet::new();
        sel_cuts.insert(cut_id);

        // Shift selected event & cut forward by +30 frames @ 60fps (+0.5s) within 6.0s duration
        let moved = retime_events_and_cuts(&mut doc, &sel_ev, &sel_cuts, 30, 60.0, 6.0);
        assert_eq!(moved, 2);

        let e1_after = doc.events.iter().find(|e| e.id == ev1).unwrap();
        let e2_after = doc.events.iter().find(|e| e.id == ev2).unwrap();
        assert!((e1_after.time - 1.0).abs() < 1e-6);
        // Unselected event unchanged
        assert!((e2_after.time - 3.0).abs() < 1e-6);

        let cut_after = doc.cuts.iter().find(|c| c.id == cut_id).unwrap();
        assert!((cut_after.start - 1.5).abs() < 1e-6);
        assert!((cut_after.end - 3.0).abs() < 1e-6);

        // Shifting far past duration clamps cleanly and preserves cut span
        let moved2 = retime_events_and_cuts(&mut doc, &sel_ev, &sel_cuts, 600, 60.0, 6.0);
        assert_eq!(moved2, 2);
        let cut_clamped = doc.cuts.iter().find(|c| c.id == cut_id).unwrap();
        assert!((cut_clamped.start - 4.5).abs() < 1e-6);
        assert!((cut_clamped.end - 6.0).abs() < 1e-6);
        let e1_clamped = doc.events.iter().find(|e| e.id == ev1).unwrap();
        assert!((e1_clamped.time - 6.0).abs() < 1e-6);
    }

    #[test]
    fn dope_sheet_env_and_limb_bend_key_retime_roundtrip() {
        let mut seq = Sequence::demo();
        let mut doc = SequencerDoc::default();
        doc.env.fade.set_key(1.0, 0.75, Interpolation::Linear);
        doc.write_to(&mut seq);

        let mut sel = BTreeSet::new();
        sel.insert(DopeKeyRef {
            track: DopeTrackId::Env(EnvChannelId::Fade),
            frame: 60,
        });
        let retimed = retime_selected_keys(&mut seq, &sel, 30);
        assert!(retimed.contains(&DopeKeyRef {
            track: DopeTrackId::Env(EnvChannelId::Fade),
            frame: 90,
        }));
        let reloaded = SequencerDoc::from_sequence(&seq);
        assert_eq!(reloaded.env.fade.keys.len(), 1);
        assert!((reloaded.env.fade.keys[0].time - 1.5).abs() < 1e-4);
        assert!((reloaded.env.fade.keys[0].value - 0.75).abs() < 1e-4);
    }

    #[test]
    fn dope_sheet_event_label_collision_avoids_overlap() {
        let mut last_right = f32::NEG_INFINITY;
        // First event label at x=100, width=110 -> placed [100..210]
        assert_eq!(place_event_label(100.0, 110.0, 400.0, &mut last_right), Some(210.0));
        // Closely adjacent second event label at x=116 -> skipped to avoid overlap
        assert_eq!(place_event_label(116.0, 120.0, 400.0, &mut last_right), None);
        // Third event label past last_right + gap -> placed and clamped to track_right
        assert_eq!(place_event_label(220.0, 240.0, 400.0, &mut last_right), Some(400.0));
        // Fourth label past track_right -> skipped
        assert_eq!(place_event_label(392.0, 50.0, 400.0, &mut last_right), None);
    }
}
