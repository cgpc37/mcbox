//! Editor orbit/first-person camera, Director timeline camera projection,
//! Orthographic (Top/Front/Right) view-projection math, and 3D viewport overlay toggles.

use glam::{Mat4, Quat, Vec3};
use studio_timeline::CameraPose;

/// Interactive editor orbit / fly camera (Blender-style navigation).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditorCamera {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub fov_degrees: f32,
}

impl Default for EditorCamera {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 1.2, 0.0),
            yaw: 0.72,
            pitch: 0.36,
            distance: 9.0,
            fov_degrees: 50.0,
        }
    }
}

impl EditorCamera {
    pub fn eye_position(&self) -> Vec3 {
        let cos_p = self.pitch.cos();
        let offset = Vec3::new(
            self.distance * cos_p * self.yaw.sin(),
            self.distance * self.pitch.sin(),
            self.distance * cos_p * self.yaw.cos(),
        );
        self.target + offset
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-1.48, 1.48);
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        let (right, up, _) = self.basis();
        let scale = (self.distance * 0.0028).max(0.012);
        self.target -= right * (dx * scale);
        self.target += up * (dy * scale);
    }

    /// Snappy exponential zoom in notch units (`+1.0` = one mouse-wheel click in, `-1.0` = out).
    /// Zooms ~24% per click with a `>= 0.9` block minimum step across a wide `0.8..=260.0` range.
    pub fn zoom(&mut self, notches: f32) {
        let clamped = notches.clamp(-8.0, 8.0);
        if clamped.abs() < 1e-4 {
            return;
        }
        let factor = 0.76_f32.powf(clamped);
        let scaled = self.distance * factor;
        let min_step = clamped.abs() * 0.9;
        let next = if clamped > 0.0 {
            scaled.min(self.distance - min_step)
        } else {
            scaled.max(self.distance + min_step)
        };
        self.distance = next.clamp(0.8, 260.0);
    }

    /// Exponential wheel zoom that also glides forward through the pivot (`dolly-through`)
    /// when zooming in at close range so you can fly smoothly through doorways and interiors.
    pub fn dolly_zoom(&mut self, notches: f32) {
        let clamped = notches.clamp(-8.0, 8.0);
        if clamped.abs() < 1e-4 {
            return;
        }
        if clamped > 0.0 && self.distance <= 1.35 {
            let (_, _, forward) = self.basis();
            self.target += forward * (clamped * 1.45);
            return;
        }
        self.zoom(clamped);
    }

    /// Computes orthonormal `(right, up, forward)` basis vectors for this camera.
    pub fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let eye = self.eye_position();
        let forward = (self.target - eye).normalize_or_zero();
        let right = forward.cross(Vec3::Y).normalize_or_zero();
        let right = if right.length_squared() < 1e-5 {
            Vec3::X
        } else {
            right
        };
        let up = right.cross(forward).normalize_or_zero();
        (right, up, forward)
    }

    /// Rotates camera orientation around the eye position (Unreal / Minecraft Free-Look).
    pub fn first_person_look(&mut self, dx: f32, dy: f32) {
        let eye = self.eye_position();
        self.yaw -= dx * 0.006;
        self.pitch = (self.pitch + dy * 0.006).clamp(-1.46, 1.46);
        let cos_p = self.pitch.cos();
        let offset = Vec3::new(
            self.distance * cos_p * self.yaw.sin(),
            self.distance * self.pitch.sin(),
            self.distance * cos_p * self.yaw.cos(),
        );
        self.target = eye - offset;
    }

    /// Translates the camera along its horizontal forward/right and world-up axes.
    pub fn first_person_move(&mut self, forward_amt: f32, right_amt: f32, up_amt: f32) {
        let (right, _, forward) = self.basis();
        let flat_fwd = Vec3::new(forward.x, 0.0, forward.z).normalize_or_zero();
        let flat_right = Vec3::new(right.x, 0.0, right.z).normalize_or_zero();
        self.target += flat_fwd * forward_amt + flat_right * right_amt + Vec3::Y * up_amt;
    }

    /// Translates the camera freely in full 3D space along its true view direction (`forward`),
    /// screen-right (`right`), and world-up (`+Y`) with zero positional limits.
    pub fn free_fly(&mut self, forward_amt: f32, right_amt: f32, up_amt: f32, follow_pitch: bool) {
        let (right, _, forward) = self.basis();
        let fwd_axis = if follow_pitch {
            forward
        } else {
            Vec3::new(forward.x, 0.0, forward.z).normalize_or(Vec3::NEG_Z)
        };
        let right_axis = Vec3::new(right.x, 0.0, right.z).normalize_or(Vec3::X);
        self.target += fwd_axis * forward_amt + right_axis * right_amt + Vec3::Y * up_amt;
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let view = Mat4::look_at_rh(self.eye_position(), self.target, Vec3::Y);
        let proj = Mat4::perspective_rh(
            self.fov_degrees.to_radians(),
            aspect.max(0.01),
            0.05,
            512.0,
        );
        proj * view
    }

    /// Synchronizes orbit `target`, `yaw`, `pitch`, `distance`, and `fov_degrees` from an
    /// explicit `(eye, target)` camera pose (for seamless Director -> Free Editor Camera detach).
    pub fn sync_from_look_at(&mut self, eye: Vec3, target: Vec3, fov_degrees: f32) {
        let offset = eye - target;
        let dist = offset.length();
        if dist > 1e-3 && dist.is_finite() {
            self.target = target;
            self.distance = dist.clamp(0.8, 260.0);
            self.pitch = (offset.y / dist).clamp(-0.996, 0.996).asin().clamp(-1.46, 1.46);
            self.yaw = offset.x.atan2(offset.z);
        }
        if fov_degrees.is_finite() {
            self.fov_degrees = fov_degrees.clamp(20.0, 110.0);
        }
    }
}

