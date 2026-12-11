use std::path::PathBuf;
use studio_world::catalog::{
    BlockCatalog, BlockCategory, BlockStateSpec, PropertyKind, classify, display_name,
    is_plant_or_flat_sprite,
};
use studio_world::panels::{
    CatalogPanelState, NewWorldProjectDraft, WorldProjectAction, catalog_panel, paint_block_icon,
    world_projects_panel,
};
use studio_world::scenes::{
    ShowcasePreset, WorldProject, WorldProjectManager, WorldTemplate, WorldTemplateKind,
    sanitize_folder_name,
};
use studio_world::seed_from_text;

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
    assert_eq!(
        display_name("minecraft:lily_of_the_valley"),
        "Lily Of The Valley"
    );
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
fn builtin_fallback_catalog_is_sleek_and_valid() {
    let catalog = BlockCatalog::builtin_fallback();
    assert_eq!(catalog.len(), 24);

    for cat in BlockCategory::ALL {
        if cat == BlockCategory::Modded {
            assert_eq!(catalog.count_in_category(Some(cat)), 0);
            continue;
        }
        assert!(
            catalog.count_in_category(Some(cat)) >= 3,
            "category {:?} should be represented in core fallback",
            cat
        );
    }
    assert_eq!(classify("refurbished_furniture:oak_chair"), BlockCategory::Modded);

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

    assert!(pos_stone_bricks < pos_smooth_stone);
    assert!(pos_smooth_stone < pos_cobblestone);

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
fn seed_from_text_is_deterministic_and_signed() {
    assert_eq!(seed_from_text(""), 0);
    assert_eq!(seed_from_text("   "), 0);
    assert_eq!(seed_from_text("12345"), 12345);
    assert_eq!(seed_from_text("  42 "), 42);
    assert_eq!(seed_from_text("-987654321"), -987_654_321);
    assert_eq!(
        seed_from_text("mc-rust-studio"),
        seed_from_text("mc-rust-studio")
    );
    assert_ne!(seed_from_text("world-a"), seed_from_text("world-b"));
}

#[test]
fn world_project_manager_sync_and_extension_roundtrip() {
    let mut mgr = WorldProjectManager::default();
    assert!(mgr.active_project().is_none());
    assert_eq!(WorldProjectManager::EXTENSION_KEY, "world_projects");

    let overworld = WorldProject::new(
        "My Overworld",
        WorldTemplate::VanillaOverworld {
            seed: 42,
            structures: true,
        },
    );
    assert_eq!(overworld.folder_name, "my_overworld");

    let mut superflat = WorldProject::new(
        "Stage Flat",
        WorldTemplate::Superflat {
            seed: 777,
            preset: "minecraft:bedrock,3*minecraft:stone;minecraft:plains".into(),
            structures: false,
        },
    );
    superflat.has_studio_dir = false;

    let void_proj = WorldProject::new(
        "Sky Studio",
        WorldTemplate::EmptyVoid {
            seed: 0,
            starter_platform: true,
        },
    );

    let islands_proj = WorldProject::new(
        "Floating Realm",
        WorldTemplate::FloatingIslands {
            seed: -1337,
            single_island_in_void: true,
        },
    );

    let mca_proj = WorldProject::new(
        "Imported World",
        WorldTemplate::McaImport {
            path: PathBuf::from("saves/legacy_world"),
        },
    );

    mgr.sync_from_disk_list(vec![
        overworld.clone(),
        superflat.clone(),
        void_proj.clone(),
        islands_proj.clone(),
        mca_proj.clone(),
    ]);
    assert_eq!(mgr.projects.len(), 5);
    assert!(mgr.select_by_id("sky_studio"));
    assert_eq!(mgr.active_project().unwrap().display_name, "Sky Studio");

    // Re-syncing in a new order preserves active project by ID
    mgr.sync_from_disk_list(vec![mca_proj.clone(), void_proj.clone(), overworld.clone()]);
    assert_eq!(mgr.active, 1);
    assert_eq!(mgr.active_project().unwrap().id, "sky_studio");

    // Extension JSON roundtrip
    let val = mgr
        .to_extension_value()
        .expect("serialize WorldProjectManager");
    let decoded =
        WorldProjectManager::from_extension_value(&val).expect("deserialize WorldProjectManager");
    assert_eq!(decoded, mgr);

    assert_eq!(sanitize_folder_name("  Hello, World!! 2026 "), "hello_world_2026");
    assert_eq!(sanitize_folder_name("!!!"), "studio_world");
}

#[test]
fn serde_roundtrips_catalog_and_world_templates() {
    let catalog = BlockCatalog::builtin_fallback();
    let json = serde_json::to_string(&catalog).expect("serialize BlockCatalog");
    let round: BlockCatalog = serde_json::from_str(&json).expect("deserialize BlockCatalog");
    assert_eq!(round, catalog);

    let templates = [
        WorldTemplate::VanillaOverworld {
            seed: -42,
            structures: true,
        },
        WorldTemplate::Superflat {
            seed: 100,
            preset: "minecraft:bedrock,2*minecraft:dirt,minecraft:grass_block;minecraft:plains"
                .into(),
            structures: false,
        },
        WorldTemplate::EmptyVoid {
            seed: 0,
            starter_platform: true,
        },
        WorldTemplate::FloatingIslands {
            seed: 9001,
            single_island_in_void: true,
        },
        WorldTemplate::McaImport {
            path: PathBuf::from("saves/demo"),
        },
    ];
    for t in &templates {
        let s = serde_json::to_string(t).expect("serialize WorldTemplate");
        let back: WorldTemplate = serde_json::from_str(&s).expect("deserialize WorldTemplate");
        assert_eq!(&back, t);
    }
}

#[test]
fn panel_states_sync_and_draft_builds_all_templates() {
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

    let mut draft = NewWorldProjectDraft::default();
    let before = draft.seed_input.clone();
    draft.randomize_seed();
    assert_ne!(draft.seed_input, before);

    for kind in WorldTemplateKind::ALL {
        draft.template_kind = kind;
        draft.mca_path = "saves/imported".into();
        let proj = draft.build_project();
        assert_eq!(proj.template.kind(), kind);
    }

    let _ = WorldProjectAction::RefreshProjects;
    for preset in ShowcasePreset::ALL {
        assert!(!preset.label().is_empty());
        assert!(!preset.subtitle().is_empty());
        assert!(!preset.badge().is_empty());
        assert!(!preset.folder_name().is_empty());
        let json = serde_json::to_string(&preset).expect("serialize ShowcasePreset");
        let back: ShowcasePreset = serde_json::from_str(&json).expect("deserialize ShowcasePreset");
        assert_eq!(back, preset);
        let action = WorldProjectAction::LaunchShowcase(preset);
        assert_eq!(action, WorldProjectAction::LaunchShowcase(preset));
    }
}

#[test]
fn egui_panels_render_without_panicking() {
    let ctx = egui::Context::default();
    let catalog = BlockCatalog::builtin_fallback();
    let mut cat_state = CatalogPanelState::default();
    cat_state.select_entry(catalog.get("minecraft:oak_stairs").unwrap());

    let mut mgr = WorldProjectManager::default();
    mgr.sync_from_disk_list(vec![
        WorldProject::new(
            "Overworld Studio",
            WorldTemplate::VanillaOverworld {
                seed: 42,
                structures: true,
            },
        ),
        WorldProject {
            has_studio_dir: false,
            ..WorldProject::new(
                "Vanilla Survival",
                WorldTemplate::Superflat {
                    seed: 1,
                    preset: "minecraft:bedrock,minecraft:grass_block;minecraft:plains".into(),
                    structures: false,
                },
            )
        },
    ]);
    let mut draft = NewWorldProjectDraft::default();

    for kind in WorldTemplateKind::ALL {
        draft.template_kind = kind;
        cat_state.compact_list_view = kind == WorldTemplateKind::Superflat;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.set_min_size(egui::vec2(300.0, 700.0));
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
                let _act = world_projects_panel(ui, &mut mgr, &mut draft);
            });
        });
        out.textures_delta.clear();
    }
}
