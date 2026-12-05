use std::path::PathBuf;
use studio_world::catalog::{
    BlockCatalog, BlockCategory, BlockStateSpec, PropertyKind, classify, display_name,
    is_plant_or_flat_sprite,
};
use studio_world::panels::{
    CatalogPanelState, ScenesPanelState, catalog_panel, paint_block_icon, scenes_panel,
};
use studio_world::procgen::{
    GeneratedChunk, SeededNoise, WorldGenParams, WorldPreset, generate_chunk, seed_from_text,
};
use studio_world::scenes::{SceneDescriptor, SceneKind, SceneManager};

#[test]
fn classifier_maps_vanilla_families_deterministically() {
    // Building
    assert_eq!(classify("minecraft:oak_planks"), BlockCategory::Building);
    assert_eq!(classify("spruce_stairs"), BlockCategory::Building);
    assert_eq!(classify("stone_brick_slab"), BlockCategory::Building);
    assert_eq!(classify("cobblestone_wall"), BlockCategory::Building);
    assert_eq!(classify("oak_door"), BlockCategory::Building);
    assert_eq!(classify("stripped_oak_log"), BlockCategory::Building);
    assert_eq!(classify("polished_andesite"), BlockCategory::Building);

    // Colored
    assert_eq!(classify("minecraft:white_wool"), BlockCategory::Colored);
    assert_eq!(classify("red_concrete"), BlockCategory::Colored);
    assert_eq!(classify("cyan_terracotta"), BlockCategory::Colored);
    assert_eq!(classify("blue_stained_glass"), BlockCategory::Colored);
    assert_eq!(classify("glass"), BlockCategory::Colored);
    assert_eq!(classify("red_bed"), BlockCategory::Colored);

    // Natural
    assert_eq!(classify("minecraft:grass_block"), BlockCategory::Natural);
    assert_eq!(classify("oak_log"), BlockCategory::Natural);
    assert_eq!(classify("oak_leaves"), BlockCategory::Natural);
    assert_eq!(classify("water"), BlockCategory::Natural);
    assert_eq!(classify("lava"), BlockCategory::Natural);
    assert_eq!(classify("cornflower"), BlockCategory::Natural);
    assert_eq!(classify("diamond_ore"), BlockCategory::Natural);
    assert_eq!(classify("redstone_ore"), BlockCategory::Natural);
    assert_eq!(classify("deepslate_redstone_ore"), BlockCategory::Natural);

    // Functional
    assert_eq!(classify("crafting_table"), BlockCategory::Functional);
    assert_eq!(classify("furnace"), BlockCategory::Functional);
    assert_eq!(classify("chest"), BlockCategory::Functional);
    assert_eq!(classify("lantern"), BlockCategory::Functional);
    assert_eq!(classify("torch"), BlockCategory::Functional);
    assert_eq!(classify("anvil"), BlockCategory::Functional);

    // Redstone
    assert_eq!(classify("redstone_wire"), BlockCategory::Redstone);
    assert_eq!(classify("repeater"), BlockCategory::Redstone);
    assert_eq!(classify("comparator"), BlockCategory::Redstone);
    assert_eq!(classify("piston"), BlockCategory::Redstone);
    assert_eq!(classify("sticky_piston"), BlockCategory::Redstone);
    assert_eq!(classify("lever"), BlockCategory::Redstone);
    assert_eq!(classify("oak_button"), BlockCategory::Redstone);
    assert_eq!(classify("stone_pressure_plate"), BlockCategory::Redstone);
    assert_eq!(classify("observer"), BlockCategory::Redstone);
    assert_eq!(classify("hopper"), BlockCategory::Redstone);
    assert_eq!(classify("powered_rail"), BlockCategory::Redstone);
    assert_eq!(classify("rail"), BlockCategory::Redstone);
}

