//! In-project scenes/regions, spawn points, portals, per-scene rule overrides, and transition
//! planning persisted under `Sequence.extensions["scenes_v8"]`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Key used inside `Sequence.extensions` when persisting a [`SceneRegistry`].
pub const EXTENSION_KEY: &str = "scenes_v8";

/// Default fade duration (seconds) used when a scene transition has no explicit portal fade.
pub const DEFAULT_TRANSITION_FADE_S: f32 = 0.5;

/// Named player spawn transform inside a [`SceneDef`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpawnPoint {
    pub id: String,
    pub pos: [f32; 3],
    pub yaw: f32,
}

/// Axis-aligned portal volume that triggers a transition to another scene and spawn point.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Portal {
    pub id: String,
    pub center: [f32; 3],
    pub size: [f32; 3],
    pub target_scene: String,
    pub target_spawn: String,
    pub fade_s: f32,
}

impl Portal {
    /// Returns `true` when world position `p` lies inside this portal's axis-aligned volume.
    pub fn contains(&self, p: [f32; 3]) -> bool {
        for (axis, &coord) in p.iter().enumerate() {
            let half = self.size[axis].abs() * 0.5;
            if coord < self.center[axis] - half || coord > self.center[axis] + half {
                return false;
            }
        }
        true
    }
}

/// Per-scene Minecraft environment & audio overrides applied on scene entry.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneRules {
    pub time_ticks: Option<i64>,
    pub weather: Option<String>,
    pub gamerules: BTreeMap<String, String>,
    pub music: Option<String>,
}

impl SceneRules {
    /// Builds the ordered list of Minecraft server commands (`/time set`, `/weather`, `/gamerule`)
    /// needed to apply these scene rules.
    pub fn to_commands(&self) -> Vec<String> {
        let mut cmds = Vec::new();
        if let Some(ticks) = self.time_ticks {
            cmds.push(format!("/time set {ticks}"));
        }
        if let Some(weather) = &self.weather {
            let w = weather.trim();
            if !w.is_empty() {
                cmds.push(format!("/weather {w}"));
            }
        }
        for (rule, value) in &self.gamerules {
            let r = rule.trim();
            let v = value.trim();
            if !r.is_empty() && !v.is_empty() {
                cmds.push(format!("/gamerule {r} {v}"));
            }
        }
        cmds
    }
}

/// Definition of a single in-project scene/region with bounds, spawns, portals, and rules.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneDef {
    pub id: String,
    pub display_name: String,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub spawns: Vec<SpawnPoint>,
    pub portals: Vec<Portal>,
    pub rules: SceneRules,
}

impl SceneDef {
    /// Returns `true` when world position `p` lies inside this scene's bounding box.
    pub fn contains(&self, p: [f32; 3]) -> bool {
        for (axis, &coord) in p.iter().enumerate() {
            let lo = self.bounds_min[axis].min(self.bounds_max[axis]);
            let hi = self.bounds_min[axis].max(self.bounds_max[axis]);
            if coord < lo || coord > hi {
                return false;
            }
        }
        true
    }

    /// Returns the center point of this scene's bounding box.
    pub fn bounds_center(&self) -> [f32; 3] {
        [
            0.5 * (self.bounds_min[0] + self.bounds_max[0]),
            0.5 * (self.bounds_min[1] + self.bounds_max[1]),
            0.5 * (self.bounds_min[2] + self.bounds_max[2]),
        ]
    }

    /// Finds a spawn point by `id`, or falls back to the first spawn when `id` is empty.
    pub fn spawn(&self, id: &str) -> Option<&SpawnPoint> {
        let trimmed = id.trim();
        if trimmed.is_empty() {
            self.spawns.first()
        } else {
            self.spawns.iter().find(|sp| sp.id == trimmed)
        }
    }

    /// Finds the first portal in this scene whose volume contains `p`.
    pub fn portal_at(&self, p: [f32; 3]) -> Option<&Portal> {
        self.portals.iter().find(|portal| portal.contains(p))
    }
}

/// Executable transition instructions produced by [`SceneRegistry::transition_plan`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneTransitionPlan {
    pub fade_out_s: f32,
    pub teleport: [f32; 3],
    pub yaw: f32,
    pub commands: Vec<String>,
    pub fade_in_s: f32,
}

/// Persisted registry of all in-project scenes/regions, spawn points, and portals.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneRegistry {
    pub scenes: Vec<SceneDef>,
    pub start_scene: String,
}

impl SceneRegistry {
    /// Key used inside `Sequence.extensions` when persisting this registry.
    pub const EXTENSION_KEY: &'static str = EXTENSION_KEY;

