//! **BlockSims — Suburban Life**
//!
//! Isometric *The Sims*-inspired life simulation technical demo running natively over
//! Horizon Minecraft 26.3 in MCBOX:
//! - Free-panning isometric camera (decoupled from the Sim, WASD/MMB pan, RMB orbit, wheel zoom,
//!   click Sim portrait / `Space` to glide to active Sim).
//! - Hand-crafted 2-story American suburban home with real-time `1F / 2F / Roof` floor switching
//!   and dynamic camera-aware `Walls Up / Cutaway / Walls Down` voxel diffing (`bulk_edit_blocks_fast`).
//! - 13 original Blockbench `.bbmodel` furniture, appliance, and suburban exterior assets.
//! - Radial Sims Pie Menu (`UiReactiveAnimator`), 6-slot Action Queue, multi-floor staircase
//!   pathfinding, 2 playable Sims (`Steve` & `Alex`), 6 Needs, Emotions, Moodlets, privacy mosaic,
//!   and floating 3D Emerald Plumbob.

#![forbid(unsafe_code)]

pub mod house;
pub mod sim;
pub mod types;
pub mod ui;

pub use house::{
    build_sims_initial_world_blocks, build_sims_suburban_blueprint, compute_cutaway_delta,
    cutaway_quadrant_for_yaw, default_sims_objects,
};
pub use types::{
    HouseBlockRole, SIMS_EXTENSION_KEY, SIMS_FLOOR1_Y_OFFSET, SIMS_FLOOR2_Y_OFFSET,
    SIMS_LOT_HALF_EXTENT, SimCharacter, SimEmotion, SimMoodlet, SimNeedKind, SimNeeds, SimPoseKind,
    SimQueuedAction, SimsActionKind, SimsConfig, SimsEngine, SimsFloorView, SimsInput, SimsObject,
    SimsPieMenu, SimsPieOption, SimsPropKind, SimsSoundEvent, SimsStepEvents, SimsTextureAtlas,
    SimsTimeSpeed, SimsUiAction, SimsWallMode, SimsWorldParticle, WallSide,
};
pub use ui::{
    draw_sims_hud_overlay, draw_sims_pie_menu_overlay, draw_sims_title_overlay,
    draw_sims_world_labels,
};