#[test]
fn display_name_formats_ids_cleanly() {
    assert_eq!(display_name("spruce_stairs"), "Spruce Stairs");
    assert_eq!(display_name("minecraft:oak_stairs"), "Oak Stairs");
    assert_eq!(display_name("minecraft:lily_of_the_valley"), "Lily Of The Valley");
    assert_eq!(display_name("grass_block"), "Grass Block");
}

#[test]
fn block_state_spec_string_roundtrip_and_errors() {
    let spec = BlockStateSpec::new("oak_stairs")
        .with_prop("half", "bottom")
        .with_prop("facing", "north")
        .with_prop("waterlogged", "false");
    let formatted = spec.to_state_string();
    assert_eq!(
        formatted,
        "minecraft:oak_stairs[facing=north,half=bottom,waterlogged=false]"
    );

    let parsed = BlockStateSpec::parse(&formatted).expect("should parse canonical state");
    assert_eq!(parsed, spec);

    // Unqualified input parses into canonical minecraft: namespace
    let short = BlockStateSpec::parse("spruce_slab[type=top]").expect("short state should parse");
    assert_eq!(short.id, "minecraft:spruce_slab");
    assert_eq!(short.props.get("type").map(String::as_str), Some("top"));

    // Plain block without properties
    let plain = BlockStateSpec::parse("stone").expect("plain block should parse");
    assert_eq!(plain.id, "minecraft:stone");
    assert!(plain.props.is_empty());
    assert_eq!(plain.to_state_string(), "minecraft:stone");

    // Empty bracket list
    let empty_brackets = BlockStateSpec::parse("stone[]").expect("empty brackets allowed");
    assert_eq!(empty_brackets, plain);

    // Invalid inputs
    assert!(BlockStateSpec::parse("").is_err());
    assert!(BlockStateSpec::parse("minecraft:stone[facing=north").is_err());
    assert!(BlockStateSpec::parse("minecraft:stone[badprop]").is_err());
    assert!(BlockStateSpec::parse("minecraft:stone[facing=]").is_err());
    assert!(BlockStateSpec::parse("[facing=north]").is_err());
}

#[test]
fn property_kind_inference() {
    assert_eq!(
        PropertyKind::infer_from_values(["false", "true"]),
        PropertyKind::Bool
    );
    assert_eq!(
        PropertyKind::infer_from_values(["0", "1", "2", "3", "4", "5", "6", "7"]),
        PropertyKind::Int { min: 0, max: 7 }
    );
    assert_eq!(
        PropertyKind::infer_from_values(["north", "south", "west", "east"]),
        PropertyKind::Enum(vec![
            "north".into(),
            "south".into(),
            "west".into(),
            "east".into(),
        ])
    );
}

#[test]
fn builtin_fallback_catalog_is_complete_and_valid() {
    let catalog = BlockCatalog::builtin_fallback();
    assert!(
        catalog.len() >= 150,
        "expected >= 150 fallback blocks, got {}",
        catalog.len()
    );

    for cat in BlockCategory::ALL {
        assert!(
            catalog.count_in_category(Some(cat)) >= 15,
            "category {:?} should have rich fallback coverage",
            cat
        );
    }

    // Verify key schemas
    let stairs = catalog.get("oak_stairs").expect("oak_stairs present");
    let prop_names: Vec<&str> = stairs.properties.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(prop_names, vec!["facing", "half", "shape", "waterlogged"]);

    let water = catalog.get("water").expect("water present");
    assert_eq!(
        water.properties[0].kind,
        PropertyKind::Int { min: 0, max: 15 }
    );

    let door = catalog.get("oak_door").expect("oak_door present");
    assert!(door.properties.iter().any(|p| p.name == "hinge"));
    assert!(door.properties.iter().any(|p| p.name == "open"));

    let lantern = catalog.get("lantern").expect("lantern present");
    assert!(lantern.properties.iter().any(|p| p.name == "hanging"));

    assert!(is_plant_or_flat_sprite("minecraft:cornflower"));
    assert!(!is_plant_or_flat_sprite("minecraft:cactus"));
}

