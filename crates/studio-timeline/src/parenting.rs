//! Zero-jump parenting, dynamic bone attachment constraints, and object transform tracks.
//!
//! Enables 1-click `"Grab with nearest hand"`, `"Release here"`, and Outliner drag-to-parent
//! workflows where props, items, and entities seamlessly switch between `World` space and any
//! actor's evaluated bone socket (including elbow/knee bends and 2-bone IK) with zero visual pop.

use crate::{BoneId, Interpolation, Sequence, Vec3Track};
use glam::{EulerRot, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// Converts Euler angles `(pitch_x, yaw_y, roll_z)` in degrees to a normalized quaternion
/// using the timeline's canonical `EulerRot::YXZ` rotation order (matching `RigTrack`).
pub fn euler_deg_to_quat(rot_deg: Vec3) -> Quat {
    Quat::from_euler(
        EulerRot::YXZ,
        rot_deg.y.to_radians(),
        rot_deg.x.to_radians(),
        rot_deg.z.to_radians(),
    )
    .normalize()
}

/// Converts a quaternion to Euler angles `(pitch_x, yaw_y, roll_z)` in degrees using the
/// timeline's canonical `EulerRot::YXZ` rotation order.
pub fn quat_to_euler_deg(q: Quat) -> Vec3 {
    let q = if q.is_finite() && q.length_squared() > 1e-12 {
        q.normalize()
    } else {
        Quat::IDENTITY
    };
    let (y, x, z) = q.to_euler(EulerRot::YXZ);
    Vec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees())
}

fn decompose_rigid_mat4(mat: Mat4) -> (Vec3, Vec3) {
    if !mat.is_finite() {
        return (Vec3::ZERO, Vec3::ZERO);
    }
    let (_scale, rot, pos) = mat.to_scale_rotation_translation();
    let pos = if pos.is_finite() { pos } else { Vec3::ZERO };
    (pos, quat_to_euler_deg(rot))
}

/// Computes the world-space `(position, rotation_deg)` from a parent attachment world matrix
/// and bone-local `(local_offset, local_rotation_deg)`.
pub fn local_to_world_attachment(
    parent_world_matrix: Mat4,
    local_offset: [f32; 3],
    local_rotation_deg: [f32; 3],
) -> (Vec3, Vec3) {
    let local_rot = euler_deg_to_quat(Vec3::from_array(local_rotation_deg));
    let local_mat = Mat4::from_rotation_translation(local_rot, Vec3::from_array(local_offset));
    let world_mat = parent_world_matrix * local_mat;
    decompose_rigid_mat4(world_mat)
}

/// Computes the bone-local `(local_offset, local_rotation_deg)` required to keep an object at
/// exact `(world_pos, world_rot_deg)` when attached to `parent_world_matrix`.
pub fn world_to_local_attachment(
    parent_world_matrix: Mat4,
    world_pos: Vec3,
    world_rot_deg: Vec3,
) -> Result<([f32; 3], [f32; 3]), String> {
    if !parent_world_matrix.is_finite() || parent_world_matrix.determinant().abs() < 1e-6 {
        return Err("Parent bone transform matrix is singular or non-finite".to_string());
    }
    let world_rot = euler_deg_to_quat(world_rot_deg);
    let world_mat = Mat4::from_rotation_translation(world_rot, world_pos);
    let local_mat = parent_world_matrix.inverse() * world_mat;
    let (local_pos, local_rot_deg) = decompose_rigid_mat4(local_mat);
    Ok((local_pos.to_array(), local_rot_deg.to_array()))
}

/// Parent space for a dynamic attachment constraint keyframe.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AttachmentTarget {
    /// Detached in world space (evaluated from `ObjectTransformTrack` / base transform).
    #[default]
    World,
    /// Rigidly attached to a named actor's bone attachment/hand socket.
    ActorBone { actor_name: String, bone: BoneId },
}

impl AttachmentTarget {
    pub fn is_world(&self) -> bool {
        matches!(self, Self::World)
    }

    pub fn is_attached(&self) -> bool {
        matches!(self, Self::ActorBone { .. })
    }

    pub fn actor_bone(&self) -> Option<(&str, BoneId)> {
        match self {
            Self::World => None,
            Self::ActorBone { actor_name, bone } => Some((actor_name.as_str(), *bone)),
        }
    }

    pub fn display_label(&self) -> String {
        match self {
            Self::World => "World".to_string(),
            Self::ActorBone { actor_name, bone } => format!("{actor_name} · {}", bone.label()),
        }
    }
}

/// A timed dynamic parenting switch (step-evaluated) storing the attachment target and
/// bone-local offset/rotation computed at the moment of attachment for zero visual pop.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParentConstraintKey {
    pub time_s: f32,
    pub target: AttachmentTarget,
    pub local_offset: [f32; 3],
    pub local_rotation_deg: [f32; 3],
}

/// Sorted list of dynamic parenting switches (`World` ↔ `ActorBone`) over continuous time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParentConstraintTrack {
    pub keys: Vec<ParentConstraintKey>,
}

impl ParentConstraintTrack {
    /// Timestamp matching / lookup tolerance in seconds.
    pub const TIME_EPSILON: f32 = 1e-4;

    /// Inserts or replaces a keyframe within [`Self::TIME_EPSILON`] seconds of `key.time_s`,
    /// keeping `self.keys` sorted ascending by `time_s`.
    pub fn upsert_key(&mut self, mut key: ParentConstraintKey) {
        key.time_s = key.time_s.max(0.0);
        if let Some(existing) = self
            .keys
            .iter_mut()
            .find(|k| (k.time_s - key.time_s).abs() <= Self::TIME_EPSILON)
        {
            *existing = key;
        } else {
            self.keys.push(key);
        }
        self.keys.sort_by(|a, b| a.time_s.total_cmp(&b.time_s));
    }

    /// Removes any keyframe within [`Self::TIME_EPSILON`] seconds of `time_s`.
    pub fn remove_key_at(&mut self, time_s: f32) -> bool {
        let before = self.keys.len();
        self.keys
            .retain(|k| (k.time_s - time_s).abs() > Self::TIME_EPSILON);
        self.keys.len() != before
    }

    /// Returns the latest constraint key active at `time_s` (`k.time_s <= time_s + 1e-4`).
    pub fn active_key(&self, time_s: f32) -> Option<&ParentConstraintKey> {
        self.keys
            .iter()
            .filter(|k| k.time_s <= time_s + Self::TIME_EPSILON)
            .max_by(|a, b| a.time_s.total_cmp(&b.time_s))
    }

    /// Returns a mutable reference to the latest constraint key active at `time_s`.
    pub fn active_key_mut(&mut self, time_s: f32) -> Option<&mut ParentConstraintKey> {
        self.keys
            .iter_mut()
            .filter(|k| k.time_s <= time_s + Self::TIME_EPSILON)
            .max_by(|a, b| a.time_s.total_cmp(&b.time_s))
    }

