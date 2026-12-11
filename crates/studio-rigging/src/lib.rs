//! Blockbench (`.bbmodel`) importer, Minecraft 64x64 skin UV atlas, and 2-Bone IK solver.

pub mod skin;

use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

/// A single cuboid element inside a Blockbench model (already converted to block units: 16 px = 1.0).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModelCube {
    pub uuid: String,
    pub name: String,
    /// Size `(width, height, depth)` in Minecraft block units.
    pub size: Vec3,
    /// Cube center in model space (before bone hierarchy offset).
    pub center: Vec3,
    /// Element-local pivot origin in model space.
    pub origin: Vec3,
    /// Element-local rotation in degrees `(x, y, z)`.
    pub rotation_deg: Vec3,
    /// Preview tint color `[r, g, b]` in `0.0..=1.0`.
    pub color: [f32; 3],
    /// Optional per-face sampled RGB colors `[+X, -X, +Y, -Y, +Z, -Z]` from `embedded_texture`.
    #[serde(default)]
    pub face_colors: Option<[[f32; 3]; 6]>,
    /// Normalized per-face UV rects `[+X, -X, +Y, -Y, +Z, -Z]` in `0.0..=1.0` when `.bbmodel` has UVs.
    #[serde(default)]
    pub face_uvs: Option<[[f32; 4]; 6]>,
}

/// Decoded RGBA8 texture embedded directly inside a Blockbench `.bbmodel` (`data:image/png;base64,...`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EmbeddedTexture {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// A hierarchical bone/group parsed from Blockbench's `outliner`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CustomBone {
    pub name: String,
    /// Pivot origin in model space (block units).
    pub origin: Vec3,
    /// Rest rotation in degrees `(x, y, z)`.
    pub rest_rotation_deg: Vec3,
    /// Cube indices belonging directly to this bone.
    pub cubes: Vec<usize>,
    /// Child bones.
    pub children: Vec<CustomBone>,
}

/// A loaded Blockbench `.bbmodel` asset ready for posing & GPU rendering.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CustomModel {
    pub name: String,
    pub cubes: Vec<ModelCube>,
    pub root_bones: Vec<CustomBone>,
    #[serde(default)]
    pub embedded_texture: Option<EmbeddedTexture>,
}

/// A posed world-space cube ready for submission to Horizon's entity vertex buffer.
#[derive(Clone, Debug)]
pub struct PosedCube {
    pub world_matrix: Mat4,
    pub size: Vec3,
    pub color: [f32; 3],
    pub face_colors: Option<[[f32; 3]; 6]>,
    pub cube_name: String,
    pub bone_name: String,
    pub face_uvs: Option<[[f32; 4]; 6]>,
}

const BLOCKBENCH_PALETTE: [[f32; 3]; 8] = [
    [0.52, 0.72, 0.92], // 0 light blue
    [0.95, 0.78, 0.35], // 1 yellow
    [0.92, 0.56, 0.28], // 2 orange
    [0.88, 0.36, 0.36], // 3 red
    [0.72, 0.45, 0.88], // 4 purple
    [0.36, 0.54, 0.92], // 5 blue
    [0.36, 0.80, 0.52], // 6 green
    [0.54, 0.84, 0.40], // 7 lime
];

#[derive(Deserialize)]
struct BbResolution {
    #[serde(default = "default_res_dim")]
    width: f32,
    #[serde(default = "default_res_dim")]
    height: f32,
}

fn default_res_dim() -> f32 {
    16.0
}

impl Default for BbResolution {
    fn default() -> Self {
        Self {
            width: 16.0,
            height: 16.0,
        }
    }
}

#[derive(Deserialize)]
struct BbTexture {
    #[serde(default)]
    name: String,
    #[serde(default)]
    source: String,
}

#[derive(Deserialize)]
struct BbModelFile {
    #[serde(default)]
    name: String,
    #[serde(default)]
    resolution: BbResolution,
    #[serde(default)]
    elements: Vec<BbElement>,
    #[serde(default)]
    outliner: Vec<Value>,
    #[serde(default)]
    textures: Vec<BbTexture>,
}

#[derive(Deserialize)]
struct BbElement {
    #[serde(default)]
    uuid: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    from: [f32; 3],
    #[serde(default)]
    to: [f32; 3],
    #[serde(default)]
    origin: [f32; 3],
    #[serde(default)]
    rotation: [f32; 3],
    #[serde(default)]
    color: usize,
    #[serde(default)]
    faces: Value,
}

impl CustomModel {
    /// Loads and parses a Blockbench `.bbmodel` file from disk.
    pub fn load_bbmodel(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        Self::parse_bbmodel_str(&text)
    }