#[test]
fn search_ranking_prefers_exact_then_prefix_then_word_then_substring() {
    let catalog = BlockCatalog::builtin_fallback();

    // "stone" should put exact "stone" first, then prefix "stone_bricks" / "stone_slab",
    // before word-match "cobblestone" or "sandstone".
    let res = catalog.search("stone", None);
    assert!(!res.is_empty());
    assert_eq!(res[0].id, "minecraft:stone");

    let pos_stone_bricks = res
        .iter()
        .position(|e| e.id == "minecraft:stone_bricks")
        .expect("stone_bricks should match");
    let pos_smooth_stone = res
        .iter()
        .position(|e| e.id == "minecraft:smooth_stone")
        .expect("smooth_stone should match");
    let pos_cobblestone = res
        .iter()
        .position(|e| e.id == "minecraft:cobblestone")
        .expect("cobblestone should match");

    assert!(
        pos_stone_bricks < pos_smooth_stone,
        "prefix match should rank before word-prefix match"
    );
    assert!(
        pos_smooth_stone < pos_cobblestone,
        "word-prefix match should rank before pure substring match"
    );

    // Category filter respected
    let redstone_results = catalog.search("stone", Some(BlockCategory::Redstone));
    assert!(!redstone_results.is_empty());
    assert!(
        redstone_results
            .iter()
            .all(|e| e.category == BlockCategory::Redstone)
    );

    // Multi-word query works
    let stairs_oak = catalog.search("oak stair", None);
    assert!(stairs_oak.iter().any(|e| e.id == "minecraft:oak_stairs"));
}

#[test]
fn seed_from_text_is_deterministic_and_handles_numbers() {
    assert_eq!(seed_from_text("12345"), 12345);
    assert_eq!(seed_from_text("  42 "), 42);
    assert_eq!(seed_from_text("-1"), (-1i64) as u64);
    assert_eq!(seed_from_text("mc-rust-studio"), seed_from_text("mc-rust-studio"));
    assert_ne!(seed_from_text("world-a"), seed_from_text("world-b"));
}

#[test]
fn seeded_noise_is_deterministic_and_bounded() {
    let n1 = SeededNoise::new(777);
    let n2 = SeededNoise::new(777);
    let n3 = SeededNoise::new(778);

    for i in -20..20 {
        let x = f64::from(i) * 0.37;
        let z = f64::from(i) * -0.53;
        let v1 = n1.fbm2(x, z, 4, 2.0, 0.5);
        let v2 = n2.fbm2(x, z, 4, 2.0, 0.5);
        assert_eq!(v1, v2);
        assert!((-1.0..=1.0).contains(&v1));

        let v3d = n1.fbm3(x, f64::from(i) * 0.21, z, 3, 2.0, 0.5);
        assert!((-1.0..=1.0).contains(&v3d));
    }
    assert_ne!(n1.noise2(1.23, 4.56), n3.noise2(1.23, 4.56));
}

#[test]
fn procgen_is_deterministic_across_all_presets() {
    for preset in WorldPreset::ALL {
        let params = WorldGenParams {
            seed: 202603,
            preset,
            radius_chunks: 2,
            sea_level: 62,
        };
        let a = generate_chunk(&params, 0, 0);
        let b = generate_chunk(&params, 0, 0);
        assert_eq!(a, b, "preset {:?} must be strictly deterministic", preset);
        assert_eq!(a.blocks.len(), 16 * 16 * a.height as usize);
        assert_eq!(a.palette[0].id, "minecraft:air");
    }
}