    /// Returns the active [`AttachmentTarget`] at `time_s` (defaults to [`AttachmentTarget::World`]).
    pub fn active_target(&self, time_s: f32) -> AttachmentTarget {
        self.active_key(time_s)
            .map(|k| k.target.clone())
            .unwrap_or(AttachmentTarget::World)
    }

    /// Returns `true` if the object is attached to an actor bone at `time_s`.
    pub fn is_attached_at(&self, time_s: f32) -> bool {
        self.active_target(time_s).is_attached()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn clear(&mut self) {
        self.keys.clear();
    }

    /// Returns all sorted constraint switch timestamps in seconds.
    pub fn key_times(&self) -> Vec<f32> {
        let mut times: Vec<f32> = self.keys.iter().map(|k| k.time_s).collect();
        times.sort_by(|a, b| a.total_cmp(b));
        times
    }
}

/// Keyframed world-space position & Euler rotation (`YXZ` degrees) track for a scene object/prop.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ObjectTransformTrack {
    #[serde(default)]
    pub position: Vec3Track,
    #[serde(default)]
    pub rotation_deg: Vec3Track,
}

impl ObjectTransformTrack {
    pub fn is_empty(&self) -> bool {
        self.position.is_empty() && self.rotation_deg.is_empty()
    }

    /// Samples the world-space `(position, rotation_deg)` at `time_s`, falling back to
    /// `(fallback_pos, fallback_rot_deg)` for any empty channel.
    pub fn sample(&self, time_s: f32, fallback_pos: Vec3, fallback_rot_deg: Vec3) -> (Vec3, Vec3) {
        let t = f64::from(time_s);
        (
            self.position.sample(t, fallback_pos),
            self.rotation_deg.sample(t, fallback_rot_deg),
        )
    }

    /// Inserts or replaces position and rotation keyframes at `time_s` with `interp`.
    pub fn insert_key(&mut self, time_s: f32, pos: Vec3, rot_deg: Vec3, interp: Interpolation) {
        let t = f64::from(time_s.max(0.0));
        self.position.set_key(t, pos, interp);
        self.rotation_deg.set_key(t, rot_deg, interp);
    }

    /// Removes any position/rotation keys within `1e-4`s of `time_s`.
    pub fn remove_key_at(&mut self, time_s: f32) -> bool {
        let t = f64::from(time_s);
        let eps = f64::from(ParentConstraintTrack::TIME_EPSILON);
        let rp = self.position.remove_key_near(t, eps);
        let rr = self.rotation_deg.remove_key_near(t, eps);
        rp || rr
    }

    /// Returns all unique sorted keyframe timestamps in seconds across position & rotation.
    pub fn key_times(&self) -> Vec<f32> {
        let mut times = self.position.key_times();
        times.extend(self.rotation_deg.key_times());
        times.sort_by(|a, b| a.total_cmp(b));
        times.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
        times.into_iter().map(|t| t as f32).collect()
    }
}

/// Evaluates an object's world-space `(position, rotation_deg)` at `time_s`, combining its
/// `ObjectTransformTrack` with its dynamic `ParentConstraintTrack` against `sequence`.
///
/// When attached to `AttachmentTarget::ActorBone { actor_name, bone }`, attaches relative to
/// [`Sequence::evaluate_hand_socket_world_matrix`] (which follows elbow/knee bends and 2-bone IK).
/// If the target is `World`, no key is active, or the referenced actor no longer exists,
/// falls back to sampling `transform_track` with `(base_pos, base_rot_deg)`.
pub fn evaluate_attached_transform(
    base_pos: Vec3,
    base_rot_deg: Vec3,
    transform_track: &ObjectTransformTrack,
    parent_track: &ParentConstraintTrack,
    sequence: &Sequence,
    time_s: f32,
) -> (Vec3, Vec3) {
    if let Some(key) = parent_track.active_key(time_s) {
        match &key.target {
            AttachmentTarget::ActorBone { actor_name, bone } => {
                if let Some(bone_mat) =
                    sequence.evaluate_hand_socket_world_matrix(actor_name, *bone, time_s)
                {
                    return local_to_world_attachment(
                        bone_mat,
                        key.local_offset,
                        key.local_rotation_deg,
                    );
                }
            }
            AttachmentTarget::World => {
                // Clamp sample time up to key.time_s when time_s falls inside the `1e-4`
                // lookahead epsilon just before a World release key, preventing any 100µs
                // glitch back to the pre-release World keyframe.
                let sample_t = time_s.max(key.time_s);
                return transform_track.sample(sample_t, base_pos, base_rot_deg);
            }
        }
    }
    transform_track.sample(time_s, base_pos, base_rot_deg)
}

/// Finds the start timestamp of the contiguous `ActorBone` attachment span active at `time_s`.
fn attachment_span_start(parent_track: &ParentConstraintTrack, time_s: f32) -> Option<f32> {
    let mut sorted: Vec<&ParentConstraintKey> = parent_track
        .keys
        .iter()
        .filter(|k| k.time_s <= time_s + ParentConstraintTrack::TIME_EPSILON)
        .collect();
    sorted.sort_by(|a, b| a.time_s.total_cmp(&b.time_s));
    let last = sorted.last()?;
    if !last.target.is_attached() {
        return None;
    }
    let mut start_idx = sorted.len() - 1;
    while start_idx > 0 && sorted[start_idx - 1].target.is_attached() {
        start_idx -= 1;
    }
    Some(sorted[start_idx].time_s)
}

/// Ensures any world-transform keyframe immediately preceding `before_time_s` (within
/// `[from_time_s, before_time_s)`) uses `Interpolation::Constant` so the detached/attached
/// interval never linearly interpolates into a freshly placed release keyframe.
fn hold_previous_keys_constant(
    transform_track: &mut ObjectTransformTrack,
    from_time_s: f32,
    before_time_s: f32,
) {
    let lo = f64::from(from_time_s) - 1e-4;
    let hi = f64::from(before_time_s) - 1e-4;
    for ch in [
        &mut transform_track.position.x,
        &mut transform_track.position.y,
        &mut transform_track.position.z,
        &mut transform_track.rotation_deg.x,
        &mut transform_track.rotation_deg.y,
        &mut transform_track.rotation_deg.z,
    ] {
        for key in &mut ch.keys {
            if key.time >= lo && key.time <= hi {
                key.interpolation = Interpolation::Constant;
            }
        }
    }
}