    /// Parses a Blockbench `.bbmodel` JSON string.
    pub fn parse_bbmodel_str(json: &str) -> Result<Self, String> {
        let cleaned = json.trim_start_matches('\u{feff}');
        let raw: BbModelFile =
            serde_json::from_str(cleaned).map_err(|e| format!("Invalid .bbmodel JSON: {e}"))?;

        let res_w = raw.resolution.width.max(1.0);
        let res_h = raw.resolution.height.max(1.0);
        let embedded_texture = raw.textures.iter().find_map(|tex| {
            let b64 = tex
                .source
                .strip_prefix("data:image/png;base64,")
                .or_else(|| tex.source.split_once("base64,").map(|(_, d)| d))?;
            let bytes = decode_base64(b64).ok()?;
            let (width, height, rgba) = skin::decode_png_rgba(&bytes).ok()?;
            Some(EmbeddedTexture {
                name: if tex.name.is_empty() {
                    "bb_tex".to_string()
                } else {
                    tex.name.clone()
                },
                width,
                height,
                rgba,
            })
        });

        let mut cubes = Vec::with_capacity(raw.elements.len());
        let mut uuid_to_idx: BTreeMap<String, usize> = BTreeMap::new();

        for (idx, el) in raw.elements.into_iter().enumerate() {
            let from = Vec3::from_array(el.from) / 16.0;
            let to = Vec3::from_array(el.to) / 16.0;
            let size = (to - from).abs().max(Vec3::splat(1.0 / 256.0));
            let center = (from + to) * 0.5;
            let origin = Vec3::from_array(el.origin) / 16.0;
            let face_uvs = parse_bb_face_uvs(&el.faces, res_w, res_h);
            let face_colors = embedded_texture
                .as_ref()
                .zip(face_uvs)
                .map(|(tex, uvs)| sample_face_colors_from_texture(tex, uvs));
            let color = face_colors
                .map(|fc| {
                    let mut sum = [0.0f32; 3];
                    for c in fc {
                        sum[0] += c[0];
                        sum[1] += c[1];
                        sum[2] += c[2];
                    }
                    [sum[0] / 6.0, sum[1] / 6.0, sum[2] / 6.0]
                })
                .unwrap_or(BLOCKBENCH_PALETTE[el.color % BLOCKBENCH_PALETTE.len()]);

            if !el.uuid.is_empty() {
                uuid_to_idx.insert(el.uuid.clone(), idx);
            }
            cubes.push(ModelCube {
                uuid: el.uuid,
                name: el.name,
                size,
                center,
                origin,
                rotation_deg: Vec3::from_array(el.rotation),
                color,
                face_colors,
                face_uvs,
            });
        }

        let mut assigned = vec![false; cubes.len()];
        let mut root_bones = Vec::new();
        let mut loose_cubes = Vec::new();

        for entry in &raw.outliner {
            match entry {
                Value::String(uuid) => {
                    if let Some(&idx) = uuid_to_idx.get(uuid) {
                        assigned[idx] = true;
                        loose_cubes.push(idx);
                    }
                }
                Value::Object(_) => {
                    if let Some(bone) = parse_outliner_group(entry, &uuid_to_idx, &mut assigned) {
                        root_bones.push(bone);
                    }
                }
                _ => {}
            }
        }

        // Attach any cubes not listed in outliner (or listed at root) to a default root bone
        for (idx, was_assigned) in assigned.into_iter().enumerate() {
            if !was_assigned {
                loose_cubes.push(idx);
            }
        }
        if !loose_cubes.is_empty() {
            root_bones.push(CustomBone {
                name: "root".to_string(),
                origin: Vec3::ZERO,
                rest_rotation_deg: Vec3::ZERO,
                cubes: loose_cubes,
                children: Vec::new(),
            });
        }

        Ok(Self {
            name: if raw.name.is_empty() {
                "BlockbenchModel".to_string()
            } else {
                raw.name
            },
            cubes,
            root_bones,
            embedded_texture,
        })
    }

    /// Evaluates forward kinematics for every cube in the model, applying optional per-bone
    /// animation rotation overrides in degrees.
    pub fn evaluate(
        &self,
        root_pos: Vec3,
        root_rot_deg: Vec3,
        bone_overrides_deg: &BTreeMap<String, Vec3>,
    ) -> Vec<PosedCube> {
        let root_q = euler_deg_to_quat(root_rot_deg);
        let root_mat = Mat4::from_rotation_translation(root_q, root_pos);
        let mut out = Vec::with_capacity(self.cubes.len());
        for bone in &self.root_bones {
            self.eval_bone(bone, root_mat, bone_overrides_deg, &mut out);
        }
        out
    }