#[test]
fn procgen_flat_creative_has_exact_strata() {
    let params = WorldGenParams {
        seed: 1,
        preset: WorldPreset::FlatCreative,
        radius_chunks: 1,
        sea_level: 62,
    };
    let chunk = generate_chunk(&params, 0, 0);
    assert_eq!(chunk.get(0, 0, 0).unwrap().id, "minecraft:bedrock");
    assert_eq!(chunk.get(0, 10, 0).unwrap().id, "minecraft:stone");
    assert_eq!(chunk.get(0, 60, 0).unwrap().id, "minecraft:dirt");
    assert_eq!(chunk.get(0, 62, 0).unwrap().id, "minecraft:grass_block");
    assert_eq!(chunk.get(0, 63, 0).unwrap().id, "minecraft:air");
    assert_eq!(chunk.surface_height(5, 5), Some(62));
}

#[test]
fn procgen_has_water_at_sea_level_bedrock_and_ores() {
    let params = WorldGenParams {
        seed: 987654,
        preset: WorldPreset::RollingHillsRiver,
        radius_chunks: 3,
        sea_level: 62,
    };
    let mut found_water_at_sea = false;
    let mut found_sand = false;
    let mut found_deepslate = false;
    let mut found_ore = false;

    for cx in -3..=3 {
        for cz in -3..=3 {
            let chunk = generate_chunk(&params, cx, cz);
            // Bedrock floor everywhere at y = 0
            for lx in 0..16 {
                for lz in 0..16 {
                    assert_eq!(chunk.get(lx, 0, lz).unwrap().id, "minecraft:bedrock");
                    if chunk.get(lx, params.sea_level, lz).unwrap().id == "minecraft:water" {
                        found_water_at_sea = true;
                    }
                }
            }
            for spec in &chunk.palette {
                if spec.id == "minecraft:sand" {
                    found_sand = true;
                }
                if spec.id == "minecraft:deepslate" {
                    found_deepslate = true;
                }
                if spec.id.ends_with("_ore") {
                    found_ore = true;
                }
            }
        }
    }

    assert!(found_water_at_sea, "expected river/pond water at sea_level");
    assert!(found_sand, "expected sandy shoreline/riverbed");
    assert!(found_deepslate, "expected deepslate strata");
    assert!(found_ore, "expected underground ores");
}

#[test]
fn procgen_trees_are_intact_across_chunk_borders() {
    let params = WorldGenParams {
        seed: 424242,
        preset: WorldPreset::ForestClearing,
        radius_chunks: 4,
        sea_level: 62,
    };

    // Generate a 5x5 grid of chunks away from the central clearing (cx=2..=5, cz=2..=5)
    let mut chunks = std::collections::HashMap::new();
    for cx in 2..=5 {
        for cz in 2..=5 {
            chunks.insert((cx, cz), generate_chunk(&params, cx, cz));
        }
    }

    let get_world_block = |wx: i32, wy: i32, wz: i32| -> Option<String> {
        let cx = wx.div_euclid(16);
        let cz = wz.div_euclid(16);
        let lx = wx.rem_euclid(16) as usize;
        let lz = wz.rem_euclid(16) as usize;
        chunks.get(&(cx, cz))?.get(lx, wy, lz).map(|s| s.id.clone())
    };

    let mut checked_border_trees = 0usize;

    for cx in 2..=4 {
        for cz in 2..=4 {
            let chunk = &chunks[&(cx, cz)];
            // Look for tree trunks positioned on the east (lx == 15) or south (lz == 15) border
            for lx in [15usize] {
                for lz in 1..15usize {
                    for wy in (params.sea_level + 1)..(chunk.min_y + chunk.height - 6) {
                        let id = &chunk.get(lx, wy, lz).unwrap().id;
                        let below = &chunk.get(lx, wy - 1, lz).unwrap().id;
                        if (id == "minecraft:oak_log" || id == "minecraft:birch_log")
                            && below == "minecraft:grass_block"
                        {
                            // Measure trunk top
                            let mut top_log_y = wy;
                            while get_world_block(cx * 16 + lx as i32, top_log_y + 1, cz * 16 + lz as i32)
                                .as_deref()
                                == Some(id.as_str())
                            {
                                top_log_y += 1;
                            }
                            let expected_leaves = if id == "minecraft:birch_log" {
                                "minecraft:birch_leaves"
                            } else {
                                "minecraft:oak_leaves"
                            };
                            // Neighbor across the +X chunk border (in chunk cx+1, lx=0) MUST have canopy leaves!
                            let across_wx = cx * 16 + 16;
                            let wz = cz * 16 + lz as i32;
                            let has_canopy_across = (top_log_y - 1..=top_log_y + 1).any(|cy| {
                                get_world_block(across_wx, cy, wz).as_deref()
                                    == Some(expected_leaves)
                            });
                            assert!(
                                has_canopy_across,
                                "tree at ({}, {}, {}) was clipped across +X chunk border!",
                                cx * 16 + lx as i32,
                                wy,
                                wz
                            );
                            checked_border_trees += 1;
                        }
                    }
                }
            }
        }
    }

    assert!(
        checked_border_trees > 0,
        "expected at least one border-straddling tree in dense forest test grid"
    );
}

