//! **MCBOX Survivors — Overworld Horde**
//!
//! Isometric Megabonk / Vampire Survivors-style wave survival game running natively over
//! real Horizon Minecraft 26.3 Overworld surface terrain (zero caves), real 3D posed mobs,
//! authentic Minecraft 26.3 sounds & runtime HUD sprites, Nano Banana 3 custom upgrade icons,
//! 3-card randomized Level-Up drafting, random interactive loot chests, and Champion bosses.

#![forbid(unsafe_code)]

pub mod sim;
pub mod types;
pub mod ui;
pub mod world;

pub use sim::build_upgrade_card_for_test;
pub use types::{
    ArmorSlot, ArmorTier, CardRarity, CardStatDelta, OverworldTileKind, OwnedWeapon,
    PassiveUpgradeKind, SURVIVORS_ARENA_HALF_EXTENT, SURVIVORS_EXTENSION_KEY, SURVIVORS_HERO_SKINS,
    SurvivorChainVfx, SurvivorEnemy, SurvivorEnemyKind, SurvivorFloatingNumber, SurvivorFoxState,
    SurvivorHitImpact, SurvivorOrb, SurvivorOrbKind, SurvivorProjectile, SurvivorProjectileKind,
    SurvivorShockwaveVfx, SurvivorSlashVfx, SurvivorSoundEvent, SurvivorSparkVfx,
    SurvivorWeaponKind, SurvivorWorldChest, SurvivorsConfig, SurvivorsDifficulty, SurvivorsEngine,
    SurvivorsInput, SurvivorsPhase, SurvivorsStepEvents, SurvivorsTextureAtlas, SurvivorsUiAction,
    UpgradeCard, UpgradePayload,
};
pub use ui::{
    draw_survivors_chest_reward_overlay, draw_survivors_floating_numbers,
    draw_survivors_gameover_overlay, draw_survivors_hud_overlay, draw_survivors_levelup_overlay,
    draw_survivors_pause_overlay, draw_survivors_title_overlay, draw_survivors_world_labels,
};
pub use world::{
    build_survivors_overworld_blocks, overworld_minimap_grid, overworld_surface_height,
    overworld_tile_kind,
};