/// Attaches an object to `actor_name`'s `bone` socket at `time_s` with zero visual pop.
///
/// - Evaluates the object's exact current world `(pos, rot_deg)` at `time_s`.
/// - When transitioning from `World` space, anchors a `Constant` (Step) keyframe in
///   `transform_track` at `time_s` so scrubbing prior to `time_s` preserves its pre-grab
///   position/motion without drifting toward any later release keyframe.
/// - Computes `local_mat = bone_world_mat.inverse() * world_mat` and inserts the
///   [`ParentConstraintKey`] at `time_s`.
/// - Returns the preserved world `(pos, rot_deg)`.
#[allow(clippy::too_many_arguments)]
pub fn grab_with_bone(
    base_pos: Vec3,
    base_rot_deg: Vec3,
    transform_track: &mut ObjectTransformTrack,
    parent_track: &mut ParentConstraintTrack,
    sequence: &Sequence,
    time_s: f32,
    actor_name: String,
    bone: BoneId,
) -> Result<(Vec3, Vec3), String> {
    let time_s = time_s.max(0.0);
    let bone_world_mat = sequence
        .evaluate_hand_socket_world_matrix(&actor_name, bone, time_s)
        .ok_or_else(|| format!("Actor '{actor_name}' not found in sequence"))?;

    let was_attached = parent_track.is_attached_at(time_s);
    let (world_pos, world_rot_deg) = evaluate_attached_transform(
        base_pos,
        base_rot_deg,
        transform_track,
        parent_track,
        sequence,
        time_s,
    );

    if !was_attached {
        // Anchor a Step key at `time_s` so scrubbing `[0..time_s)` preserves the pickup spot /
        // prior world motion and never interpolates across the attached interval.
        transform_track.insert_key(time_s, world_pos, world_rot_deg, Interpolation::Constant);
    }

    let (local_offset, local_rotation_deg) =
        world_to_local_attachment(bone_world_mat, world_pos, world_rot_deg)?;

    parent_track.upsert_key(ParentConstraintKey {
        time_s,
        target: AttachmentTarget::ActorBone { actor_name, bone },
        local_offset,
        local_rotation_deg,
    });

    Ok((world_pos, world_rot_deg))
}

/// Finds the closest actor hand (`RightArm` or `LeftArm`) to the object's current world position
/// at `time_s` via [`Sequence::find_nearest_hand`] and attaches with zero visual pop.
///
/// Returns `(actor_name, bone)` for the chosen hand.
pub fn grab_with_nearest_hand(
    base_pos: Vec3,
    base_rot_deg: Vec3,
    transform_track: &mut ObjectTransformTrack,
    parent_track: &mut ParentConstraintTrack,
    sequence: &Sequence,
    time_s: f32,
) -> Result<(String, BoneId), String> {
    let time_s = time_s.max(0.0);
    let (world_pos, _world_rot_deg) = evaluate_attached_transform(
        base_pos,
        base_rot_deg,
        transform_track,
        parent_track,
        sequence,
        time_s,
    );

    let (actor_name, bone, _bone_mat, _socket_pos, _dist) = sequence
        .find_nearest_hand(world_pos, time_s)
        .ok_or_else(|| "No actors with hands available in sequence".to_string())?;

    grab_with_bone(
        base_pos,
        base_rot_deg,
        transform_track,
        parent_track,
        sequence,
        time_s,
        actor_name.clone(),
        bone,
    )?;

    Ok((actor_name, bone))
}

/// Detaches an attached object back to `World` space at `time_s` with zero visual pop.
///
/// - Evaluates the exact current world `(pos, rot_deg)` at `time_s` while attached.
/// - Preserves pre-grab world positions by ensuring a `Constant` (Step) anchor exists at the
///   start of the attachment span before writing the release keyframe.
/// - Inserts a `World` [`ParentConstraintKey`] and a `Constant` (Step) transform keyframe at
///   `time_s`, updates `*base_pos` / `*base_rot_deg` to the release pose, and returns it.
pub fn release_here(
    base_pos: &mut Vec3,
    base_rot_deg: &mut Vec3,
    transform_track: &mut ObjectTransformTrack,
    parent_track: &mut ParentConstraintTrack,
    sequence: &Sequence,
    time_s: f32,
) -> Result<(Vec3, Vec3), String> {
    let time_s = time_s.max(0.0);
    let Some(span_start) = attachment_span_start(parent_track, time_s) else {
        return Err("Object is not attached to an actor bone at this time".to_string());
    };

    let orig_base_pos = *base_pos;
    let orig_base_rot = *base_rot_deg;

    // 1. Evaluate exact world pose while still attached.
    let (release_pos, release_rot_deg) = evaluate_attached_transform(
        orig_base_pos,
        orig_base_rot,
        transform_track,
        parent_track,
        sequence,
        time_s,
    );

    // 2. Ensure the pre-grab world pose is safely Step-anchored before inserting the release key,
    //    so scrubbing `[0..grab)` never drifts toward the release position even if `transform_track`
    //    was previously empty or had a Linear key at/before `span_start`.
    if span_start < time_s - ParentConstraintTrack::TIME_EPSILON {
        let (pre_pos, pre_rot) =
            transform_track.sample(span_start, orig_base_pos, orig_base_rot);
        transform_track.insert_key(span_start, pre_pos, pre_rot, Interpolation::Constant);
        hold_previous_keys_constant(transform_track, span_start, time_s);
    } else if time_s > ParentConstraintTrack::TIME_EPSILON && transform_track.is_empty() {
        transform_track.insert_key(0.0, orig_base_pos, orig_base_rot, Interpolation::Constant);
    }

    // 3. Switch parent constraint to World and Step-anchor the release pose at `time_s`.
    parent_track.upsert_key(ParentConstraintKey {
        time_s,
        target: AttachmentTarget::World,
        local_offset: [0.0; 3],
        local_rotation_deg: [0.0; 3],
    });
    transform_track.insert_key(
        time_s,
        release_pos,
        release_rot_deg,
        Interpolation::Constant,
    );

    *base_pos = release_pos;
    *base_rot_deg = release_rot_deg;

    Ok((release_pos, release_rot_deg))
}