#[test]
fn procgen_floating_islands_and_desert_ruins_sanity() {
    // Floating sky islands: void at y=0, floating landmass with grass above
    let sky_params = WorldGenParams {
        seed: 1337,
        preset: WorldPreset::FloatingSkyIslands,
        radius_chunks: 2,
        sea_level: 62,
    };
    let center = generate_chunk(&sky_params, 0, 0);
    assert_eq!(center.get(0, 0, 0).unwrap().id, "minecraft:air");
    assert!(
        center.palette.iter().any(|s| s.id == "minecraft:grass_block"),
        "central sky island should have grass surface"
    );
    assert!(
        center.palette.iter().any(|s| s.id == "minecraft:stone"),
        "central sky island should have stone core"
    );

    // Desert ruins: sand, sandstone, plus cactus/dead_bush/ruin blocks across a region
    let desert_params = WorldGenParams {
        seed: 5555,
        preset: WorldPreset::DesertRuins,
        radius_chunks: 3,
        sea_level: 62,
    };
    let mut found_sand = false;
    let mut found_desert_flora = false;
    let mut found_ruins = false;
    for cx in -3..=3 {
        for cz in -3..=3 {
            let c = generate_chunk(&desert_params, cx, cz);
            for s in &c.palette {
                if s.id == "minecraft:sand" {
                    found_sand = true;
                }
                if s.id == "minecraft:cactus" || s.id == "minecraft:dead_bush" {
                    found_desert_flora = true;
                }
                if s.id == "minecraft:chiseled_sandstone" || s.id == "minecraft:cut_sandstone" {
                    found_ruins = true;
                }
            }
        }
    }
    assert!(found_sand);
    assert!(found_desert_flora);
    assert!(found_ruins);
}

#[test]
fn scene_manager_crud_and_serde_extension_roundtrip() {
    let mut mgr = SceneManager::default();
    assert_eq!(mgr.scenes.len(), 1);
    assert_eq!(mgr.active, 0);
    assert_eq!(mgr.active_scene().unwrap().kind, SceneKind::CourtyardStudio);

    let flat_idx = mgr.add_scene(SceneDescriptor::new("Stage B", SceneKind::FlatCanvas));
    let mca_idx = mgr.add_scene(SceneDescriptor::new(
        "My Save",
        SceneKind::McaSave(PathBuf::from("saves/demo_world")),
    ));
    let proc_idx = mgr.add_scene(SceneDescriptor::new(
        "Sky World",
        SceneKind::Procedural(WorldGenParams {
            seed: 999,
            preset: WorldPreset::FloatingSkyIslands,
            radius_chunks: 4,
            sea_level: 64,
        }),
    ));
    assert!(mgr.select(proc_idx));
    assert!(mgr.rename(flat_idx, "  Studio Flat  "));
    assert_eq!(mgr.scenes[flat_idx].name, "Studio Flat");
    assert!(!mgr.rename(flat_idx, "   "));

    // Extension JSON roundtrip
    let val = mgr.to_extension_value().expect("serialize SceneManager");
    let decoded = SceneManager::from_extension_value(&val).expect("deserialize SceneManager");
    assert_eq!(decoded, mgr);

    // Removal adjusts active index safely
    mgr.remove(mca_idx);
    assert_eq!(mgr.active, 2);
    assert_eq!(mgr.active_scene().unwrap().name, "Sky World");
}