    /// Loads a [`SceneRegistry`] from `Sequence.extensions`, defaulting cleanly when absent or malformed.
    pub fn from_extensions(extensions: &BTreeMap<String, serde_json::Value>) -> Self {
        extensions
            .get(Self::EXTENSION_KEY)
            .and_then(|v| serde_json::from_value::<Self>(v.clone()).ok())
            .unwrap_or_default()
    }

    /// Writes this [`SceneRegistry`] into `Sequence.extensions["scenes_v8"]`.
    pub fn write_extensions(&self, extensions: &mut BTreeMap<String, serde_json::Value>) {
        if let Ok(val) = serde_json::to_value(self) {
            extensions.insert(Self::EXTENSION_KEY.to_owned(), val);
        }
    }

    /// Looks up a scene definition by `id`.
    pub fn scene(&self, id: &str) -> Option<&SceneDef> {
        self.scenes.iter().find(|s| s.id == id)
    }

    /// Looks up a mutable scene definition by `id`.
    pub fn scene_mut(&mut self, id: &str) -> Option<&mut SceneDef> {
        self.scenes.iter_mut().find(|s| s.id == id)
    }

    /// Looks up a spawn point inside `scene` (empty `spawn` resolves to the scene's first spawn).
    pub fn spawn(&self, scene: &str, spawn: &str) -> Option<&SpawnPoint> {
        self.scene(scene)?.spawn(spawn)
    }

    /// Finds the first scene whose bounding volume contains world position `p`.
    pub fn scene_at(&self, p: [f32; 3]) -> Option<&SceneDef> {
        self.scenes.iter().find(|s| s.contains(p))
    }

    /// Finds a portal containing world position `p`, prioritizing the scene currently containing `p`.
    pub fn portal_at(&self, p: [f32; 3]) -> Option<&Portal> {
        if let Some(current) = self.scene_at(p)
            && let Some(portal) = current.portal_at(p)
        {
            return Some(portal);
        }
        self.scenes.iter().find_map(|s| s.portal_at(p))
    }

    /// Builds a [`SceneTransitionPlan`] to enter `scene` at `spawn`.
    ///
    /// If `spawn` is empty, selects the scene's first spawn (or the scene's bounds center if no
    /// spawns exist yet). Returns `None` if `scene` does not exist or a non-empty `spawn` id is
    /// not present in that scene.
    pub fn transition_plan(&self, scene: &str, spawn: &str) -> Option<SceneTransitionPlan> {
        let def = self.scene(scene)?;
        let (teleport, yaw) = if spawn.trim().is_empty() {
            if let Some(sp) = def.spawns.first() {
                (sp.pos, sp.yaw)
            } else {
                (def.bounds_center(), 0.0)
            }
        } else {
            let sp = def.spawn(spawn)?;
            (sp.pos, sp.yaw)
        };

        Some(SceneTransitionPlan {
            fade_out_s: DEFAULT_TRANSITION_FADE_S,
            teleport,
            yaw,
            commands: def.rules.to_commands(),
            fade_in_s: DEFAULT_TRANSITION_FADE_S,
        })
    }

