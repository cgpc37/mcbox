//! Animation Dope Sheet: collapsible per-actor & per-bone rows, Director Camera row,
//! frame ruler with named markers (`M`), Blender-style playback range Start/End shading,
//! click/shift/box selection, drag-to-retime (frame-snapped), Ctrl+C/V, Delete, and WAV waveform lane.

use super::theme;
use super::{Selection, StudioState};
use crate::audio_waveform::{AudioWaveform, generate_demo_wav};
use egui::{Align2, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, Vec2};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;
use studio_timeline::{
    AudioTrackClip, BoneId, CameraPose, Channel, Interpolation, Keyframe, Sequence, Vec3Track,
};

/// A named timeline marker persisted in `sequence.extensions["markers"]`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineMarker {
    pub id: u64,
    pub frame: u32,
    pub name: String,
}

/// Identifies a single keyframeable row in the Dope Sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DopeTrackId {
    Camera,
    ActorRootPos(usize),
    ActorBoneRot { actor: usize, bone: BoneId },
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

/// Interactive state for the Dope Sheet panel.
#[derive(Clone, Debug, Default)]
pub struct DopeSheetState {
    pub collapsed_actors: BTreeSet<usize>,
    pub selected_keys: BTreeSet<DopeKeyRef>,
    pub clipboard: KeyClipboard,
    pub show_all_bones: bool,
    pub box_select_start: Option<Pos2>,
    pub box_select_current: Option<Pos2>,
    pub drag_retime_start_x: Option<f32>,
    pub drag_retime_delta_frames: i32,
    pub renaming_marker_id: Option<u64>,
    pub rename_marker_buf: String,
    pub next_marker_id: u64,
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
        DopeTrackId::ActorRootPos(actor) => {
            let rig = seq.actors.get(actor)?;
            Some(capture_vec3_track(&rig.root_position, t, eps))
        }
        DopeTrackId::ActorBoneRot { actor, bone } => {
            let rig = seq.actors.get(actor)?;
            let tr = rig.bone_rotations_deg.get(&bone)?;
            Some(capture_vec3_track(tr, t, eps))
        }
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

fn write_track_value(seq: &mut Sequence, track: DopeTrackId, frame: u32, payload: &CopiedTrackValue) {
    let time = frame_to_time(frame, seq.fps);
    match (track, payload) {
        (DopeTrackId::Camera, CopiedTrackValue::Camera { pose, interp }) => {
            seq.camera.set_key(time, *pose, *interp);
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
    }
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
        let dest_frame = (target_frame as i64 + entry.frame_offset as i64).clamp(0, max_frame) as u32;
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

enum DopeRow {
    Camera {
        frames: Vec<u32>,
    },
    ActorHeader {
        actor: usize,
        name: String,
        collapsed: bool,
        summary_frames: Vec<u32>,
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
}

pub fn draw_dope_sheet(state: &mut StudioState, ui: &mut egui::Ui) {
    let total_frames = state.sequence.total_frames().max(1);
    // Keep playback range valid if sequence duration changed
    if state.play_range.1 == 0 || state.play_range.1 > total_frames {
        state.play_range.1 = total_frames;
    }
    if state.play_range.0 > state.play_range.1 {
        state.play_range.0 = 0;
    }

    // Dope sheet keyboard shortcuts (Ctrl+C, Ctrl+V, Delete/Backspace, M marker) when not editing text
    if !ui.ctx().egui_wants_keyboard_input() && state.play_session.is_none() {
        let (copy, paste, del, add_marker) = ui.input(|i| {
            (
                i.modifiers.ctrl && i.key_pressed(Key::C),
                i.modifiers.ctrl && i.key_pressed(Key::V),
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                !i.modifiers.ctrl && !i.modifiers.alt && i.key_pressed(Key::M),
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
            let pasted = paste_keys_at_frame(&mut state.sequence, &state.dope_sheet.clipboard, cur_f);
            state.status_message = format!("Pasted {} keyframes at frame {cur_f}", pasted.len());
            state.dope_sheet.selected_keys = pasted;
        }
        if del && !state.dope_sheet.selected_keys.is_empty() {
            let removed = delete_selected_keys(&mut state.sequence, &state.dope_sheet.selected_keys);
            state.dope_sheet.selected_keys.clear();
            if removed > 0 {
                state.status_message = format!("Deleted {removed} keyframes");
            }
        }
        if add_marker {
            state.add_marker_at_playhead();
        }
    }

    // Top control strip inside the Dope Sheet panel
    ui.horizontal(|ui| {
        ui.strong(&state.sequence.name);
        ui.separator();
        ui.checkbox(&mut state.sequence.looping, "Loop");
        ui.add(
            egui::Slider::new(&mut state.sequence.time_scale, 0.1..=4.0)
                .logarithmic(true)
                .custom_formatter(|v, _| format!("{v:.2}x"))
                .text("Speed"),
        );
        ui.separator();
        ui.label("Range:");
        let mut r_start = state.play_range.0;
        let mut r_end = state.play_range.1;
        if ui
            .add(
                egui::DragValue::new(&mut r_start)
                    .range(0..=r_end)
                    .prefix("In "),
            )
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
            .changed()
        {
            state.play_range.1 = r_end.clamp(state.play_range.0, total_frames);
        }
        ui.separator();
        if ui
            .small_button("+ Marker (M)")
            .on_hover_text("Add a named marker at the current frame (M); double-click marker flag to rename")
            .clicked()
        {
            state.add_marker_at_playhead();
        }
        ui.checkbox(&mut state.dope_sheet.show_all_bones, "All Bones");

        // Audio WAV controls right-aligned cleanly
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .small_button("Demo Beat")
                .on_hover_text("Generate a 120 BPM demo WAV (.local/demo_beat.wav)")
                .clicked()
            {
                let p = PathBuf::from(".local/demo_beat.wav");
                let dur_s = state.sequence.duration as f32;
                match generate_demo_wav(&p, dur_s).and_then(|()| AudioWaveform::load_wav(&p, 256)) {
                    Ok(wf) => {
                        let key = p.display().to_string();
                        state.audio_path_input = key.clone();
                        state.cached_waveforms.insert(key.clone(), wf);
                        state.sequence.audio_clips.clear();
                        state.sequence.audio_clips.push(AudioTrackClip {
                            name: "demo_beat.wav".to_string(),
                            path: key,
                            start_time: 0.0,
                            volume: 1.0,
                        });
                        state.status_message = "Demo Beat WAV generated and synced".to_string();
                    }
                    Err(e) => state.status_message = format!("WAV error: {e}"),
                }
            }
            if ui
                .small_button("Load WAV")
                .on_hover_text("Load WAV audio waveform for timeline sync & MP4 export")
                .clicked()
            {
                let p = PathBuf::from(state.audio_path_input.trim());
                match AudioWaveform::load_wav(&p, 256) {
                    Ok(wf) => {
                        let name = p
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "audio.wav".to_string());
                        let key = p.display().to_string();
                        state.cached_waveforms.insert(key.clone(), wf);
                        state.sequence.audio_clips.clear();
                        state.sequence.audio_clips.push(AudioTrackClip {
                            name: name.clone(),
                            path: key,
                            start_time: 0.0,
                            volume: 1.0,
                        });
                        state.status_message = format!("Loaded WAV: {name}");
                    }
                    Err(e) => state.status_message = format!("WAV error: {e}"),
                }
            }
            ui.add(
                egui::TextEdit::singleline(&mut state.audio_path_input)
                    .desired_width(110.0)
                    .hint_text("audio.wav"),
            );
        });
    });

    // Inline marker rename bar when a marker was double-clicked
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

    ui.separator();

    // Lazy-load waveform cache for any audio clips loaded from `.mcstudio.json`
    for clip in &state.sequence.audio_clips {
        if !state.cached_waveforms.contains_key(&clip.path)
            && let Ok(wf) = AudioWaveform::load_wav(std::path::Path::new(&clip.path), 256)
        {
            state.cached_waveforms.insert(clip.path.clone(), wf);
        }
    }

    // Build visible rows
    let fps = state.sequence.fps.max(1.0);
    let mut rows: Vec<DopeRow> = Vec::new();
    rows.push(DopeRow::Camera {
        frames: camera_key_frames(&state.sequence),
    });

    for (actor_idx, rig) in state.sequence.actors.iter().enumerate() {
        let collapsed = state.dope_sheet.collapsed_actors.contains(&actor_idx);
        let root_frames = vec3_key_frames(&rig.root_position, fps);
        let mut summary: BTreeSet<u32> = root_frames.iter().copied().collect();
        for bone in BoneId::ALL {
            if let Some(tr) = rig.bone_rotations_deg.get(&bone) {
                for f in vec3_key_frames(tr, fps) {
                    summary.insert(f);
                }
            }
        }
        rows.push(DopeRow::ActorHeader {
            actor: actor_idx,
            name: rig.name.clone(),
            collapsed,
            summary_frames: summary.into_iter().collect(),
        });

        if !collapsed {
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
            }
        }
    }

    let label_w = 166.0f32;
    let ruler_h = 26.0f32;
    let row_h = 22.0f32;
    let audio_h = if state.sequence.audio_clips.is_empty() {
        0.0
    } else {
        34.0
    };
    let avail_w = ui.available_width().max(300.0);
    let track_w = (avail_w - label_w - 22.0).max(80.0);
    let px_per_frame = track_w / total_frames as f32;

    // 1. Frame Ruler + Markers bar (pinned above the scrolling rows!)
    let (ruler_rect, ruler_resp) =
        ui.allocate_exact_size(Vec2::new(avail_w, ruler_h), Sense::click_and_drag());
    let track_left = ruler_rect.left() + label_w;
    let frame_to_x = |frame: u32| track_left + (frame as f32 / total_frames as f32) * track_w;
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

    // Adaptive ruler tick spacing so frame numbers never collide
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
        let is_major = f % major_step == 0;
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
        if minor_step == 0 {
            break;
        }
    }

    // Range boundary handles on ruler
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

    // Draw named markers on ruler + handle double-click rename / right-click delete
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
    let play_x = track_left
        + (state.sequence.current_time / state.sequence.duration.max(0.001)) as f32 * track_w;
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

    // 2. Scrollable Dope Sheet Rows + Audio Track
    let total_h = (row_h * rows.len() as f32 + audio_h + 10.0).max(80.0);
    egui::ScrollArea::vertical()
        .id_salt("dope_sheet_rows_scroll")
        .show(ui, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(Vec2::new(avail_w, total_h), Sense::click_and_drag());
            let row_track_left = rect.left() + label_w;
            let row_frame_to_x =
                |frame: u32| row_track_left + (frame as f32 / total_frames as f32) * track_w;

            // Collect screen positions of all interactive keyframe diamonds for hit-testing & box select
            let mut key_hits: Vec<(DopeKeyRef, Pos2, Color32)> = Vec::new();
            let mut toggle_actor: Option<usize> = None;

            let painter = ui.painter();
            painter.rect_filled(rect, 3.0, Color32::from_rgb(22, 24, 29));

            // Subtle vertical grid lines aligned to ruler major ticks
            let mut gf = 0u32;
            while gf <= total_frames {
                let gx = row_frame_to_x(gf);
                painter.line_segment(
                    [Pos2::new(gx, rect.top()), Pos2::new(gx, rect.bottom())],
                    Stroke::new(1.0, Color32::from_rgb(31, 35, 42)),
                );
                gf = gf.saturating_add(major_step);
            }

            // Draw rows
            for (idx, row) in rows.iter().enumerate() {
                let y0 = rect.top() + idx as f32 * row_h + 2.0;
                let cy = y0 + row_h * 0.5;
                let row_rect = Rect::from_min_size(
                    Pos2::new(rect.left(), y0),
                    Vec2::new(rect.width(), row_h - 1.0),
                );
                let label_rect =
                    Rect::from_min_size(Pos2::new(rect.left(), y0), Vec2::new(label_w, row_h));

                let is_header = matches!(row, DopeRow::ActorHeader { .. });
                let bg = if is_header {
                    Color32::from_rgb(34, 38, 46)
                } else if idx % 2 == 1 {
                    Color32::from_rgb(26, 29, 35)
                } else {
                    Color32::TRANSPARENT
                };
                if bg != Color32::TRANSPARENT {
                    painter.rect_filled(row_rect, 2.0, bg);
                }

                match row {
                    DopeRow::Camera { frames } => {
                        let sel_row = state.selection == Selection::DirectorCamera;
                        painter.text(
                            Pos2::new(rect.left() + 8.0, cy),
                            Align2::LEFT_CENTER,
                            "Director Camera",
                            FontId::proportional(11.5),
                            if sel_row { theme::AMBER } else { theme::TEXT_PRIMARY },
                        );
                        if response.clicked()
                            && let Some(p) = response.interact_pointer_pos()
                            && label_rect.contains(p)
                        {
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
                    DopeRow::ActorHeader {
                        actor,
                        name,
                        collapsed,
                        summary_frames,
                    } => {
                        let arrow = if *collapsed { ">" } else { "v" };
                        painter.text(
                            Pos2::new(rect.left() + 8.0, cy),
                            Align2::LEFT_CENTER,
                            format!("{arrow} {name}"),
                            FontId::proportional(11.5),
                            theme::TEXT_PRIMARY,
                        );
                        if response.clicked_by(egui::PointerButton::Primary)
                            && let Some(p) = response.interact_pointer_pos()
                            && label_rect.contains(p)
                        {
                            toggle_actor = Some(*actor);
                        }
                        // Summary dots on actor header row
                        let summary_col = Color32::from_rgb(138, 152, 170);
                        for &kf in summary_frames {
                            let sx = row_frame_to_x(kf);
                            painter.circle_filled(Pos2::new(sx, cy), 2.8, summary_col);
                        }
                    }
                    DopeRow::ActorRootPos { actor, frames } => {
                        let sel_row = matches!(
                            state.selection,
                            Selection::ActorBone { actor: a, bone: BoneId::Root } if a == *actor
                        );
                        painter.text(
                            Pos2::new(rect.left() + 20.0, cy),
                            Align2::LEFT_CENTER,
                            "Root Position",
                            FontId::proportional(11.0),
                            if sel_row { theme::CYAN } else { theme::TEXT_SECONDARY },
                        );
                        if response.clicked()
                            && let Some(p) = response.interact_pointer_pos()
                            && label_rect.contains(p)
                        {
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
                        let sel_row = matches!(
                            state.selection,
                            Selection::ActorBone { actor: a, bone: b } if a == *actor && b == *bone
                        );
                        painter.text(
                            Pos2::new(rect.left() + 20.0, cy),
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
                }
            }

            if let Some(a) = toggle_actor {
                if !state.dope_sheet.collapsed_actors.remove(&a) {
                    state.dope_sheet.collapsed_actors.insert(a);
                }
            }

            // Label / track column divider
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

            // Keyframe pointer interactions: click, Shift+click, drag-to-retime, box select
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

            if response.clicked_by(egui::PointerButton::Primary)
                && let Some(pos) = response.interact_pointer_pos()
                && pos.x >= row_track_left
            {
                if let Some(hit) = find_hit_key(pos) {
                    if shift {
                        if !state.dope_sheet.selected_keys.remove(&hit) {
                            state.dope_sheet.selected_keys.insert(hit);
                        }
                    } else {
                        state.dope_sheet.selected_keys.clear();
                        state.dope_sheet.selected_keys.insert(hit);
                    }
                    sync_selection_from_track(state, hit.track);
                } else {
                    if !shift {
                        state.dope_sheet.selected_keys.clear();
                    }
                    let target_f = x_to_frame(pos.x);
                    state.sequence.current_time =
                        frame_to_time(target_f, fps).min(state.sequence.duration);
                    state.sequence.playing = false;
                }
            }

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
                    state.dope_sheet.box_select_start = None;
                } else {
                    state.dope_sheet.box_select_start = Some(pos);
                    state.dope_sheet.box_select_current = Some(pos);
                    state.dope_sheet.drag_retime_start_x = None;
                }
            }

            if response.dragged_by(egui::PointerButton::Primary)
                && let Some(pos) = response.interact_pointer_pos()
            {
                if let Some(start_x) = state.dope_sheet.drag_retime_start_x {
                    state.dope_sheet.drag_retime_delta_frames =
                        ((pos.x - start_x) / px_per_frame.max(0.1)).round() as i32;
                } else if state.dope_sheet.box_select_start.is_some() {
                    state.dope_sheet.box_select_current = Some(pos);
                }
            }

            if response.drag_stopped() {
                if state.dope_sheet.drag_retime_start_x.take().is_some() {
                    let delta = state.dope_sheet.drag_retime_delta_frames;
                    state.dope_sheet.drag_retime_delta_frames = 0;
                    if delta != 0 {
                        let next_sel = retime_selected_keys(
                            &mut state.sequence,
                            &state.dope_sheet.selected_keys,
                            delta,
                        );
                        state.status_message = format!(
                            "Retimed {} keyframes by {:+}f",
                            next_sel.len(),
                            delta
                        );
                        state.dope_sheet.selected_keys = next_sel;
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
                        }
                        for (kref, kp, _) in &key_hits {
                            if sel_rect.contains(*kp) {
                                state.dope_sheet.selected_keys.insert(*kref);
                            }
                        }
                    }
                }
            }

            // Paint all keyframe diamonds (offset selected keys during live retime drag)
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

            // Live retime delta pill
            if state.dope_sheet.drag_retime_start_x.is_some()
                && state.dope_sheet.drag_retime_delta_frames != 0
                && let Some(mp) = ui.input(|i| i.pointer.hover_pos())
            {
                let label = format!("{:+}f", state.dope_sheet.drag_retime_delta_frames);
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

            // Audio Waveform Track Lane
            if let Some(clip) = state.sequence.audio_clips.first() {
                let dur = state.sequence.duration.max(0.001) as f32;
                let y0 = rect.top() + rows.len() as f32 * row_h + 6.0;
                let row_rect = Rect::from_min_size(
                    Pos2::new(rect.left(), y0),
                    Vec2::new(rect.width(), audio_h - 4.0),
                );
                painter.rect_filled(row_rect, 3.0, Color32::from_rgb(18, 34, 40));
                painter.text(
                    Pos2::new(rect.left() + 8.0, row_rect.center().y),
                    Align2::LEFT_CENTER,
                    format!("Audio: {}", clip.name),
                    FontId::proportional(11.0),
                    theme::CYAN,
                );
                if let Some(wf) = state.cached_waveforms.get(&clip.path) {
                    let clip_x0 = row_track_left + (clip.start_time as f32 / dur) * track_w;
                    let clip_w = ((wf.duration_secs as f32 / dur) * track_w).min(track_w);
                    let mid_y = row_rect.center().y;
                    let half_h = (row_rect.height() * 0.44).max(4.0);
                    let n = wf.peaks.len().max(1);
                    for (i, &peak) in wf.peaks.iter().enumerate() {
                        let x = clip_x0 + (i as f32 / n as f32) * clip_w;
                        if x > row_track_left + track_w {
                            break;
                        }
                        let h = (peak * half_h).max(1.0);
                        painter.line_segment(
                            [Pos2::new(x, mid_y - h), Pos2::new(x, mid_y + h)],
                            Stroke::new(1.3, theme::CYAN),
                        );
                    }
                }
            }

            // Playhead vertical line
            let row_play_x = row_track_left
                + (state.sequence.current_time / state.sequence.duration.max(0.001)) as f32
                    * track_w;
            painter.line_segment(
                [
                    Pos2::new(row_play_x, rect.top()),
                    Pos2::new(row_play_x, rect.bottom()),
                ],
                Stroke::new(2.0, theme::DANGER_RED),
            );
        });
}

fn sync_selection_from_track(state: &mut StudioState, track: DopeTrackId) {
    match track {
        DopeTrackId::Camera => state.selection = Selection::DirectorCamera,
        DopeTrackId::ActorRootPos(actor) => {
            state.selection = Selection::ActorBone {
                actor,
                bone: BoneId::Root,
            };
        }
        DopeTrackId::ActorBoneRot { actor, bone } => {
            state.selection = Selection::ActorBone { actor, bone };
        }
    }
}
