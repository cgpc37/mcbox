//! Editable, renderer-agnostic Minecraft gameplay systems:
//! - [`rules`]: schema-driven [`GameRules`] + Survival/Creative/Adventure presets.
//! - [`inventory`]: 36-slot [`Inventory`] (`0..9` hotbar) + [`ItemStack`].
//! - [`stats`]: [`PlayerStats`] (health, hunger, saturation, air, custom attributes).
//! - [`physics`]: deterministic swept-AABB [`PlayerController`] + 3D DDA [`voxel_raycast`].
//! - [`behavior`]: [`GameEvent`] bus and JSON-declarative [`BehaviorRegistry`].
//! - [`panels`]: reusable `egui 0.38` widgets ([`rules_panel`], [`inventory_screen`], [`hud`], [`behaviors_panel`]).

pub mod behavior;
pub mod inventory;
pub mod panels;
pub mod physics;
pub mod rules;
pub mod stats;

pub use behavior::{
    BehaviorAction, BehaviorContext, BehaviorDef, BehaviorRegistry, Condition,
    EXTENSION_KEY as BEHAVIORS_EXTENSION_KEY, GameEvent, GameEventKind,
};
pub use inventory::{HOTBAR_SIZE, INVENTORY_SIZE, Inventory, ItemStack, MAX_STACK_SIZE};
pub use panels::{
    BehaviorsPanelState, FallbackIconPainter, IconLookup, InventoryScreenResponse,
    InventoryScreenState, behaviors_panel, draw_fallback_item_icon, hud, inventory_screen,
    rules_panel,
};
pub use physics::{
    ControllerInput, Fluid, PlayerController, RaycastHit, VoxelQuery, voxel_raycast,
};
pub use rules::{
    EXTENSION_KEY as RULES_EXTENSION_KEY, GameModePreset, GameRules, RULE_GROUPS, RuleField,
    RuleFieldKind, RuleValue,
};
pub use stats::{MAX_AIR, PlayerStats};

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{IVec3, Vec2, Vec3};
    use std::collections::{HashMap, HashSet};

    struct TestWorld {
        solids: HashSet<IVec3>,
        heights: HashMap<IVec3, f32>,
        fluids: HashMap<IVec3, Fluid>,
        floor_y: Option<i32>,
    }

    impl TestWorld {
        fn flat(floor_y: i32) -> Self {
            Self {
                solids: HashSet::new(),
                heights: HashMap::new(),
                fluids: HashMap::new(),
                floor_y: Some(floor_y),
            }
        }

        fn add_solid(&mut self, cell: IVec3) {
            self.solids.insert(cell);
        }

        fn add_slab(&mut self, cell: IVec3, height: f32) {
            self.solids.insert(cell);
            self.heights.insert(cell, height);
        }

        fn add_fluid(&mut self, cell: IVec3, fluid: Fluid) {
            self.fluids.insert(cell, fluid);
        }
    }

    impl VoxelQuery for TestWorld {
        fn solid(&self, cell: IVec3) -> bool {
            if let Some(fy) = self.floor_y
                && cell.y <= fy
            {
                return true;
            }
            self.solids.contains(&cell)
        }

        fn fluid(&self, cell: IVec3) -> Fluid {
            self.fluids.get(&cell).copied().unwrap_or(Fluid::None)
        }

        fn block_height(&self, cell: IVec3) -> f32 {
            if let Some(&h) = self.heights.get(&cell) {
                return h;
            }
            if self.solid(cell) { 1.0 } else { 0.0 }
        }
    }

    #[test]
    fn inventory_merge_overflow_remove_swap_and_hotbar_wrap() {
        let mut inv = Inventory::new();
        assert_eq!(inv.add_item("minecraft:cobblestone", 50), 0);
        assert_eq!(inv.add_item("minecraft:cobblestone", 30), 0);
        // Should merge first slot to 64 and spill 16 into slot 1
        assert_eq!(inv.slots[0].as_ref().unwrap().count, 64);
        assert_eq!(inv.slots[1].as_ref().unwrap().count, 16);
        assert_eq!(inv.count("minecraft:cobblestone"), 80);
        assert!(inv.has_item("minecraft:cobblestone", 80));
        assert!(!inv.has_item("minecraft:cobblestone", 81));

        let removed = inv.remove("minecraft:cobblestone", 70);
        assert_eq!(removed, 70);
        assert_eq!(inv.count("minecraft:cobblestone"), 10);
        assert!(inv.slots[0].is_none());
        assert_eq!(inv.slots[1].as_ref().unwrap().count, 10);

        assert!(inv.swap(1, 12));
        assert!(inv.slots[1].is_none());
        assert_eq!(inv.slots[12].as_ref().unwrap().count, 10);

        inv.select_prev();
        assert_eq!(inv.selected_hotbar, 8);
        inv.select_next();
        assert_eq!(inv.selected_hotbar, 0);

        // Serde roundtrip
        let json = serde_json::to_string(&inv).unwrap();
        let back: Inventory = serde_json::from_str(&json).unwrap();
        assert_eq!(back, inv);
    }

    #[test]
    fn rules_schema_get_set_presets_and_serde() {
        let mut rules = GameRules::default();
        assert_eq!(rules, GameRules::survival());

        // Every declared field must roundtrip through get() & set()
        for field in GameRules::fields() {
            let v = rules
                .get(field.key)
                .unwrap_or_else(|| panic!("missing get() for {}", field.key));
            rules
                .set(field.key, v)
                .unwrap_or_else(|e| panic!("set() failed for {}: {e}", field.key));
        }

        // Clamping & type safety
        rules.set("gravity", RuleValue::Float(999.0)).unwrap();
        assert_eq!(rules.gravity, 80.0);
        assert!(rules.set("gravity", RuleValue::Bool(true)).is_err());
        assert!(rules.set("nonexistent", RuleValue::Bool(false)).is_err());

        let creative = GameRules::creative();
        assert!(creative.fly_allowed && creative.instant_break && !creative.fall_damage);
        let adventure = GameRules::adventure();
        assert!(!adventure.can_break && !adventure.can_place);

        let val = rules.to_value();
        let back = GameRules::from_value(&val).unwrap();
        assert_eq!(back, rules);
    }

    #[test]
    fn physics_stand_on_floor_and_wall_blocks_horizontal() {
        let mut world = TestWorld::flat(-1); // floor top is y = 0.0
        // Solid wall at x = 2, y = 0..=2, z = -2..=2
        for y in 0..=2 {
            for z in -2..=2 {
                world.add_solid(IVec3::new(2, y, z));
            }
        }
        let rules = GameRules::default();
        let mut pc = PlayerController::new(Vec3::new(0.5, 1.5, 0.5));

        // Drop onto floor y = 0.0
        for _ in 0..60 {
            pc.step(&ControllerInput::default(), &rules, &world, 1.0 / 60.0);
        }
        assert!(pc.on_ground);
        assert!(pc.position.y.abs() < 1e-3, "y = {}", pc.position.y);

        // Walk toward +X wall (yaw = +PI/2 faces +X)
        let walk_x = ControllerInput {
            move_dir: Vec2::new(0.0, 1.0),
            yaw: std::f32::consts::FRAC_PI_2,
            ..Default::default()
        };
        for _ in 0..90 {
            pc.step(&walk_x, &rules, &world, 1.0 / 60.0);
        }
        // Wall starts at x = 2.0, player half-width = 0.3 -> max center x <= 1.7
        assert!(
            pc.position.x <= 1.701 && pc.position.x >= 1.68,
            "expected player stopped flush against wall at x~1.7, got {}",
            pc.position.x
        );
    }

    #[test]
    fn physics_step_up_and_ceiling_bonk() {
        // Step-up test: player walks on y=0.0 into a 0.5-block slab at (1, 0, 0) and then a raised
        // platform at x=2..=5, y=0 (+0.5 each <= step_height 0.6), climbing seamlessly 0.0 -> 0.5 -> 1.0!
        let mut world = TestWorld::flat(-1);
        world.add_slab(IVec3::new(1, 0, 0), 0.5);
        for x in 2..=5 {
            world.add_solid(IVec3::new(x, 0, 0));
        }
        let rules = GameRules::default();
        let mut pc = PlayerController::new(Vec3::new(0.5, 0.0, 0.5));
        pc.on_ground = true;

        let walk_x = ControllerInput {
            move_dir: Vec2::new(0.0, 1.0),
            yaw: std::f32::consts::FRAC_PI_2,
            ..Default::default()
        };
        for _ in 0..45 {
            pc.step(&walk_x, &rules, &world, 1.0 / 60.0);
        }
        assert!(
            pc.position.x > 2.0 && (pc.position.y - 1.0).abs() < 1e-3 && pc.on_ground,
            "expected smooth step-up onto slab (0.5) then block platform (1.0), got pos={:?}",
            pc.position
        );

        // Ceiling bonk: solid ceiling at y = 2 (spans [2.0, 3.0]), standing at y = 0.0 (head at 1.8)
        let mut ceil_world = TestWorld::flat(-1);
        for x in -1..=1 {
            for z in -1..=1 {
                ceil_world.add_solid(IVec3::new(x, 2, z));
            }
        }
        let mut pc2 = PlayerController::new(Vec3::new(0.5, 0.0, 0.5));
        pc2.on_ground = true;
        let jump_in = ControllerInput {
            jump: true,
            ..Default::default()
        };
        let mut peak_y = 0.0_f32;
        for _ in 0..30 {
            pc2.step(&jump_in, &rules, &ceil_world, 1.0 / 60.0);
            peak_y = peak_y.max(pc2.position.y);
        }
        // Head height 1.8 cannot exceed ceiling min 2.0 -> feet peak <= 0.2
        assert!(
            peak_y <= 0.205,
            "ceiling should block jump above y=0.2, got peak_y={peak_y}"
        );
    }

    #[test]
    fn physics_fall_damage_threshold_and_water_slows() {
        let world = TestWorld::flat(-1);
        let rules = GameRules::default();

        // Short fall (2.0 blocks < threshold 3.0) -> no fall damage
        let mut short_pc = PlayerController::new(Vec3::new(0.5, 2.0, 0.5));
        let mut short_events = Vec::new();
        for _ in 0..90 {
            short_events.extend(short_pc.step(&ControllerInput::default(), &rules, &world, 1.0 / 60.0));
        }
        assert!(short_pc.on_ground);
        assert!(short_events.is_empty());

        // Tall fall (8.0 blocks > threshold 3.0) -> emits FallDamage (~5.0 damage)
        let mut tall_pc = PlayerController::new(Vec3::new(0.5, 8.0, 0.5));
        let mut tall_events = Vec::new();
        for _ in 0..120 {
            tall_events.extend(tall_pc.step(&ControllerInput::default(), &rules, &world, 1.0 / 60.0));
        }
        assert!(tall_pc.on_ground);
        let fall_ev = tall_events.iter().find_map(|e| match e {
            GameEvent::FallDamage { distance, damage } => Some((*distance, *damage)),
            _ => None,
        });
        let (dist, dmg) = fall_ev.expect("expected FallDamage event on 8-block fall");
        assert!(dist >= 7.8 && dmg >= 4.5, "dist={dist}, dmg={dmg}");

        // Water slows horizontal movement compared to dry ground
        let mut water_world = TestWorld::flat(-1);
        for x in -2..=8 {
            for z in -2..=2 {
                water_world.add_fluid(IVec3::new(x, 0, z), Fluid::Water);
                water_world.add_fluid(IVec3::new(x, 1, z), Fluid::Water);
            }
        }
        let walk_z = ControllerInput {
            move_dir: Vec2::new(0.0, 1.0),
            yaw: 0.0,
            ..Default::default()
        };
        let mut dry_pc = PlayerController::new(Vec3::new(0.5, 0.0, 0.5));
        dry_pc.on_ground = true;
        let mut wet_pc = PlayerController::new(Vec3::new(0.5, 0.0, 0.5));
        wet_pc.on_ground = true;

        for _ in 0..60 {
            dry_pc.step(&walk_z, &rules, &world, 1.0 / 60.0);
            wet_pc.step(&walk_z, &rules, &water_world, 1.0 / 60.0);
        }
        assert!(
            wet_pc.position.z < dry_pc.position.z * 0.7,
            "water should slow player: wet_z={}, dry_z={}",
            wet_pc.position.z,
            dry_pc.position.z
        );
    }

    #[test]
    fn voxel_raycast_hits_block_face_and_respects_reach() {
        let mut world = TestWorld::flat(-1);
        world.add_solid(IVec3::new(3, 1, 0));

        let hit = voxel_raycast(Vec3::new(0.5, 1.5, 0.5), Vec3::X, 4.5, &world)
            .expect("should hit block at (3,1,0)");
        assert_eq!(hit.cell, IVec3::new(3, 1, 0));
        assert_eq!(hit.normal, IVec3::new(-1, 0, 0));
        assert_eq!(hit.place_cell(), IVec3::new(2, 1, 0));
        assert!((hit.distance - 2.5).abs() < 1e-3);

        // Out of reach
        assert!(voxel_raycast(Vec3::new(0.5, 1.5, 0.5), Vec3::X, 2.0, &world).is_none());
    }

    #[test]
    fn behavior_dispatch_and_serde_roundtrip() {
        let reg = BehaviorRegistry::default_behaviors();
        let val = reg.to_value();
        let back = BehaviorRegistry::from_value(&val).unwrap();
        assert_eq!(back, reg);

        let ctx = BehaviorContext::default();
        let torch_actions = reg.dispatch(
            &GameEvent::BlockPlaced {
                pos: [1, 2, 3],
                state: "minecraft:wall_torch[facing=north]".into(),
            },
            &ctx,
        );
        assert!(
            torch_actions
                .iter()
                .any(|a| matches!(a, BehaviorAction::ShowMessage { .. }))
        );

        let diamond_actions = reg.dispatch(
            &GameEvent::BlockBroken {
                pos: [0, -20, 0],
                state: "minecraft:deepslate_diamond_ore".into(),
            },
            &ctx,
        );
        assert!(diamond_actions.contains(&BehaviorAction::GiveItem {
            item: "minecraft:diamond".into(),
            count: 1,
        }));

        let lava_ctx = BehaviorContext {
            in_fluid: Fluid::Lava,
            ..Default::default()
        };
        let lava_actions = reg.dispatch(&GameEvent::Tick { dt: 0.05 }, &lava_ctx);
        assert!(
            lava_actions
                .iter()
                .any(|a| matches!(a, BehaviorAction::DamagePlayer { cause, .. } if cause == "lava"))
        );
    }

    #[test]
    fn stats_tick_damage_heal_and_regen() {
        let rules = GameRules::default();
        let mut stats = PlayerStats::new(&rules);
        assert_eq!(stats.damage(6.0), 6.0);
        assert_eq!(stats.health, 14.0);

        // Well-fed -> natural regen restores health over time
        stats.tick(4.0, &rules, false);
        assert!(stats.health > 15.0);
        let missing = rules.max_health - stats.health;
        assert!((stats.heal(100.0, &rules) - missing).abs() < 1e-4);
        assert_eq!(stats.health, rules.max_health);

        // Sprinting drains faster than idle
        let mut idle = PlayerStats::new(&rules);
        let mut sprint = PlayerStats::new(&rules);
        idle.saturation = 0.0;
        sprint.saturation = 0.0;
        idle.tick(10.0, &rules, false);
        sprint.tick(10.0, &rules, true);
        assert!(sprint.hunger < idle.hunger);
    }

    #[test]
    fn physics_jump_height_and_creative_flight() {
        let world = TestWorld::flat(-1);
        let rules = GameRules::default();
        let mut pc = PlayerController::new(Vec3::new(0.5, 0.0, 0.5));
        pc.on_ground = true;

        // Single jump: verify apex matches rules.jump_height (1.25) accurately
        let mut peak_y = 0.0_f32;
        for frame in 0..60 {
            let inp = ControllerInput {
                jump: frame == 0,
                ..Default::default()
            };
            pc.step(&inp, &rules, &world, 1.0 / 60.0);
            peak_y = peak_y.max(pc.position.y);
        }
        assert!(
            (peak_y - rules.jump_height).abs() < 0.03,
            "expected jump apex ~{}, got {peak_y}",
            rules.jump_height
        );

        // Flight allowed in Creative preset
        let creative = GameRules::creative();
        let mut fly_pc = PlayerController::new(Vec3::new(0.5, 0.0, 0.5));
        fly_pc.on_ground = true;
        fly_pc.step(
            &ControllerInput {
                fly_toggle: true,
                jump: true,
                ..Default::default()
            },
            &creative,
            &world,
            1.0 / 60.0,
        );
        assert!(fly_pc.flying);
        for _ in 0..30 {
            fly_pc.step(
                &ControllerInput {
                    jump: true,
                    ..Default::default()
                },
                &creative,
                &world,
                1.0 / 60.0,
            );
        }
        assert!(fly_pc.position.y > 2.0);
    }

    #[test]
    fn headless_egui_gameplay_panels_and_hud_render_cleanly() {
        let ctx = egui::Context::default();
        let mut rules = GameRules::default();
        let mut inv = Inventory::demo();
        let mut inv_state = InventoryScreenState::default();
        let mut reg = BehaviorRegistry::default_behaviors();
        let mut beh_state = BehaviorsPanelState::default();
        let mut stats = PlayerStats::new(&rules);
        stats.health = 15.0;
        stats.hunger = 13.0;
        stats.air = 6.5;

        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::Vec2::new(1440.0, 860.0),
            )),
            ..Default::default()
        };
        let no_icons = |_: &str| -> Option<(egui::TextureId, egui::Rect)> { None };
        let mut out = ctx.run_ui(raw, |ctx| {
            egui::Panel::left("rules").show(ctx, |ui| {
                let _ = rules_panel(ui, &mut rules);
            });
            egui::Panel::right("behaviors").show(ctx, |ui| {
                let _ = behaviors_panel(ui, &mut reg, &mut beh_state);
            });
            egui::CentralPanel::default().show(ctx, |ui| {
                let rect = ui.available_rect_before_wrap();
                hud(ui.painter(), rect, &stats, &inv, &no_icons);
            });
            let _ = inventory_screen(ctx, &mut inv, &mut inv_state, &no_icons, None);
        });
        out.textures_delta.clear();
    }
}