/// Computes the right-handed perspective view-projection matrix for a Timeline `CameraPose`.
pub fn director_view_proj(pose: CameraPose, aspect: f32) -> Mat4 {
    let forward = (pose.target - pose.position).normalize_or_zero();
    let base_up = if forward.y.abs() > 0.99 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let roll_quat = Quat::from_axis_angle(forward, pose.roll_degrees.to_radians());
    let up = roll_quat * base_up;
    let view = Mat4::look_at_rh(pose.position, pose.target, up);
    let proj = Mat4::perspective_rh(
        pose.fov_degrees.to_radians(),
        aspect.max(0.01),
        0.05,
        256.0,
    );
    proj * view
}

/// Computes orthonormal `(right, up, forward)` screen-plane basis vectors for an orthographic
/// camera positioned along `(yaw, pitch)` looking toward `target`.
///
/// When `pitch` looks nearly straight down (`OrthoTop`, `pitch ≈ +FRAC_PI_2`), `-Z` (North) is
/// aligned with screen-up and `+X` (East) is screen-right.
pub fn ortho_basis(yaw: f32, pitch: f32) -> (Vec3, Vec3, Vec3) {
    let cos_p = pitch.cos();
    let offset_dir = Vec3::new(cos_p * yaw.sin(), pitch.sin(), cos_p * yaw.cos()).normalize_or(Vec3::Z);
    let forward = -offset_dir;
    let base_up = if forward.y.abs() > 0.98 {
        Vec3::new(-yaw.sin(), 0.0, -yaw.cos()).normalize_or(Vec3::NEG_Z)
    } else {
        Vec3::Y
    };
    let right = forward.cross(base_up).normalize_or(Vec3::X);
    let up = right.cross(forward).normalize_or(Vec3::Y);
    (right, up, forward)
}

/// Computes an orthographic view-projection matrix for Top/Front/Right editor viewports,
/// matching `EditorCamera`'s spherical `(yaw, pitch)` convention for consistent 3D picking & gizmos.
pub fn ortho_view_proj(
    target: Vec3,
    yaw: f32,
    pitch: f32,
    half_height: f32,
    aspect: f32,
) -> Mat4 {
    let (_, up, forward) = ortho_basis(yaw, pitch);
    let dist = 128.0f32;
    let eye = target - forward * dist;
    let hh = half_height.max(0.5);
    let hw = hh * aspect.max(0.01);
    let view = Mat4::look_at_rh(eye, target, up);
    let proj = Mat4::orthographic_rh(-hw, hw, -hh, hh, 0.1, 512.0);
    proj * view
}

/// Computes a perspective view-projection matrix matching Minecraft's live player camera
/// convention (`yaw_deg`: `0° = +Z`, `-90° = +X`, `180° = -Z`; `pitch_deg`: positive looks down).
pub fn minecraft_player_view_proj(
    eye_pos: Vec3,
    yaw_deg: f32,
    pitch_deg: f32,
    fov_degrees: f32,
    aspect: f32,
) -> Mat4 {
    let yaw = yaw_deg.to_radians();
    let pitch = pitch_deg.to_radians();
    let forward = Vec3::new(
        -yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    )
    .normalize_or(Vec3::Z);
    let up = if forward.y.abs() > 0.99 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let view = Mat4::look_at_rh(eye_pos, eye_pos + forward, up);
    let proj = Mat4::perspective_rh(fov_degrees.to_radians(), aspect.max(0.01), 0.05, 256.0);
    proj * view
}