    fn eval_bone(
        &self,
        bone: &CustomBone,
        parent_mat: Mat4,
        overrides: &BTreeMap<String, Vec3>,
        out: &mut Vec<PosedCube>,
    ) {
        let anim_rot = overrides.get(&bone.name).copied().unwrap_or(Vec3::ZERO);
        let total_rot = euler_deg_to_quat(bone.rest_rotation_deg + anim_rot);
        let pivot_mat = Mat4::from_translation(bone.origin)
            * Mat4::from_quat(total_rot)
            * Mat4::from_translation(-bone.origin);
        let bone_mat = parent_mat * pivot_mat;

        for &cube_idx in &bone.cubes {
            let Some(cube) = self.cubes.get(cube_idx) else {
                continue;
            };
            let cube_rot = euler_deg_to_quat(cube.rotation_deg);
            let cube_pivot = Mat4::from_translation(cube.origin)
                * Mat4::from_quat(cube_rot)
                * Mat4::from_translation(-cube.origin);
            let world_matrix = bone_mat * cube_pivot * Mat4::from_translation(cube.center);
            out.push(PosedCube {
                world_matrix,
                size: cube.size,
                color: cube.color,
                face_colors: cube.face_colors,
                cube_name: cube.name.clone(),
                bone_name: bone.name.clone(),
                face_uvs: cube.face_uvs,
            });
        }

        for child in &bone.children {
            self.eval_bone(child, bone_mat, overrides, out);
        }
    }
}

fn parse_outliner_group(
    val: &Value,
    uuid_to_idx: &BTreeMap<String, usize>,
    assigned: &mut [bool],
) -> Option<CustomBone> {
    let obj = val.as_object()?;
    let name = obj
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("group")
        .to_string();
    let origin = parse_vec3(obj.get("origin")) / 16.0;
    let rest_rotation_deg = parse_vec3(obj.get("rotation"));

    let mut cubes = Vec::new();
    let mut children = Vec::new();
    if let Some(arr) = obj.get("children").and_then(|v| v.as_array()) {
        for item in arr {
            match item {
                Value::String(uuid) => {
                    if let Some(&idx) = uuid_to_idx.get(uuid) {
                        assigned[idx] = true;
                        cubes.push(idx);
                    }
                }
                Value::Object(_) => {
                    if let Some(child) = parse_outliner_group(item, uuid_to_idx, assigned) {
                        children.push(child);
                    }
                }
                _ => {}
            }
        }
    }

    Some(CustomBone {
        name,
        origin,
        rest_rotation_deg,
        cubes,
        children,
    })
}

fn parse_vec3(v: Option<&Value>) -> Vec3 {
    let Some(arr) = v.and_then(|x| x.as_array()) else {
        return Vec3::ZERO;
    };
    let get = |i: usize| arr.get(i).and_then(|n| n.as_f64()).unwrap_or(0.0) as f32;
    Vec3::new(get(0), get(1), get(2))
}

fn euler_deg_to_quat(deg: Vec3) -> Quat {
    Quat::from_euler(
        glam::EulerRot::ZYX,
        deg.z.to_radians(),
        deg.y.to_radians(),
        deg.x.to_radians(),
    )
}

/// Result of a 2-Bone Inverse Kinematics solve (e.g., shoulder -> elbow -> hand, or hip -> knee -> foot).
#[derive(Clone, Copy, Debug)]
pub struct TwoBoneIkResult {
    pub mid_joint: Vec3,
    pub end_effector: Vec3,
    pub upper_dir: Vec3,
    pub lower_dir: Vec3,
}