    /// Builds a [`SceneTransitionPlan`] for a [`Portal`], honoring its configured `fade_s`.
    pub fn transition_plan_for_portal(&self, portal: &Portal) -> Option<SceneTransitionPlan> {
        let mut plan = self.transition_plan(&portal.target_scene, &portal.target_spawn)?;
        let fade = if portal.fade_s > 0.0 {
            portal.fade_s
        } else {
            DEFAULT_TRANSITION_FADE_S
        };
        plan.fade_out_s = fade;
        plan.fade_in_s = fade;
        Some(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::{RegionsPanelAction, regions_panel};

    #[test]
    fn scene_registry_portal_at_and_transition_plan() {
        let mut crypt_gamerules = BTreeMap::new();
        crypt_gamerules.insert("doMobSpawning".to_owned(), "false".to_owned());

        let registry = SceneRegistry {
            start_scene: "village".to_owned(),
            scenes: vec![
                SceneDef {
                    id: "village".to_owned(),
                    display_name: "Emerald Village".to_owned(),
                    bounds_min: [-40.0, 50.0, -40.0],
                    bounds_max: [40.0, 120.0, 40.0],
                    spawns: vec![SpawnPoint {
                        id: "town_square".to_owned(),
                        pos: [0.0, 64.0, 0.0],
                        yaw: 90.0,
                    }],
                    portals: vec![Portal {
                        id: "to_crypt".to_owned(),
                        center: [12.0, 65.0, -8.0],
                        size: [2.0, 3.0, 2.0],
                        target_scene: "crypt".to_owned(),
                        target_spawn: "entry".to_owned(),
                        fade_s: 0.75,
                    }],
                    rules: SceneRules::default(),
                },
                SceneDef {
                    id: "crypt".to_owned(),
                    display_name: "Restless Crypt".to_owned(),
                    bounds_min: [100.0, 40.0, 100.0],
                    bounds_max: [160.0, 80.0, 160.0],
                    spawns: vec![SpawnPoint {
                        id: "entry".to_owned(),
                        pos: [110.0, 64.0, 110.0],
                        yaw: 180.0,
                    }],
                    portals: Vec::new(),
                    rules: SceneRules {
                        time_ticks: Some(18_000),
                        weather: Some("rain".to_owned()),
                        gamerules: crypt_gamerules,
                        music: Some("crypt_ambient".to_owned()),
                    },
                },
            ],
        };

        assert_eq!(
            registry.scene_at([0.0, 64.0, 0.0]).map(|s| s.id.as_str()),
            Some("village")
        );
        assert_eq!(registry.portal_at([0.0, 64.0, 0.0]), None);

        let portal = registry
            .portal_at([12.5, 65.0, -7.5])
            .expect("position inside portal volume should hit");
        assert_eq!(portal.id, "to_crypt");

        let plan = registry
            .transition_plan(&portal.target_scene, &portal.target_spawn)
            .expect("transition plan should resolve");
        assert_eq!(plan.teleport, [110.0, 64.0, 110.0]);
        assert_eq!(plan.yaw, 180.0);
        assert_eq!(
            plan.commands,
            vec![
                "/time set 18000".to_owned(),
                "/weather rain".to_owned(),
                "/gamerule doMobSpawning false".to_owned(),
            ]
        );

        let portal_plan = registry
            .transition_plan_for_portal(portal)
            .expect("portal transition plan should resolve");
        assert!((portal_plan.fade_out_s - 0.75).abs() < 1e-6);
        assert!((portal_plan.fade_in_s - 0.75).abs() < 1e-6);

        // Extensions persistence roundtrip
        let mut exts = BTreeMap::new();
        registry.write_extensions(&mut exts);
        assert!(exts.contains_key(SceneRegistry::EXTENSION_KEY));
        let back = SceneRegistry::from_extensions(&exts);
        assert_eq!(back, registry);
    }

    #[test]
    fn scene_registry_empty_json_defaults() {
        let reg: SceneRegistry = serde_json::from_str("{}").expect("empty registry json");
        assert!(reg.scenes.is_empty());
        assert!(reg.start_scene.is_empty());

        let scene: SceneDef = serde_json::from_str(r#"{"id":"legacy_zone"}"#).expect("old shape");
        assert_eq!(scene.id, "legacy_zone");
        assert!(scene.spawns.is_empty());
        assert!(scene.portals.is_empty());

        let sp: SpawnPoint = serde_json::from_str("{}").expect("empty spawn json");
        assert_eq!(sp, SpawnPoint::default());

        let portal: Portal = serde_json::from_str("{}").expect("empty portal json");
        assert_eq!(portal, Portal::default());

        let rules: SceneRules = serde_json::from_str("{}").expect("empty rules json");
        assert_eq!(rules, SceneRules::default());

        let exts = BTreeMap::new();
        assert_eq!(SceneRegistry::from_extensions(&exts), SceneRegistry::default());
    }

    #[test]
    fn headless_egui_regions_panel_renders_cleanly() {
        let ctx = egui::Context::default();
        let mut reg = SceneRegistry {
            start_scene: "village".to_owned(),
            scenes: vec![SceneDef {
                id: "village".to_owned(),
                display_name: "Village".to_owned(),
                bounds_min: [-20.0, 50.0, -20.0],
                bounds_max: [20.0, 90.0, 20.0],
                spawns: vec![SpawnPoint {
                    id: "default".to_owned(),
                    pos: [0.0, 64.0, 0.0],
                    yaw: 0.0,
                }],
                portals: vec![Portal {
                    id: "gate".to_owned(),
                    center: [5.0, 64.0, 0.0],
                    size: [2.0, 3.0, 2.0],
                    target_scene: "village".to_owned(),
                    target_spawn: "default".to_owned(),
                    fade_s: 0.5,
                }],
                rules: SceneRules::default(),
            }],
        };

        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::Vec2::new(640.0, 720.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let act: Option<RegionsPanelAction> = regions_panel(ui, &mut reg, [1.0, 64.0, 2.0]);
                assert!(act.is_none());
            });
        });
        out.textures_delta.clear();
    }
}