/// Reparents an object to `new_target` (`ActorBone` or `World`) at `time_s` with zero visual pop.
///
/// Ideal for Outliner drag-to-parent onto any Actor+Bone or back to the World root.
/// Reparenting to `World` when already in `World` is an idempotent no-op returning the current
/// world `(pos, rot_deg)`.
pub fn reparent_preserve_world(
    base_pos: &mut Vec3,
    base_rot_deg: &mut Vec3,
    transform_track: &mut ObjectTransformTrack,
    parent_track: &mut ParentConstraintTrack,
    sequence: &Sequence,
    time_s: f32,
    new_target: AttachmentTarget,
) -> Result<(Vec3, Vec3), String> {
    let time_s = time_s.max(0.0);
    match new_target {
        AttachmentTarget::ActorBone { actor_name, bone } => grab_with_bone(
            *base_pos,
            *base_rot_deg,
            transform_track,
            parent_track,
            sequence,
            time_s,
            actor_name,
            bone,
        ),
        AttachmentTarget::World => {
            if parent_track.is_attached_at(time_s) {
                release_here(
                    base_pos,
                    base_rot_deg,
                    transform_track,
                    parent_track,
                    sequence,
                    time_s,
                )
            } else {
                Ok(evaluate_attached_transform(
                    *base_pos,
                    *base_rot_deg,
                    transform_track,
                    parent_track,
                    sequence,
                    time_s,
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ActorEquipment, ActorEquipmentSlot, RigPalette, RigTrack};

    fn rot_angle_deg(a_deg: Vec3, b_deg: Vec3) -> f32 {
        let qa = euler_deg_to_quat(a_deg);
        let qb = euler_deg_to_quat(b_deg);
        qa.angle_between(qb).to_degrees()
    }

    fn empty_sequence() -> Sequence {
        let mut seq = Sequence::demo();
        seq.actors.clear();
        seq.duration = 8.0;
        seq
    }

    #[test]
    fn actor_equipment_slots_inference_and_mutation() {
        assert_eq!(ActorEquipmentSlot::ALL.len(), 6);
        for slot in ActorEquipmentSlot::ALL {
            assert!(!slot.label().is_empty());
        }

        // Head
        for id in [
            "diamond_helmet",
            "minecraft:netherite_helmet",
            "turtle_helmet",
            "carved_pumpkin",
            "skeleton_skull",
            "wither_skeleton_skull",
            "dragon_head",
            "minecraft:player_head",
            "  MINECRAFT:IRON_HELMET ",
        ] {
            assert_eq!(
                ActorEquipmentSlot::infer_from_item_id(id),
                Some(ActorEquipmentSlot::Head),
                "expected Head for {id}"
            );
        }

        // Chest
        for id in ["iron_chestplate", "minecraft:diamond_chestplate", "elytra"] {
            assert_eq!(
                ActorEquipmentSlot::infer_from_item_id(id),
                Some(ActorEquipmentSlot::Chest),
                "expected Chest for {id}"
            );
        }

        // Legs
        assert_eq!(
            ActorEquipmentSlot::infer_from_item_id("minecraft:golden_leggings"),
            Some(ActorEquipmentSlot::Legs)
        );

        // Feet
        assert_eq!(
            ActorEquipmentSlot::infer_from_item_id("leather_boots"),
            Some(ActorEquipmentSlot::Feet)
        );

        // OffHand
        for id in ["shield", "minecraft:shield", "totem_of_undying"] {
            assert_eq!(
                ActorEquipmentSlot::infer_from_item_id(id),
                Some(ActorEquipmentSlot::OffHand),
                "expected OffHand for {id}"
            );
        }

        // MainHand
        for id in [
            "diamond_sword",
            "minecraft:iron_axe",
            "netherite_pickaxe",
            "golden_shovel",
            "wooden_hoe",
            "bow",
            "crossbow",
            "trident",
            "mace",
            "torch",
            "soul_torch",
            "lantern",
            "minecraft:soul_lantern",
        ] {
            assert_eq!(
                ActorEquipmentSlot::infer_from_item_id(id),
                Some(ActorEquipmentSlot::MainHand),
                "expected MainHand for {id}"
            );
        }

        // Non-equipment items return None
        for id in [
            "",
            "   ",
            "stone",
            "minecraft:oak_planks",
            "sea_lantern",
            "piston_head",
        ] {
            assert_eq!(
                ActorEquipmentSlot::infer_from_item_id(id),
                None,
                "expected None for {id}"
            );
        }

        // Mutation helpers
        let mut eq = ActorEquipment::default();
        assert!(eq.is_empty());
        assert_eq!(eq.count(), 0);

        eq.set(ActorEquipmentSlot::Head, Some("diamond_helmet".into()));
        eq.set(
            ActorEquipmentSlot::MainHand,
            Some("  minecraft:diamond_sword  ".into()),
        );
        eq.set(ActorEquipmentSlot::OffHand, Some("   ".into()));
        assert!(!eq.is_empty());
        assert_eq!(eq.count(), 2);
        assert_eq!(eq.get(ActorEquipmentSlot::Head), Some("diamond_helmet"));
        assert_eq!(
            eq.get(ActorEquipmentSlot::MainHand),
            Some("minecraft:diamond_sword")
        );
        assert_eq!(eq.get(ActorEquipmentSlot::OffHand), None);

        eq.set(ActorEquipmentSlot::Head, None);
        assert_eq!(eq.count(), 1);
        eq.clear();
        assert!(eq.is_empty());
    }

    #[test]
    fn actor_equipment_serde_roundtrip_and_legacy_rig_track_compat() {
        let mut rig = RigTrack {
            name: "Knight".to_string(),
            skin_name: "steve".to_string(),
            ..Default::default()
        };
        rig.equipment
            .set(ActorEquipmentSlot::Head, Some("netherite_helmet".into()));
        rig.equipment.set(
            ActorEquipmentSlot::Chest,
            Some("netherite_chestplate".into()),
        );
        rig.equipment
            .set(ActorEquipmentSlot::Legs, Some("netherite_leggings".into()));
        rig.equipment
            .set(ActorEquipmentSlot::Feet, Some("netherite_boots".into()));
        rig.equipment
            .set(ActorEquipmentSlot::MainHand, Some("diamond_sword".into()));
        rig.equipment
            .set(ActorEquipmentSlot::OffHand, Some("shield".into()));

        let json = serde_json::to_string_pretty(&rig).expect("serialize rig");
        let restored: RigTrack = serde_json::from_str(&json).expect("deserialize rig");
        assert_eq!(restored.equipment, rig.equipment);
        assert_eq!(restored.equipment.count(), 6);

        // Legacy RigTrack JSON without "equipment" field deserializes cleanly
        let mut val = serde_json::to_value(&rig).expect("to_value");
        val.as_object_mut().unwrap().remove("equipment");
        let legacy_json = serde_json::to_string(&val).expect("legacy json");
        let legacy_rig: RigTrack = serde_json::from_str(&legacy_json).expect("legacy deserialize");
        assert!(legacy_rig.equipment.is_empty());
        assert_eq!(legacy_rig.equipment.count(), 0);
        assert_eq!(legacy_rig.name, "Knight");
    }

    #[test]
    fn hand_socket_geometry_straight_bent_and_ik() {
        let mut rig_bendable = RigTrack {
            name: "Steve".to_string(),
            bendable_limbs: true,
            ..Default::default()
        };
        rig_bendable
            .root_position
            .set_key(0.0, Vec3::ZERO, Interpolation::Linear);

        let mut rig_rigid = rig_bendable.clone();
        rig_rigid.bendable_limbs = false;

        let bones_bend = rig_bendable.evaluate(0.0);
        let bones_rigid = rig_rigid.evaluate(0.0);

        for arm in [BoneId::RightArm, BoneId::LeftArm] {
            let b_bend = bones_bend.iter().find(|b| b.id == arm).unwrap();
            let b_rigid = bones_rigid.iter().find(|b| b.id == arm).unwrap();
            let expected_x = if arm == BoneId::RightArm {
                -0.375
            } else {
                0.375
            };
            // Shoulder pivot is at y = 0.75 + 0.625 = 1.375; hand grip offset is (0, -0.5625, 0.0625)
            let expected = Vec3::new(expected_x, 1.375 - 0.5625, 0.0625);
            assert!(
                (b_bend.hand_socket_world_pos() - expected).length() < 1e-5,
                "bendable unbent {arm:?}: got {:?}, expected {expected:?}",
                b_bend.hand_socket_world_pos()
            );
            assert!(
                (b_rigid.hand_socket_world_pos() - expected).length() < 1e-5,
                "rigid {arm:?}: got {:?}, expected {expected:?}",
                b_rigid.hand_socket_world_pos()
            );
        }

        // Bend RightArm elbow forward by -90 deg: hand moves forward (+Z) and up (+Y)
        rig_bendable.set_limb_bend(BoneId::RightArm, 0.0, -90.0, Interpolation::Linear);
        let bones_bent = rig_bendable.evaluate(0.0);
        let right_bent = bones_bent
            .iter()
            .find(|b| b.id == BoneId::RightArm)
            .unwrap();
        let pos_bent = right_bent.hand_socket_world_pos();
        // Elbow is at y = 1.375 - 0.25 = 1.125; forearm rotates -Y -> +Z and +Z -> +Y
        // Expected hand grip: (-0.375, 1.125 + 0.0625, 0.3125)
        let expected_bent = Vec3::new(-0.375, 1.1875, 0.3125);
        assert!(
            (pos_bent - expected_bent).length() < 1e-4,
            "bent forearm socket: got {pos_bent:?}, expected {expected_bent:?}"
        );

        // 2-Bone IK on LeftArm tracks IK target
        let ik_target = Vec3::new(0.45, 1.25, 0.5);
        rig_bendable.set_ik_enabled(BoneId::LeftArm, true, 0.0, Interpolation::Linear);
        rig_bendable.set_ik_target(BoneId::LeftArm, 0.0, ik_target, Interpolation::Linear);
        let bones_ik = rig_bendable.evaluate(0.0);
        let left_ik = bones_ik.iter().find(|b| b.id == BoneId::LeftArm).unwrap();
        // Grip is ~0.088 blocks from the fingertip end_effector (1px up, 1px forward)
        let dist_to_end = (left_ik.hand_socket_world_pos() - left_ik.end_effector.unwrap()).length();
        assert!(
            (dist_to_end - (0.0625f32.hypot(0.0625))).abs() < 1e-4,
            "IK hand socket should stay anchored to IK end effector, dist={dist_to_end}"
        );
    }

    #[test]
    fn euler_yxz_roundtrip_accuracy() {
        let samples = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(25.0, -40.0, 15.0),
            Vec3::new(-65.0, 135.0, -120.0),
            Vec3::new(80.0, -170.0, 175.0),
            Vec3::new(-85.0, 90.0, 45.0),
            // Gimbal lock cases (+/- 90 deg pitch)
            Vec3::new(90.0, 35.0, -20.0),
            Vec3::new(-90.0, -75.0, 60.0),
        ];

        for euler in samples {
            let q = euler_deg_to_quat(euler);
            let back = quat_to_euler_deg(q);
            let q_back = euler_deg_to_quat(back);
            let ang_err = q.angle_between(q_back).to_degrees();
            assert!(
                ang_err < 1e-3,
                "Euler roundtrip quaternion error too high for {euler:?}: {ang_err} deg (back={back:?})"
            );
            if euler.x.abs() < 89.0 {
                assert!(
                    (back - euler).length() < 1e-3,
                    "Direct Euler roundtrip mismatch for {euler:?}: got {back:?}"
                );
            }
        }
    }

    #[test]
    fn grab_with_nearest_hand_picks_closer_hand_across_multiple_actors() {
        let mut seq = empty_sequence();

        let idx_a = seq.add_actor("Actor_A".into(), Vec3::new(0.0, 0.0, 0.0), RigPalette::steve());
        seq.actors[idx_a].set_bone_rotation(BoneId::Root, 0.0, Vec3::ZERO, Interpolation::Linear);

        let idx_b = seq.add_actor(
            "Actor_B".into(),
            Vec3::new(4.0, 0.0, 0.0),
            RigPalette::guardian(),
        );
        // Actor_B faces -Z (yaw = 180 deg), flipping Left/Right world X sides!
        seq.actors[idx_b].set_bone_rotation(
            BoneId::Root,
            0.0,
            Vec3::new(0.0, 180.0, 0.0),
            Interpolation::Linear,
        );

        let cases = [
            (Vec3::new(-0.4, 0.85, 0.1), "Actor_A", BoneId::RightArm),
            (Vec3::new(0.4, 0.85, 0.1), "Actor_A", BoneId::LeftArm),
            // Actor_B facing -Z: LeftArm (+X local) is at world x = 4.0 - 0.375 = 3.625
            (Vec3::new(3.6, 0.85, -0.1), "Actor_B", BoneId::LeftArm),
            // Actor_B facing -Z: RightArm (-X local) is at world x = 4.0 + 0.375 = 4.375
            (Vec3::new(4.4, 0.85, -0.1), "Actor_B", BoneId::RightArm),
        ];

        for (prop_pos, expected_actor, expected_bone) in cases {
            let nearest = seq
                .find_nearest_hand(prop_pos, 0.0)
                .expect("nearest hand");
            assert_eq!(nearest.0, expected_actor);
            assert_eq!(nearest.1, expected_bone);
            assert!((nearest.4 - prop_pos.distance(nearest.3)).abs() < 1e-5);

            let mut tr = ObjectTransformTrack::default();
            let mut pc = ParentConstraintTrack::default();
            let (actor, bone) = grab_with_nearest_hand(
                prop_pos,
                Vec3::new(10.0, 20.0, 30.0),
                &mut tr,
                &mut pc,
                &seq,
                0.5,
            )
            .expect("grab_with_nearest_hand");
            assert_eq!(actor, expected_actor);
            assert_eq!(bone, expected_bone);
            assert!(pc.is_attached_at(0.5));
        }
    }

    #[test]
    fn full_pickup_carry_release_walk_away_zero_jump() {
        let mut seq = empty_sequence();
        let idx = seq.add_actor("Courier".into(), Vec3::ZERO, RigPalette::steve());
        let actor = &mut seq.actors[idx];

        // 0.0s..1.0s: stand at pickup table; 1.0s..3.0s: walk + turn + swing arm + bend elbow;
        // 3.0s..5.0s: walk far away while swinging arm.
        actor
            .root_position
            .set_key(0.0, Vec3::new(0.0, 0.0, 0.0), Interpolation::SmoothStep);
        actor
            .root_position
            .set_key(1.0, Vec3::new(0.0, 0.0, 0.0), Interpolation::SmoothStep);
        actor
            .root_position
            .set_key(3.0, Vec3::new(3.5, 0.5, -2.0), Interpolation::SmoothStep);
        actor
            .root_position
            .set_key(5.0, Vec3::new(8.0, 0.0, 4.0), Interpolation::SmoothStep);

        actor.set_bone_rotation(BoneId::Root, 1.0, Vec3::new(0.0, 0.0, 0.0), Interpolation::SmoothStep);
        actor.set_bone_rotation(BoneId::Root, 3.0, Vec3::new(0.0, 110.0, 0.0), Interpolation::SmoothStep);
        actor.set_bone_rotation(BoneId::Root, 5.0, Vec3::new(0.0, -45.0, 0.0), Interpolation::SmoothStep);

        actor.set_bone_rotation(
            BoneId::RightArm,
            1.0,
            Vec3::new(-15.0, 0.0, 0.0),
            Interpolation::SmoothStep,
        );
        actor.set_bone_rotation(
            BoneId::RightArm,
            3.0,
            Vec3::new(-75.0, 20.0, 15.0),
            Interpolation::SmoothStep,
        );
        actor.set_bone_rotation(
            BoneId::RightArm,
            5.0,
            Vec3::new(45.0, -30.0, -20.0),
            Interpolation::SmoothStep,
        );

        actor.set_limb_bend(BoneId::RightArm, 1.0, -10.0, Interpolation::SmoothStep);
        actor.set_limb_bend(BoneId::RightArm, 3.0, -48.0, Interpolation::SmoothStep);
        actor.set_limb_bend(BoneId::RightArm, 5.0, -5.0, Interpolation::SmoothStep);

        // Prop sitting on a table near Courier's RightArm
        let pickup_pos = Vec3::new(-0.42, 0.88, 0.18);
        let pickup_rot = Vec3::new(15.0, -35.0, 22.0);
        let mut base_pos = pickup_pos;
        let mut base_rot = pickup_rot;
        let mut transform_track = ObjectTransformTrack::default();
        let mut parent_track = ParentConstraintTrack::default();

        let t_grab = 1.0f32;
        let t_release = 3.0f32;

        // 1. Grab with nearest hand at t_grab
        let (grabbed_actor, grabbed_bone) = grab_with_nearest_hand(
            base_pos,
            base_rot,
            &mut transform_track,
            &mut parent_track,
            &seq,
            t_grab,
        )
        .expect("grab");
        assert_eq!(grabbed_actor, "Courier");
        assert_eq!(grabbed_bone, BoneId::RightArm);

        // 2. Release here at t_release
        let (released_pos, released_rot) = release_here(
            &mut base_pos,
            &mut base_rot,
            &mut transform_track,
            &mut parent_track,
            &seq,
            t_release,
        )
        .expect("release");

        // Verify prop moved far from pickup spot during carry
        assert!(
            (released_pos - pickup_pos).length() > 3.0,
            "expected prop to be carried > 3 blocks, delta={}",
            (released_pos - pickup_pos).length()
        );
        assert!(
            rot_angle_deg(released_rot, pickup_rot) > 30.0,
            "expected prop to rotate with actor's body & swinging arm"
        );

        // 3. Check GRAB boundary: t_grab - 0.001 vs t_grab vs t_grab + 0.001
        let (pos_pre_grab, rot_pre_grab) = evaluate_attached_transform(
            base_pos,
            base_rot,
            &transform_track,
            &parent_track,
            &seq,
            t_grab - 0.001,
        );
        let (pos_at_grab, rot_at_grab) = evaluate_attached_transform(
            base_pos,
            base_rot,
            &transform_track,
            &parent_track,
            &seq,
            t_grab,
        );
        let (pos_post_grab, rot_post_grab) = evaluate_attached_transform(
            base_pos,
            base_rot,
            &transform_track,
            &parent_track,
            &seq,
            t_grab + 0.001,
        );
        assert!(
            (pos_pre_grab - pos_at_grab).length() < 1e-5,
            "exact grab pos jump: {}",
            (pos_pre_grab - pos_at_grab).length()
        );
        assert!(
            rot_angle_deg(rot_pre_grab, rot_at_grab) < 1e-3,
            "exact grab rot jump: {}",
            rot_angle_deg(rot_pre_grab, rot_at_grab)
        );
        assert!(
            (pos_pre_grab - pos_post_grab).length() < 1e-3,
            "grab boundary pos error: {}",
            (pos_pre_grab - pos_post_grab).length()
        );
        assert!(
            rot_angle_deg(rot_pre_grab, rot_post_grab) < 0.1,
            "grab boundary rot error: {}",
            rot_angle_deg(rot_pre_grab, rot_post_grab)
        );

        // 4. Check RELEASE boundary: t_release - 0.001 vs t_release - 0.00005 vs t_release + 0.001 vs t_release + 2.0
        let (pos_pre_rel, rot_pre_rel) = evaluate_attached_transform(
            base_pos,
            base_rot,
            &transform_track,
            &parent_track,
            &seq,
            t_release - 0.001,
        );
        let (pos_eps_rel, rot_eps_rel) = evaluate_attached_transform(
            base_pos,
            base_rot,
            &transform_track,
            &parent_track,
            &seq,
            t_release - 0.00005,
        );
        let (pos_post_rel, rot_post_rel) = evaluate_attached_transform(
            base_pos,
            base_rot,
            &transform_track,
            &parent_track,
            &seq,
            t_release + 0.001,
        );
        let (pos_later, rot_later) = evaluate_attached_transform(
            base_pos,
            base_rot,
            &transform_track,
            &parent_track,
            &seq,
            t_release + 2.0,
        );

        assert!(
            (pos_pre_rel - pos_post_rel).length() < 1e-3,
            "release boundary pos error: {}",
            (pos_pre_rel - pos_post_rel).length()
        );
        assert!(
            rot_angle_deg(rot_pre_rel, rot_post_rel) < 0.1,
            "release boundary rot error: {}",
            rot_angle_deg(rot_pre_rel, rot_post_rel)
        );
        assert!(
            (pos_eps_rel - pos_post_rel).length() < 1e-5,
            "release 1e-4 lookahead window glitch: {}",
            (pos_eps_rel - pos_post_rel).length()
        );
        assert!(
            rot_angle_deg(rot_eps_rel, rot_post_rel) < 1e-3,
            "release 1e-4 lookahead window rot glitch: {}",
            rot_angle_deg(rot_eps_rel, rot_post_rel)
        );
        assert!(
            (pos_later - released_pos).length() < 1e-5,
            "prop drifted after actor walked away: {}",
            (pos_later - released_pos).length()
        );
        assert!(
            rot_angle_deg(rot_later, released_rot) < 1e-3,
            "prop rotated after actor walked away: {}",
            rot_angle_deg(rot_later, released_rot)
        );

        // 5. Scrubbing back BEFORE t_grab stays at exact original pickup spot!
        for t_before in [0.0f32, 0.25, 0.75, t_grab - 0.001] {
            let (p, r) = evaluate_attached_transform(
                base_pos,
                base_rot,
                &transform_track,
                &parent_track,
                &seq,
                t_before,
            );
            assert!(
                (p - pickup_pos).length() < 1e-5,
                "pre-grab drift at t={t_before}: got {p:?}, expected {pickup_pos:?}"
            );
            assert!(
                rot_angle_deg(r, pickup_rot) < 1e-3,
                "pre-grab rot drift at t={t_before}: got {r:?}, expected {pickup_rot:?}"
            );
        }
    }

    #[test]
    fn reparent_preserve_world_handoff_and_double_pickup() {
        let mut seq = empty_sequence();
        let ia = seq.add_actor("ActorA".into(), Vec3::ZERO, RigPalette::steve());
        seq.actors[ia]
            .root_position
            .set_key(0.0, Vec3::new(0.0, 0.0, 0.0), Interpolation::SmoothStep);
        seq.actors[ia]
            .root_position
            .set_key(2.5, Vec3::new(2.0, 0.0, 0.0), Interpolation::SmoothStep);
        seq.actors[ia]
            .root_position
            .set_key(5.0, Vec3::new(2.0, 0.0, 3.0), Interpolation::SmoothStep);

        let ib = seq.add_actor("ActorB".into(), Vec3::new(2.5, 0.0, 0.0), RigPalette::guardian());
        seq.actors[ib]
            .root_position
            .set_key(2.5, Vec3::new(2.5, 0.0, 0.0), Interpolation::SmoothStep);
        seq.actors[ib]
            .root_position
            .set_key(4.0, Vec3::new(2.5, 0.5, 3.0), Interpolation::SmoothStep);
        seq.actors[ib].set_bone_rotation(
            BoneId::LeftArm,
            2.5,
            Vec3::new(-30.0, 0.0, 0.0),
            Interpolation::SmoothStep,
        );
        seq.actors[ib].set_bone_rotation(
            BoneId::LeftArm,
            4.0,
            Vec3::new(-80.0, 15.0, -10.0),
            Interpolation::SmoothStep,
        );

        let start_pos = Vec3::new(-0.3, 1.0, 0.2);
        let start_rot = Vec3::new(5.0, 45.0, -10.0);
        let mut base_pos = start_pos;
        let mut base_rot = start_rot;
        let mut tr = ObjectTransformTrack::default();
        let mut pc = ParentConstraintTrack::default();

        // Idempotent reparent to World when already World
        let (p0, r0) = reparent_preserve_world(
            &mut base_pos,
            &mut base_rot,
            &mut tr,
            &mut pc,
            &seq,
            0.5,
            AttachmentTarget::World,
        )
        .expect("idempotent world reparent");
        assert!((p0 - start_pos).length() < 1e-5);
        assert!(rot_angle_deg(r0, start_rot) < 1e-3);

        // Attach to ActorA RightArm at t = 1.0
        reparent_preserve_world(
            &mut base_pos,
            &mut base_rot,
            &mut tr,
            &mut pc,
            &seq,
            1.0,
            AttachmentTarget::ActorBone {
                actor_name: "ActorA".into(),
                bone: BoneId::RightArm,
            },
        )
        .expect("attach A");

        // Direct handoff to ActorB LeftArm at t = 2.5 (zero visual pop!)
        let (before_handoff_p, before_handoff_r) =
            evaluate_attached_transform(base_pos, base_rot, &tr, &pc, &seq, 2.5);
        reparent_preserve_world(
            &mut base_pos,
            &mut base_rot,
            &mut tr,
            &mut pc,
            &seq,
            2.5,
            AttachmentTarget::ActorBone {
                actor_name: "ActorB".into(),
                bone: BoneId::LeftArm,
            },
        )
        .expect("handoff to B");
        let (after_handoff_p, after_handoff_r) =
            evaluate_attached_transform(base_pos, base_rot, &tr, &pc, &seq, 2.5);
        assert!((before_handoff_p - after_handoff_p).length() < 1e-4);
        assert!(rot_angle_deg(before_handoff_r, after_handoff_r) < 0.01);

        // Release to World at t = 4.0
        let (rel1_p, rel1_r) = reparent_preserve_world(
            &mut base_pos,
            &mut base_rot,
            &mut tr,
            &mut pc,
            &seq,
            4.0,
            AttachmentTarget::World,
        )
        .expect("release from B");
        let (check_45_p, check_45_r) =
            evaluate_attached_transform(base_pos, base_rot, &tr, &pc, &seq, 4.5);
        assert!((check_45_p - rel1_p).length() < 1e-5);
        assert!(rot_angle_deg(check_45_r, rel1_r) < 1e-3);

        // Second pickup by ActorA at t = 5.0
        reparent_preserve_world(
            &mut base_pos,
            &mut base_rot,
            &mut tr,
            &mut pc,
            &seq,
            5.0,
            AttachmentTarget::ActorBone {
                actor_name: "ActorA".into(),
                bone: BoneId::RightArm,
            },
        )
        .expect("second pickup");
        let (check_50_p, check_50_r) =
            evaluate_attached_transform(base_pos, base_rot, &tr, &pc, &seq, 5.0);
        assert!((check_50_p - rel1_p).length() < 1e-4);
        assert!(rot_angle_deg(check_50_r, rel1_r) < 0.01);

        // Pre-first-grab t = 0.25 still at original start_pos!
        let (early_p, early_r) =
            evaluate_attached_transform(base_pos, base_rot, &tr, &pc, &seq, 0.25);
        assert!((early_p - start_pos).length() < 1e-5);
        assert!(rot_angle_deg(early_r, start_rot) < 1e-3);
    }

    #[test]
    fn pre_animated_world_motion_and_manual_attach_release() {
        let mut seq = empty_sequence();
        let ia = seq.add_actor("Hero".into(), Vec3::new(2.0, 0.0, 0.0), RigPalette::steve());
        seq.actors[ia]
            .root_position
            .set_key(1.0, Vec3::new(2.0, 0.0, 0.0), Interpolation::Linear);
        seq.actors[ia]
            .root_position
            .set_key(3.0, Vec3::new(6.0, 0.0, 0.0), Interpolation::Linear);

        // Case A: Prop moves linearly from (0,1,0)@t=0 to (4,1,0)@t=2, grabbed mid-flight at t=1.0
        let mut tr = ObjectTransformTrack::default();
        tr.insert_key(0.0, Vec3::new(0.0, 1.0, 0.0), Vec3::ZERO, Interpolation::Linear);
        tr.insert_key(2.0, Vec3::new(4.0, 1.0, 0.0), Vec3::ZERO, Interpolation::Linear);
        let mut pc = ParentConstraintTrack::default();
        let mut base_pos = Vec3::new(0.0, 1.0, 0.0);
        let mut base_rot = Vec3::ZERO;

        let (grab_p, _) = grab_with_bone(
            base_pos,
            base_rot,
            &mut tr,
            &mut pc,
            &seq,
            1.0,
            "Hero".into(),
            BoneId::RightArm,
        )
        .expect("grab mid-flight");
        assert!((grab_p - Vec3::new(2.0, 1.0, 0.0)).length() < 1e-4);

        let (rel_p, _) =
            release_here(&mut base_pos, &mut base_rot, &mut tr, &mut pc, &seq, 3.0)
                .expect("release");
        // Hero moved +4 along X from t=1 to t=3, so prop is now at (6, 1, 0)
        assert!((rel_p - Vec3::new(6.0, 1.0, 0.0)).length() < 1e-4);

        // Mid-way before grab (t = 0.5) MUST preserve linear pre-grab motion at (1, 1, 0)!
        let (mid_pre, _) = evaluate_attached_transform(base_pos, base_rot, &tr, &pc, &seq, 0.5);
        assert!((mid_pre - Vec3::new(1.0, 1.0, 0.0)).length() < 1e-4);

        // Case B: Empty transform_track with manual constraint at t=1.0 -> release_here at t=3.0
        // MUST preserve original base_pos before t=1.0!
        let mut tr2 = ObjectTransformTrack::default();
        let mut pc2 = ParentConstraintTrack::default();
        pc2.upsert_key(ParentConstraintKey {
            time_s: 1.0,
            target: AttachmentTarget::ActorBone {
                actor_name: "Hero".into(),
                bone: BoneId::RightArm,
            },
            local_offset: [0.0, 0.0, 0.0],
            local_rotation_deg: [0.0, 0.0, 0.0],
        });
        let orig_pos = Vec3::new(-5.0, 2.0, 3.0);
        let mut bp2 = orig_pos;
        let mut br2 = Vec3::ZERO;
        release_here(&mut bp2, &mut br2, &mut tr2, &mut pc2, &seq, 3.0)
            .expect("manual attach release");
        let (before_grab_p, _) = evaluate_attached_transform(bp2, br2, &tr2, &pc2, &seq, 0.5);
        assert!(
            (before_grab_p - orig_pos).length() < 1e-5,
            "manual attach release overwrote pre-grab position: got {before_grab_p:?}, expected {orig_pos:?}"
        );
    }

    #[test]
    fn ik_hand_grab_carry_and_release() {
        let mut seq = empty_sequence();
        let idx = seq.add_actor("IKActor".into(), Vec3::ZERO, RigPalette::steve());
        let actor = &mut seq.actors[idx];
        actor.set_ik_enabled(BoneId::RightArm, true, 0.0, Interpolation::SmoothStep);
        actor.set_ik_target(
            BoneId::RightArm,
            1.0,
            Vec3::new(-0.35, 0.95, 0.45),
            Interpolation::SmoothStep,
        );
        actor.set_ik_target(
            BoneId::RightArm,
            2.5,
            Vec3::new(-0.15, 1.55, 0.55),
            Interpolation::SmoothStep,
        );
        actor.set_ik_target(
            BoneId::RightArm,
            4.0,
            Vec3::new(-0.6, 0.85, -0.2),
            Interpolation::SmoothStep,
        );

        let mut base_pos = Vec3::new(-0.35, 0.95, 0.45);
        let mut base_rot = Vec3::new(0.0, 30.0, 0.0);
        let mut tr = ObjectTransformTrack::default();
        let mut pc = ParentConstraintTrack::default();

        grab_with_bone(
            base_pos,
            base_rot,
            &mut tr,
            &mut pc,
            &seq,
            1.0,
            "IKActor".into(),
            BoneId::RightArm,
        )
        .expect("IK grab");

        let (mid_p, _) = evaluate_attached_transform(base_pos, base_rot, &tr, &pc, &seq, 2.5);
        assert!(
            mid_p.y > 1.35,
            "prop should lift with IK hand target, got {mid_p:?}"
        );

        let (rel_p, rel_r) =
            release_here(&mut base_pos, &mut base_rot, &mut tr, &mut pc, &seq, 2.5)
                .expect("IK release");
        let (after_p, after_r) =
            evaluate_attached_transform(base_pos, base_rot, &tr, &pc, &seq, 4.0);
        assert!((after_p - rel_p).length() < 1e-5);
        assert!(rot_angle_deg(after_r, rel_r) < 1e-3);
    }

    #[test]
    fn parent_constraint_track_operations_serde_and_errors() {
        let mut track = ParentConstraintTrack::default();
        assert!(track.is_empty());
        assert_eq!(track.active_target(0.0), AttachmentTarget::World);
        assert!(!track.is_attached_at(0.0));

        // Insert out-of-order and verify sorting
        track.upsert_key(ParentConstraintKey {
            time_s: 3.0,
            target: AttachmentTarget::World,
            local_offset: [0.0; 3],
            local_rotation_deg: [0.0; 3],
        });
        track.upsert_key(ParentConstraintKey {
            time_s: 1.0,
            target: AttachmentTarget::ActorBone {
                actor_name: "Steve".into(),
                bone: BoneId::RightArm,
            },
            local_offset: [0.1, 0.2, 0.3],
            local_rotation_deg: [10.0, 20.0, 30.0],
        });
        assert_eq!(track.key_times(), vec![1.0, 3.0]);
        assert!(!track.is_attached_at(0.5));
        assert!(track.is_attached_at(1.0));
        assert!(track.is_attached_at(2.5));
        assert!(!track.is_attached_at(3.0));

        // Upsert within 1e-4 replaces existing key
        track.upsert_key(ParentConstraintKey {
            time_s: 1.00005,
            target: AttachmentTarget::ActorBone {
                actor_name: "Steve".into(),
                bone: BoneId::LeftArm,
            },
            local_offset: [0.0; 3],
            local_rotation_deg: [0.0; 3],
        });
        assert_eq!(track.keys.len(), 2);
        assert_eq!(
            track.active_target(1.5),
            AttachmentTarget::ActorBone {
                actor_name: "Steve".into(),
                bone: BoneId::LeftArm
            }
        );

        // Serde round-trip & empty defaults
        let json = serde_json::to_string(&track).expect("serialize track");
        let restored: ParentConstraintTrack = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(restored, track);
        let empty_pc: ParentConstraintTrack = serde_json::from_str("{}").expect("empty pc");
        assert!(empty_pc.is_empty());
        let empty_tr: ObjectTransformTrack = serde_json::from_str("{}").expect("empty tr");
        assert!(empty_tr.is_empty());

        // Remove key
        assert!(track.remove_key_at(1.00005));
        assert_eq!(track.keys.len(), 1);
        assert!(!track.remove_key_at(99.0));

        // Error paths
        let seq = empty_sequence();
        let mut tr = ObjectTransformTrack::default();
        let mut pc = ParentConstraintTrack::default();
        let mut bp = Vec3::ZERO;
        let mut br = Vec3::ZERO;

        assert!(
            grab_with_bone(
                bp,
                br,
                &mut tr,
                &mut pc,
                &seq,
                0.0,
                "MissingActor".into(),
                BoneId::RightArm
            )
            .is_err()
        );
        assert!(grab_with_nearest_hand(bp, br, &mut tr, &mut pc, &seq, 0.0).is_err());
        assert!(release_here(&mut bp, &mut br, &mut tr, &mut pc, &seq, 0.0).is_err());
    }
}