/// Analytic 2-Bone IK solver using the Law of Cosines with a pole vector to control bend plane.
pub fn solve_two_bone_ik(
    root: Vec3,
    target: Vec3,
    pole: Vec3,
    upper_len: f32,
    lower_len: f32,
) -> TwoBoneIkResult {
    let to_target = target - root;
    let max_reach = (upper_len + lower_len - 1e-4).max(1e-4);
    let min_reach = (upper_len - lower_len).abs().max(1e-4);
    let dist = to_target.length().clamp(min_reach, max_reach);
    let dir = if to_target.length_squared() > 1e-8 {
        to_target.normalize()
    } else {
        Vec3::NEG_Y
    };

    // Law of cosines for angle at root between `dir` and upper bone
    let cos_angle = ((upper_len * upper_len + dist * dist - lower_len * lower_len)
        / (2.0 * upper_len * dist))
        .clamp(-1.0, 1.0);
    let sin_angle = (1.0 - cos_angle * cos_angle).max(0.0).sqrt();

    // Orthogonal bend direction in the plane defined by `root -> pole`
    let to_pole = pole - root;
    let mut bend_dir = to_pole - dir * to_pole.dot(dir);
    if bend_dir.length_squared() < 1e-6 {
        let fallback = if dir.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
        bend_dir = dir.cross(fallback);
    }
    bend_dir = bend_dir.normalize();

    let mid_joint = root + dir * (upper_len * cos_angle) + bend_dir * (upper_len * sin_angle);
    let end_effector = root + dir * dist;
    let upper_dir = (mid_joint - root).normalize_or_zero();
    let lower_dir = (end_effector - mid_joint).normalize_or_zero();

    TwoBoneIkResult {
        mid_joint,
        end_effector,
        upper_dir,
        lower_dir,
    }
}

/// Extracts normalized `[u0, v0, u1, v1]` face UVs for `[+X, -X, +Y, -Y, +Z, -Z]` from a Blockbench `faces` object.
fn parse_bb_face_uvs(faces: &Value, res_w: f32, res_h: f32) -> Option<[[f32; 4]; 6]> {
    let obj = faces.as_object()?;
    let keys = ["east", "west", "up", "down", "south", "north"];
    let mut out = [[0.0f32, 0.0, 1.0, 1.0]; 6];
    let mut found_any = false;
    for (idx, k) in keys.iter().enumerate() {
        if let Some(uv_arr) = obj.get(*k).and_then(|f| f.get("uv")).and_then(|u| u.as_array())
            && uv_arr.len() == 4
        {
            let u0 = uv_arr[0].as_f64().unwrap_or(0.0) as f32 / res_w;
            let v0 = uv_arr[1].as_f64().unwrap_or(0.0) as f32 / res_h;
            let u1 = uv_arr[2].as_f64().unwrap_or(res_w as f64) as f32 / res_w;
            let v1 = uv_arr[3].as_f64().unwrap_or(res_h as f64) as f32 / res_h;
            out[idx] = [u0.clamp(0.0, 1.0), v0.clamp(0.0, 1.0), u1.clamp(0.0, 1.0), v1.clamp(0.0, 1.0)];
            found_any = true;
        }
    }
    found_any.then_some(out)
}

/// Samples average RGB `[0..1]` colors for each of the 6 faces from an embedded `.bbmodel` texture.
fn sample_face_colors_from_texture(
    tex: &EmbeddedTexture,
    face_uvs: [[f32; 4]; 6],
) -> [[f32; 3]; 6] {
    let mut out = [[0.75f32; 3]; 6];
    if tex.width == 0 || tex.height == 0 || tex.rgba.len() < (tex.width * tex.height * 4) as usize {
        return out;
    }
    let w = tex.width as i32;
    let h = tex.height as i32;
    for (idx, uv) in face_uvs.iter().enumerate() {
        let u0 = uv[0].min(uv[2]).clamp(0.0, 1.0);
        let u1 = uv[0].max(uv[2]).clamp(0.0, 1.0);
        let v0 = uv[1].min(uv[3]).clamp(0.0, 1.0);
        let v1 = uv[1].max(uv[3]).clamp(0.0, 1.0);
        let x0 = ((u0 * w as f32).floor() as i32).clamp(0, w - 1);
        let x1 = ((u1 * w as f32).ceil() as i32).clamp(x0 + 1, w);
        let y0 = ((v0 * h as f32).floor() as i32).clamp(0, h - 1);
        let y1 = ((v1 * h as f32).ceil() as i32).clamp(y0 + 1, h);

        let mut r_sum = 0.0f64;
        let mut g_sum = 0.0f64;
        let mut b_sum = 0.0f64;
        let mut weight = 0.0f64;
        for y in y0..y1 {
            for x in x0..x1 {
                let off = ((y * w + x) * 4) as usize;
                let a = f64::from(tex.rgba[off + 3]) / 255.0;
                if a <= 0.01 {
                    continue;
                }
                r_sum += f64::from(tex.rgba[off]) / 255.0 * a;
                g_sum += f64::from(tex.rgba[off + 1]) / 255.0 * a;
                b_sum += f64::from(tex.rgba[off + 2]) / 255.0 * a;
                weight += a;
            }
        }
        if weight > 0.0 {
            out[idx] = [
                (r_sum / weight) as f32,
                (g_sum / weight) as f32,
                (b_sum / weight) as f32,
            ];
        }
    }
    out
}