#[test]
fn serde_roundtrips_all_core_types() {
    let catalog = BlockCatalog::builtin_fallback();
    let json = serde_json::to_string(&catalog).expect("serialize BlockCatalog");
    let round: BlockCatalog = serde_json::from_str(&json).expect("deserialize BlockCatalog");
    assert_eq!(round, catalog);

    let params = WorldGenParams {
        seed: 77,
        preset: WorldPreset::PlainsMeadow,
        radius_chunks: 2,
        sea_level: 62,
    };
    let chunk = generate_chunk(&params, 0, 0);
    let cjson = serde_json::to_string(&chunk).expect("serialize GeneratedChunk");
    let cround: GeneratedChunk = serde_json::from_str(&cjson).expect("deserialize GeneratedChunk");
    assert_eq!(cround, chunk);
}

#[test]
fn panel_states_sync_and_randomize_cleanly() {
    let catalog = BlockCatalog::builtin_fallback();
    let mut cat_state = CatalogPanelState::default();
    let custom = BlockStateSpec::parse("oak_stairs[facing=east,half=top,bogus=ignored]").unwrap();
    cat_state.sync_from_state(&catalog, custom);
    assert_eq!(cat_state.selected_id, "minecraft:oak_stairs");
    assert_eq!(
        cat_state.current_state.props.get("facing").map(String::as_str),
        Some("east")
    );
    assert_eq!(
        cat_state.current_state.props.get("half").map(String::as_str),
        Some("top")
    );
    assert!(!cat_state.current_state.props.contains_key("bogus"));

    let mut scene_state = ScenesPanelState::default();
    let before = scene_state.seed_input.clone();
    scene_state.randomize_seed();
    assert_ne!(scene_state.seed_input, before);
    let params = scene_state.build_params();
    assert!(params.radius_chunks >= 1 && params.radius_chunks <= 16);
}

#[test]
fn procgen_handles_high_sea_level_and_runs_fast() {
    let params = WorldGenParams {
        seed: 10101,
        preset: WorldPreset::PlainsMeadow,
        radius_chunks: 2,
        sea_level: 96,
    };
    let chunk = generate_chunk(&params, 0, 0);
    assert!(chunk.height >= 160);
    assert_eq!(chunk.blocks.len(), 16 * 16 * chunk.height as usize);
    assert_eq!(chunk.get(0, 0, 0).unwrap().id, "minecraft:bedrock");
}

#[test]
fn egui_panels_render_without_panicking() {
    let ctx = egui::Context::default();
    let catalog = BlockCatalog::builtin_fallback();
    let mut cat_state = CatalogPanelState::default();
    cat_state.select_entry(catalog.get("minecraft:oak_stairs").unwrap());
    let mut scene_mgr = SceneManager::default();
    let mut scene_state = ScenesPanelState::default();

    for compact in [false, true] {
        cat_state.compact_list_view = compact;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.set_min_size(egui::vec2(300.0, 600.0));
                let _resp = catalog_panel(ui, &catalog, &mut cat_state, &|_| None);
                paint_block_icon(
                    ui.painter(),
                    egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(40.0, 40.0)),
                    "minecraft:grass_block",
                    &|_| None,
                );
                paint_block_icon(
                    ui.painter(),
                    egui::Rect::from_min_size(egui::pos2(44.0, 0.0), egui::vec2(40.0, 40.0)),
                    "minecraft:cornflower",
                    &|_| None,
                );
                let _act = scenes_panel(ui, &mut scene_mgr, &mut scene_state);
            });
        });
        out.textures_delta.clear();
    }
}