/// Visual overlay toggles for the 3D viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewportOverlays {
    pub show_stage: bool,
    pub show_grid: bool,
    pub show_skeleton: bool,
    pub show_camera_path: bool,
    pub show_trigger_zone: bool,
    /// 3D Onion Skinning (ghost frames before/after current time, BBS 2 / Blender style).
    pub onion_skin_enabled: bool,
    pub onion_skin_prev: u32,
    pub onion_skin_next: u32,
    pub onion_skin_step_frames: u32,
}

impl Default for ViewportOverlays {
    fn default() -> Self {
        Self {
            show_stage: true,
            show_grid: true,
            show_skeleton: true,
            show_camera_path: true,
            show_trigger_zone: true,
            onion_skin_enabled: false,
            onion_skin_prev: 2,
            onion_skin_next: 2,
            onion_skin_step_frames: 6,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec4;
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn ortho_top_front_right_project_target_to_origin_and_preserve_axes() {
        let target = Vec3::new(10.0, 64.0, -5.0);
        let hh = 12.0;
        let aspect = 2.0;

        // Top Ortho: looking down (-Y), +X is screen right, -Z is screen up
        let top_vp = ortho_view_proj(target, 0.0, FRAC_PI_2, hh, aspect);
        let c = top_vp * target.extend(1.0);
        assert!(c.x.abs() < 1e-4 && c.y.abs() < 1e-4, "center NDC: {c:?}");
        let east = top_vp * (target + Vec3::X * (hh * aspect)).extend(1.0);
        assert!((east.x - 1.0).abs() < 1e-4, "east should hit +1 NDC: {east:?}");
        let north = top_vp * (target + Vec3::NEG_Z * hh).extend(1.0);
        assert!((north.y - 1.0).abs() < 1e-4, "north should hit +1 NDC: {north:?}");

        // Front Ortho: looking along -Z, +X is screen right, +Y is screen up
        let front_vp = ortho_view_proj(target, 0.0, 0.0, hh, aspect);
        let up_pt = front_vp * (target + Vec3::Y * hh).extend(1.0);
        assert!((up_pt.y - 1.0).abs() < 1e-4, "front +Y should hit +1 NDC: {up_pt:?}");

        // Right Ortho: looking along -X, -Z is screen right, +Y is screen up
        let right_vp = ortho_view_proj(target, FRAC_PI_2, 0.0, hh, aspect);
        let right_pt = right_vp * (target + Vec3::NEG_Z * (hh * aspect)).extend(1.0);
        assert!(
            (right_pt.x - 1.0).abs() < 1e-4,
            "right ortho -Z should hit +1 NDC: {right_pt:?}"
        );

        // Inverse unprojection produces parallel rays along forward
        let inv = top_vp.inverse();
        let n0 = inv * Vec4::new(0.25, -0.5, 0.0, 1.0);
        let f0 = inv * Vec4::new(0.25, -0.5, 1.0, 1.0);
        let dir = (f0.truncate() - n0.truncate()).normalize();
        assert!((dir - Vec3::NEG_Y).length() < 1e-4, "top ray dir: {dir:?}");
    }

    #[test]
    fn responsive_exponential_zoom_and_unbounded_free_fly() {
        let mut cam = EditorCamera {
            target: Vec3::new(0.0, 64.0, 0.0),
            yaw: 0.0,
            pitch: 0.35,
            distance: 10.0,
            fov_degrees: 55.0,
        };

        // Single scroll click out should meaningfully pull back (> 25%)
        cam.dolly_zoom(-1.0);
        assert!(
            cam.distance > 12.5,
            "zoom-out should move significantly per click, got {}",
            cam.distance
        );
        // Single click back in reverses smoothly
        cam.dolly_zoom(1.0);
        assert!(
            (cam.distance - 10.0).abs() < 0.25,
            "zoom-in should return near 10.0, got {}",
            cam.distance
        );

        // Close-range scroll-in glides forward through target (dolly-through)
        cam.distance = 1.0;
        let before_z = cam.target.z;
        cam.dolly_zoom(2.0);
        assert!(
            cam.target.z < before_z - 1.5,
            "dolly-through should advance target forward: before={before_z}, after={}",
            cam.target.z
        );

        // Free-fly moves smoothly forward, sideways, and vertically with zero artificial clamp
        let start = cam.target;
        cam.free_fly(15.0, 8.0, 12.0, false);
        assert!((cam.target.x - (start.x + 8.0)).abs() < 1e-3);
        assert!((cam.target.y - (start.y + 12.0)).abs() < 1e-3);
        assert!((cam.target.z - (start.z - 15.0)).abs() < 1e-3);
    }
}
