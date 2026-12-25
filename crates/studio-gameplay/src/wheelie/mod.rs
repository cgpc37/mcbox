//! **MCBOX Wheelie — Sky Balance** (`#![forbid(unsafe_code)]`)
//!
//! Sky-high Minecraft wheel-balancing obstacle course inspired by *Wheelie*:
//! - Inverted-pendulum lean-to-carve unicycle physics (`120 Hz` deterministic substeps)
//! - 10-segment sky course hovering over Minecraft's sunlit 3D clouds: Start Dock, floating
//!   wood/metal jumps, narrow oak balance beam, smooth 90° curved metallic grate & oak bridges,
//!   2 counter-rotating turntable discs, 3 giant swinging oak barrel-log pendulums on chains,
//!   and a festive pennant-bunting Finish Deck!
//! - Sleek curved navy top balance gauge (`Timer • Red Needle Arc • km/h`), pause modal, and
//!   reactive `"You made it across"` victory card powered by [`crate::ui_anim::UiReactiveAnimator`].

#![forbid(unsafe_code)]

pub mod course;
pub mod engine;
pub mod types;
pub mod ui;

pub use course::{build_wheelie_course, build_wheelie_world_blocks};
pub use engine::{WheelieEngine, format_wheelie_time};
pub use types::{
    WHEELIE_DEFAULT_ORIGIN_Y, WHEELIE_EXTENSION_KEY, WHEELIE_WHEEL_HALF_WIDTH,
    WHEELIE_WHEEL_RADIUS, WheelieCameraPose, WheelieCheckpoint, WheelieConfig, WheelieCourse,
    WheelieCurvedBridge, WheelieInput, WheelieParticle, WheeliePendulumDef, WheeliePhase,
    WheelieRectPlatform, WheelieRopeSpan, WheelieRotatingDisc, WheelieSoundEvent,
    WheelieStepEvents, WheelieSurfaceKind, WheelieSurfaceSample, WheelieUiAction,
};
pub use ui::draw_wheelie_hud_overlay;
