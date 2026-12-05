//! Iris / OptiFine shader pack loader bridge for `studio-horizon`.
//!
//! Opens `.zip` or folder shader packs (e.g., Complementary Reimagined, BSL, Hysteria) via
//! `horizon_shaders` and submits them asynchronously to Horizon's `Renderer::load_shader_pack`.

use horizon_assets::resource_source::ResourceRoot;
use horizon_client_render::{
    assets::{Assets, RenderAssets},
    biome::Biomes,
    gfx::Renderer,
};
use horizon_shaders::{BlockIds, Macros, Pack, Properties, dimension_folder_named, load_post};
use std::path::Path;
use std::time::Instant;

/// Starts loading an Iris/OptiFine shader pack asynchronously on Horizon's background builder thread.
pub fn start_shader_pack(
    renderer: &mut Renderer,
    path: &Path,
    assets: &Assets,
    render: &RenderAssets,
    biomes: &Biomes,
    source: &ResourceRoot,
) -> Result<String, String> {
    let label = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());

    let pack = Pack::open(path).map_err(|e| format!("Failed to open shader pack {label}: {e}"))?;
    let mut macros = Macros::standard();
    renderer.define_pack_macros(&mut macros);
    let (properties, _notes) = horizon_shaders::read_properties(&pack, &mut macros);

    let separate_ao = properties
        .get("separateAo")
        .is_some_and(|v| v.trim() == "true");
    renderer.set_separate_ao(separate_ao);
    renderer.set_pack_lava_layers(
        ["lava_still", "lava_flow"]
            .iter()
            .filter_map(|f| {
                let name = format!("minecraft:block/{f}");
                render.sprite_layers.get(&name).map(|&l| l as u16)
            })
            .collect(),
    );

    let dimension = 0; // Overworld
    let folder = dimension_folder_named(&pack, "minecraft:overworld", dimension);
    let inputs = renderer.pack_inputs();
    let mut post = load_post(&pack, &folder, &properties, &macros, &inputs);

    let read = |namespace: &str, rel: &str| {
        source
            .source()
            .read(&format!("assets/{namespace}/{rel}"))
            .ok()
    };
    let _ = horizon_shaders::resolve_resources(&mut post.textures, &read);

    let biome_names: Vec<&str> = biomes.list.iter().map(|b| b.name.as_str()).collect();
    post.custom.set_biomes(&biome_names);

    let block_props = pack.read_text("block.properties").unwrap_or_default();
    let ids = BlockIds::parse(&Properties::parse(&block_props, &macros));
    let table = build_terrain_state_ids(assets, &ids);

    renderer.load_shader_pack(dimension, post, table, label.clone(), Instant::now());
    Ok(label)
}

/// Disables any active shader pack and returns to vanilla rendering.
pub fn disable_shader_pack(renderer: &mut Renderer) {
    renderer.drop_shader_packs();
    let _ = renderer.set_shader_pack(0, None, &[]);
}

/// Maps each block state id in Horizon's registry to its `(block_id, meta)` pair for `mc_Entity`.
fn build_terrain_state_ids(assets: &Assets, ids: &BlockIds) -> Vec<i32> {
    let count = assets.registry.len();
    let mut table = vec![-1i32; count * 2];
    if ids.is_empty() {
        return table;
    }
    let plain = ids.plain();
    for raw in 0..count {
        let state_id = horizon_world::registry::BlockStateId(raw as u32);
        if let Some(st) = assets.registry.state(state_id)
            && let Some(&mapped) = plain.get(st.name.as_str())
        {
            table[raw * 2] = mapped;
            table[raw * 2 + 1] = 0;
        }
    }
    table
}