/// Compact standard RFC 4648 base64 decoder (zero external crate dependency).
fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let mut buf = 0u32;
    let mut bits = 0u32;
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return Err(format!("Invalid base64 byte: {b}")),
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_blockbench_bbmodel_hierarchy() {
        let sample = r#"{
            "name": "CyberKnight",
            "elements": [
                { "uuid": "c1", "name": "helmet", "from": [-4, 24, -4], "to": [4, 32, 4], "origin": [0, 24, 0], "rotation": [0, 0, 0], "color": 0 },
                { "uuid": "c2", "name": "visor", "from": [-4, 27, 4], "to": [4, 29, 5], "origin": [0, 24, 0], "rotation": [0, 0, 0], "color": 2 }
            ],
            "outliner": [
                { "name": "head", "origin": [0, 24, 0], "rotation": [0, 15, 0], "children": ["c1", "c2"] }
            ]
        }"#;
        let model = CustomModel::parse_bbmodel_str(sample).expect("valid bbmodel");
        assert_eq!(model.name, "CyberKnight");
        assert_eq!(model.cubes.len(), 2);
        assert_eq!(model.root_bones.len(), 1);
        assert_eq!(model.root_bones[0].name, "head");
        assert_eq!(model.root_bones[0].cubes, vec![0, 1]);

        let posed = model.evaluate(Vec3::ZERO, Vec3::ZERO, &BTreeMap::new());
        assert_eq!(posed.len(), 2);
        assert!((posed[0].size - Vec3::splat(0.5)).length() < 1e-5);
    }

    #[test]
    fn decodes_embedded_bbmodel_png_texture_and_uvs() {
        // 1x1 red RGBA PNG encoded in base64
        let tiny_png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
        let sample = format!(
            r#"{{
                "name": "TexturedCrate",
                "resolution": {{ "width": 16, "height": 16 }},
                "elements": [{{
                    "uuid": "box1",
                    "name": "crate",
                    "from": [0, 0, 0],
                    "to": [16, 16, 16],
                    "faces": {{
                        "north": {{ "uv": [0, 0, 8, 8] }},
                        "up": {{ "uv": [8, 8, 16, 16] }}
                    }}
                }}],
                "textures": [{{
                    "name": "crate_tex",
                    "source": "data:image/png;base64,{tiny_png_b64}"
                }}]
            }}"#
        );
        let model = CustomModel::parse_bbmodel_str(&sample).expect("parse bbmodel");
        let tex = model.embedded_texture.as_ref().expect("embedded png decoded");
        assert_eq!(tex.width, 1);
        assert_eq!(tex.height, 1);
        assert_eq!(tex.rgba[0], 255); // red pixel
        assert!(tex.rgba[3] > 0); // non-zero alpha decoded cleanly

        let uvs = model.cubes[0].face_uvs.expect("face UVs parsed");
        assert_eq!(uvs[2], [0.5, 0.5, 1.0, 1.0]); // up face
        assert_eq!(uvs[5], [0.0, 0.0, 0.5, 0.5]); // north face
    }

    #[test]
    fn two_bone_ik_preserves_limb_lengths() {
        let root = Vec3::new(0.0, 1.5, 0.0);
        let target = Vec3::new(0.0, 0.6, 0.4);
        let pole = Vec3::new(0.0, 1.0, 2.0);
        let upper = 0.6;
        let lower = 0.6;
        let res = solve_two_bone_ik(root, target, pole, upper, lower);

        assert!((res.mid_joint.distance(root) - upper).abs() < 1e-4);
        assert!((res.end_effector.distance(res.mid_joint) - lower).abs() < 1e-4);
        assert!((res.end_effector.distance(target)).abs() < 1e-4);
    }

    #[test]
    fn loads_pine_hollow_horror_bbmodel_assets_with_sampled_texture_colors() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("assets")
            .join("models")
            .join("horror");
        for (file, min_cubes) in [
            ("arrival_car.bbmodel", 20usize),
            ("moving_box.bbmodel", 8usize),
            ("attic_anomaly.bbmodel", 20usize),
        ] {
            let model = CustomModel::load_bbmodel(&root.join(file))
                .unwrap_or_else(|e| panic!("failed to load {file}: {e}"));
            assert!(
                model.cubes.len() >= min_cubes,
                "{file} expected >= {min_cubes} cubes, got {}",
                model.cubes.len()
            );
            assert!(
                model.embedded_texture.is_some(),
                "{file} must embed its Blockbench PNG texture"
            );
            assert!(
                model.cubes.iter().all(|c| c.face_colors.is_some()),
                "{file} cubes should sample RGB colors from embedded texture"
            );
        }
    }
}
