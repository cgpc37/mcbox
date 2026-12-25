//! Shared data model, 2-story house floor/wall visibility schema, interactive furniture catalog,
//! Sims Needs/Emotions/Moodlets, Action Queue, Radial Pie Menu, input, and events contract
//! for **BlockSims — Suburban Life** (`#![forbid(unsafe_code)]`).

use egui::{Pos2, TextureId};
use glam::{IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Extension key used when persisting [`SimsConfig`] inside `Sequence.extensions`.
pub const SIMS_EXTENSION_KEY: &str = "sims_config";

/// Half-extent (in blocks from lot origin) of the suburban American residential plot (`49 × 49`).
pub const SIMS_LOT_HALF_EXTENT: i32 = 24;

/// Relative ground floor walkable surface Y (`origin.y + 1` = 65).
pub const SIMS_FLOOR1_Y_OFFSET: i32 = 1;

/// Relative second floor walkable surface Y (`origin.y + 6` = 70).
pub const SIMS_FLOOR2_Y_OFFSET: i32 = 6;

/// Which vertical floor level the user is currently viewing (`PageUp` / `PageDown` or UI).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
pub enum SimsFloorView {
    /// Ground floor only (Floor 2 & Roof cleanly hidden).
    #[default]
    Floor1,
    /// Up to Second floor (Roof cleanly hidden; Floor 1 & Floor 2 visible).
    Floor2,
    /// Complete exterior house including pitched American gable roof & dormer.
    Roof,
}

impl SimsFloorView {
    pub fn label(self) -> &'static str {
        match self {
            Self::Floor1 => "1F",
            Self::Floor2 => "2F",
            Self::Roof => "ROOF",
        }
    }

    pub fn full_label(self) -> &'static str {
        match self {
            Self::Floor1 => "Floor 1 (Ground)",
            Self::Floor2 => "Floor 2 (Upstairs)",
            Self::Roof => "Full House (Roof)",
        }
    }

    pub fn up(self) -> Self {
        match self {
            Self::Floor1 => Self::Floor2,
            Self::Floor2 | Self::Roof => Self::Roof,
        }
    }

    pub fn down(self) -> Self {
        match self {
            Self::Roof => Self::Floor2,
            Self::Floor2 | Self::Floor1 => Self::Floor1,
        }
    }

    pub fn max_visible_floor(self) -> u8 {
        match self {
            Self::Floor1 => 1,
            Self::Floor2 => 2,
            Self::Roof => 3,
        }
    }
}

/// Classic Sims 3-state wall visibility mode (`Home` / `End` or top-right HUD buttons).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SimsWallMode {
    /// Full-height walls standing on all sides.
    WallsUp,
    /// Dynamic camera-aware cutaway: front-facing walls toward the camera lower to 1-block stubs!
    #[default]
    Cutaway,
    /// All house walls on active floor lowered to sleek 1-block baseboards.
    WallsDown,
}

impl SimsWallMode {
    pub const ALL: [Self; 3] = [Self::WallsUp, Self::Cutaway, Self::WallsDown];

    pub fn label(self) -> &'static str {
        match self {
            Self::WallsUp => "Walls Up",
            Self::Cutaway => "Cutaway",
            Self::WallsDown => "Walls Down",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::WallsUp => Self::Cutaway,
            Self::Cutaway => Self::WallsDown,
            Self::WallsDown => Self::WallsUp,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::WallsUp => Self::WallsDown,
            Self::Cutaway => Self::WallsUp,
            Self::WallsDown => Self::Cutaway,
        }
    }
}

/// Simulation clock speed multiplier (`Pause`, `1x`, `2x`, `3x Ultra`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SimsTimeSpeed {
    Paused,
    #[default]
    Normal1x,
    Fast2x,
    Ultra3x,
}

impl SimsTimeSpeed {
    pub fn multiplier(self) -> f32 {
        match self {
            Self::Paused => 0.0,
            Self::Normal1x => 1.0,
            Self::Fast2x => 2.5,
            Self::Ultra3x => 5.5,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Paused => "PAUSED",
            Self::Normal1x => "1x",
            Self::Fast2x => "2x",
            Self::Ultra3x => "3x",
        }
    }
}

/// The 6 classic Sims physiological & psychological Needs (`0.0..=100.0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SimNeedKind {
    Bladder,
    Hunger,
    Energy,
    Fun,
    Social,
    Hygiene,
}

impl SimNeedKind {
    pub const ALL: [Self; 6] = [
        Self::Bladder,
        Self::Hunger,
        Self::Energy,
        Self::Fun,
        Self::Social,
        Self::Hygiene,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Bladder => "Bladder",
            Self::Hunger => "Hunger",
            Self::Energy => "Energy",
            Self::Fun => "Fun",
            Self::Social => "Social",
            Self::Hygiene => "Hygiene",
        }
    }

    pub fn icon_key(self) -> &'static str {
        match self {
            Self::Bladder => "sims:icon_need_bladder",
            Self::Hunger => "sims:icon_need_hunger",
            Self::Energy => "sims:icon_need_energy",
            Self::Fun => "sims:icon_need_fun",
            Self::Social => "sims:icon_need_social",
            Self::Hygiene => "sims:icon_need_hygiene",
        }
    }
}

/// Complete 6-Need state vector for a Sim (`0.0` critical .. `100.0` full).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimNeeds {
    pub bladder: f32,
    pub hunger: f32,
    pub energy: f32,
    pub fun: f32,
    pub social: f32,
    pub hygiene: f32,
}

impl Default for SimNeeds {
    fn default() -> Self {
        Self {
            bladder: 68.0,
            hunger: 62.0,
            energy: 78.0,
            fun: 64.0,
            social: 72.0,
            hygiene: 76.0,
        }
    }
}

impl SimNeeds {
    pub fn get(self, kind: SimNeedKind) -> f32 {
        match kind {
            SimNeedKind::Bladder => self.bladder,
            SimNeedKind::Hunger => self.hunger,
            SimNeedKind::Energy => self.energy,
            SimNeedKind::Fun => self.fun,
            SimNeedKind::Social => self.social,
            SimNeedKind::Hygiene => self.hygiene,
        }
    }

    pub fn set(&mut self, kind: SimNeedKind, value: f32) {
        let v = value.clamp(0.0, 100.0);
        match kind {
            SimNeedKind::Bladder => self.bladder = v,
            SimNeedKind::Hunger => self.hunger = v,
            SimNeedKind::Energy => self.energy = v,
            SimNeedKind::Fun => self.fun = v,
            SimNeedKind::Social => self.social = v,
            SimNeedKind::Hygiene => self.hygiene = v,
        }
    }

    pub fn add(&mut self, kind: SimNeedKind, delta: f32) {
        let cur = self.get(kind);
        self.set(kind, cur + delta);
    }

    pub fn average(self) -> f32 {
        (self.bladder + self.hunger + self.energy + self.fun + self.social + self.hygiene) / 6.0
    }

    pub fn lowest(self) -> (SimNeedKind, f32) {
        let mut min_k = SimNeedKind::Bladder;
        let mut min_v = self.bladder;
        for &k in &SimNeedKind::ALL[1..] {
            let v = self.get(k);
            if v < min_v {
                min_v = v;
                min_k = k;
            }
        }
        (min_k, min_v)
    }
}

/// Active Sims emotion tinting the portrait card & driving Plumbob mood color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SimEmotion {
    #[default]
    Happy,
    Fine,
    Inspired,
    Energized,
    Playful,
    Sleepy,
    Uncomfortable,
}

impl SimEmotion {
    pub fn label(self) -> &'static str {
        match self {
            Self::Happy => "HAPPY",
            Self::Fine => "FINE",
            Self::Inspired => "INSPIRED",
            Self::Energized => "ENERGIZED",
            Self::Playful => "PLAYFUL",
            Self::Sleepy => "SLEEPY",
            Self::Uncomfortable => "UNCOMFORTABLE",
        }
    }

    pub fn banner_rgb(self) -> [u8; 3] {
        match self {
            Self::Happy => [46, 198, 92],
            Self::Fine => [120, 166, 198],
            Self::Inspired => [52, 186, 214],
            Self::Energized => [138, 214, 46],
            Self::Playful => [194, 96, 232],
            Self::Sleepy => [82, 118, 196],
            Self::Uncomfortable => [234, 128, 42],
        }
    }

    /// Floating 3D Plumbob RGB color (`0.0..=1.0`) reflecting overall Sim well-being.
    pub fn plumbob_rgb01(self, avg_need: f32) -> [f32; 3] {
        if avg_need < 24.0 {
            [0.96, 0.22, 0.18] // Critical red Plumbob!
        } else if avg_need < 44.0 {
            [0.98, 0.64, 0.14] // Warning amber-orange Plumbob
        } else if avg_need < 64.0 {
            [0.78, 0.94, 0.18] // Lime-yellow Plumbob
        } else {
            match self {
                Self::Inspired => [0.22, 0.92, 0.88],
                Self::Playful => [0.76, 0.44, 0.98],
                _ => [0.16, 0.94, 0.36], // Iconic bright Emerald Plumbob!
            }
        }
    }
}

/// Temporary emotional moodlet chip displayed next to the Sim portrait.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimMoodlet {
    pub title: String,
    pub emotion: SimEmotion,
    pub strength: u8,
    pub remaining_s: f32,
}

/// Interactive & decorative Blockbench `.bbmodel` furniture, appliances & exterior props placed in the house.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SimsPropKind {
    // ── Original 13 Core Interactive Appliances & Furniture ─────────────────
    Toilet,
    VanitySink,
    ShowerTub,
    Fridge,
    StoveOven,
    DiningTable,
    Sofa,
    TvStand,
    DoubleBed,
    PcDesk,
    Bookshelf,
    Mailbox,
    BbqGrill,
    // ── V2 Living Room, Entryway & Wall Decor (7 Assets) ────────────────────
    CoffeeTable,
    Armchair,
    FloorLamp,
    PottedPlant,
    CoatRackBench,
    WallPainting,
    WallShelf,
    // ── V2 Kitchen, Master Bedroom & Study (7 Assets) ───────────────────────
    KitchenCounterSink,
    WallCabinets,
    NightstandLamp,
    DresserMirror,
    BedroomBench,
    StandingMirror,
    OfficeCabinet,
    // ── V2 Bath & Suburban Exterior Lot (7 Assets) ──────────────────────────
    BathTowelHamper,
    SuburbanCar,
    CurbBins,
    PorchRocker,
    GardenLampPost,
    FlowerPlanter,
    PatioUmbrellaSet,
    // ── V3 Iconic The Sims Decorative & Interactive Assets (14 Assets) ──────
    BrickFireplace,
    UprightPiano,
    ChessTable,
    PaintingEasel,
    FishAquarium,
    GrandfatherClock,
    HiFiStereo,
    LaundrySet,
    WindowCurtains,
    SideEndTable,
    PantryCart,
    CatTreePetBed,
    TreadmillGym,
    WallPhotoCollage,
}

impl SimsPropKind {
    pub const ALL: [Self; 48] = [
        Self::Toilet,
        Self::VanitySink,
        Self::ShowerTub,
        Self::Fridge,
        Self::StoveOven,
        Self::DiningTable,
        Self::Sofa,
        Self::TvStand,
        Self::DoubleBed,
        Self::PcDesk,
        Self::Bookshelf,
        Self::Mailbox,
        Self::BbqGrill,
        Self::CoffeeTable,
        Self::Armchair,
        Self::FloorLamp,
        Self::PottedPlant,
        Self::CoatRackBench,
        Self::WallPainting,
        Self::WallShelf,
        Self::KitchenCounterSink,
        Self::WallCabinets,
        Self::NightstandLamp,
        Self::DresserMirror,
        Self::BedroomBench,
        Self::StandingMirror,
        Self::OfficeCabinet,
        Self::BathTowelHamper,
        Self::SuburbanCar,
        Self::CurbBins,
        Self::PorchRocker,
        Self::GardenLampPost,
        Self::FlowerPlanter,
        Self::PatioUmbrellaSet,
        Self::BrickFireplace,
        Self::UprightPiano,
        Self::ChessTable,
        Self::PaintingEasel,
        Self::FishAquarium,
        Self::GrandfatherClock,
        Self::HiFiStereo,
        Self::LaundrySet,
        Self::WindowCurtains,
        Self::SideEndTable,
        Self::PantryCart,
        Self::CatTreePetBed,
        Self::TreadmillGym,
        Self::WallPhotoCollage,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Toilet => "Porcelain Toilet",
            Self::VanitySink => "Vanity Sink",
            Self::ShowerTub => "Steam Shower",
            Self::Fridge => "Refrigerator",
            Self::StoveOven => "Range & Oven",
            Self::DiningTable => "Dining Table",
            Self::Sofa => "Living Room Sofa",
            Self::TvStand => "Flatscreen TV",
            Self::DoubleBed => "Master Double Bed",
            Self::PcDesk => "Home Office PC",
            Self::Bookshelf => "Oak Bookshelf",
            Self::Mailbox => "Suburban Mailbox",
            Self::BbqGrill => "Backyard BBQ Grill",
            Self::CoffeeTable => "Oak Coffee Table",
            Self::Armchair => "Cozy Reading Armchair",
            Self::FloorLamp => "Standing Floor Lamp",
            Self::PottedPlant => "Potted Monstera Plant",
            Self::CoatRackBench => "Entryway Bench & Rack",
            Self::WallPainting => "Framed Landscape Art",
            Self::WallShelf => "Floating Decor Shelf",
            Self::KitchenCounterSink => "Kitchen Counter & Espresso",
            Self::WallCabinets => "Upper Kitchen Cabinets",
            Self::NightstandLamp => "Bedside Nightstand Lamp",
            Self::DresserMirror => "Oak Dresser & Vanity",
            Self::BedroomBench => "Tufted Bedroom Bench",
            Self::StandingMirror => "Full-Length Mirror",
            Self::OfficeCabinet => "Office Cabinet & Printer",
            Self::BathTowelHamper => "Towel Shelf & Hamper",
            Self::SuburbanCar => "Suburban Family Sedan",
            Self::CurbBins => "Trash & Recycling Bins",
            Self::PorchRocker => "Porch Rocking Chair",
            Self::GardenLampPost => "Suburban Lamp Post",
            Self::FlowerPlanter => "Cedar Flower Planter",
            Self::PatioUmbrellaSet => "Backyard Patio Table",
            Self::BrickFireplace => "Suburban Brick Fireplace",
            Self::UprightPiano => "Mahogany Upright Piano",
            Self::ChessTable => "Inlaid Chess Table",
            Self::PaintingEasel => "Artist Painting Easel",
            Self::FishAquarium => "Tropical Fish Aquarium",
            Self::GrandfatherClock => "Heirloom Grandfather Clock",
            Self::HiFiStereo => "Retro Hi-Fi Stereo",
            Self::LaundrySet => "Washer & Dryer Set",
            Self::WindowCurtains => "Pleated Linen Curtains",
            Self::SideEndTable => "End Table & Floral Vase",
            Self::PantryCart => "Kitchen Spice & Toaster Cart",
            Self::CatTreePetBed => "Cozy Cat Tree & Pet Bed",
            Self::TreadmillGym => "Home Gym Treadmill",
            Self::WallPhotoCollage => "Family Photo Gallery",
        }
    }

    pub fn bbmodel_rel_path(self) -> &'static str {
        match self {
            Self::Toilet => "assets/models/sims/sims_toilet.bbmodel",
            Self::VanitySink => "assets/models/sims/sims_vanity_sink.bbmodel",
            Self::ShowerTub => "assets/models/sims/sims_shower_tub.bbmodel",
            Self::Fridge => "assets/models/sims/sims_fridge.bbmodel",
            Self::StoveOven => "assets/models/sims/sims_stove_oven.bbmodel",
            Self::DiningTable => "assets/models/sims/sims_dining_table.bbmodel",
            Self::Sofa => "assets/models/sims/sims_sofa.bbmodel",
            Self::TvStand => "assets/models/sims/sims_tv_stand.bbmodel",
            Self::DoubleBed => "assets/models/sims/sims_double_bed.bbmodel",
            Self::PcDesk => "assets/models/sims/sims_pc_desk.bbmodel",
            Self::Bookshelf => "assets/models/sims/sims_bookshelf.bbmodel",
            Self::Mailbox => "assets/models/sims/sims_mailbox.bbmodel",
            Self::BbqGrill => "assets/models/sims/sims_bbq_grill.bbmodel",
            Self::CoffeeTable => "assets/models/sims/sims_coffee_table.bbmodel",
            Self::Armchair => "assets/models/sims/sims_armchair.bbmodel",
            Self::FloorLamp => "assets/models/sims/sims_floor_lamp.bbmodel",
            Self::PottedPlant => "assets/models/sims/sims_potted_plant.bbmodel",
            Self::CoatRackBench => "assets/models/sims/sims_coat_rack_bench.bbmodel",
            Self::WallPainting => "assets/models/sims/sims_wall_painting.bbmodel",
            Self::WallShelf => "assets/models/sims/sims_wall_shelf.bbmodel",
            Self::KitchenCounterSink => "assets/models/sims/sims_kitchen_counter_sink.bbmodel",
            Self::WallCabinets => "assets/models/sims/sims_wall_cabinets.bbmodel",
            Self::NightstandLamp => "assets/models/sims/sims_nightstand_lamp.bbmodel",
            Self::DresserMirror => "assets/models/sims/sims_dresser_mirror.bbmodel",
            Self::BedroomBench => "assets/models/sims/sims_bedroom_bench.bbmodel",
            Self::StandingMirror => "assets/models/sims/sims_standing_mirror.bbmodel",
            Self::OfficeCabinet => "assets/models/sims/sims_office_cabinet.bbmodel",
            Self::BathTowelHamper => "assets/models/sims/sims_bath_towel_hamper.bbmodel",
            Self::SuburbanCar => "assets/models/sims/sims_suburban_car.bbmodel",
            Self::CurbBins => "assets/models/sims/sims_curb_bins.bbmodel",
            Self::PorchRocker => "assets/models/sims/sims_porch_rocker.bbmodel",
            Self::GardenLampPost => "assets/models/sims/sims_garden_lamppost.bbmodel",
            Self::FlowerPlanter => "assets/models/sims/sims_flower_planter.bbmodel",
            Self::PatioUmbrellaSet => "assets/models/sims/sims_patio_umbrella_set.bbmodel",
            Self::BrickFireplace => "assets/models/sims/sims_fireplace.bbmodel",
            Self::UprightPiano => "assets/models/sims/sims_upright_piano.bbmodel",
            Self::ChessTable => "assets/models/sims/sims_chess_table.bbmodel",
            Self::PaintingEasel => "assets/models/sims/sims_painting_easel.bbmodel",
            Self::FishAquarium => "assets/models/sims/sims_fish_aquarium.bbmodel",
            Self::GrandfatherClock => "assets/models/sims/sims_grandfather_clock.bbmodel",
            Self::HiFiStereo => "assets/models/sims/sims_hifi_stereo.bbmodel",
            Self::LaundrySet => "assets/models/sims/sims_laundry_set.bbmodel",
            Self::WindowCurtains => "assets/models/sims/sims_window_curtains.bbmodel",
            Self::SideEndTable => "assets/models/sims/sims_side_end_table.bbmodel",
            Self::PantryCart => "assets/models/sims/sims_pantry_cart.bbmodel",
            Self::CatTreePetBed => "assets/models/sims/sims_pet_corner.bbmodel",
            Self::TreadmillGym => "assets/models/sims/sims_treadmill.bbmodel",
            Self::WallPhotoCollage => "assets/models/sims/sims_wall_photo_collage.bbmodel",
        }
    }

    pub fn icon_key(self) -> &'static str {
        match self {
            Self::Toilet => "sims:icon_need_bladder",
            Self::VanitySink
            | Self::ShowerTub
            | Self::BathTowelHamper
            | Self::CurbBins
            | Self::LaundrySet => "sims:icon_need_hygiene",
            Self::Fridge
            | Self::StoveOven
            | Self::DiningTable
            | Self::BbqGrill
            | Self::KitchenCounterSink
            | Self::WallCabinets
            | Self::PantryCart => "sims:icon_need_hunger",
            Self::Sofa
            | Self::DoubleBed
            | Self::Armchair
            | Self::BedroomBench
            | Self::PorchRocker
            | Self::CoatRackBench
            | Self::PatioUmbrellaSet
            | Self::TreadmillGym => "sims:icon_need_energy",
            Self::TvStand
            | Self::PcDesk
            | Self::Bookshelf
            | Self::CoffeeTable
            | Self::FloorLamp
            | Self::NightstandLamp
            | Self::GardenLampPost
            | Self::PottedPlant
            | Self::FlowerPlanter
            | Self::WallPainting
            | Self::WallShelf
            | Self::OfficeCabinet
            | Self::SuburbanCar
            | Self::BrickFireplace
            | Self::UprightPiano
            | Self::ChessTable
            | Self::PaintingEasel
            | Self::FishAquarium
            | Self::GrandfatherClock
            | Self::HiFiStereo
            | Self::WindowCurtains
            | Self::SideEndTable
            | Self::CatTreePetBed
            | Self::WallPhotoCollage => "sims:icon_need_fun",
            Self::Mailbox | Self::DresserMirror | Self::StandingMirror => "sims:icon_need_social",
        }
    }

    /// Whether this wall-mounted prop should hide alongside wall-down / cutaway modes when needed.
    pub fn is_wall_mounted(self) -> bool {
        matches!(
            self,
            Self::WallPainting
                | Self::WallShelf
                | Self::WallCabinets
                | Self::WindowCurtains
                | Self::WallPhotoCollage
        )
    }

    /// Bounding half-extents `[hx, hy, hz]` used for crisp cursor raycast hover, click picking,
    /// AND 2D A* furniture collision rasterization!
    pub fn pick_half_extents(self) -> Vec3 {
        match self {
            Self::Toilet => Vec3::new(0.45, 0.55, 0.50),
            Self::VanitySink => Vec3::new(0.55, 0.65, 0.45),
            Self::ShowerTub => Vec3::new(0.85, 1.15, 0.85),
            Self::Fridge => Vec3::new(0.55, 1.05, 0.55),
            Self::StoveOven => Vec3::new(0.55, 0.60, 0.55),
            Self::DiningTable => Vec3::new(1.15, 0.55, 0.90),
            Self::Sofa => Vec3::new(1.35, 0.60, 0.65),
            Self::TvStand => Vec3::new(1.10, 0.85, 0.45),
            Self::DoubleBed => Vec3::new(1.25, 0.55, 1.35),
            Self::PcDesk => Vec3::new(0.95, 0.80, 0.55),
            Self::Bookshelf => Vec3::new(0.75, 1.05, 0.40),
            Self::Mailbox => Vec3::new(0.35, 0.70, 0.35),
            Self::BbqGrill => Vec3::new(0.60, 0.65, 0.50),
            Self::CoffeeTable => Vec3::new(0.85, 0.32, 0.55),
            Self::Armchair => Vec3::new(0.60, 0.55, 0.58),
            Self::FloorLamp => Vec3::new(0.32, 0.95, 0.32),
            Self::PottedPlant => Vec3::new(0.42, 0.72, 0.42),
            Self::CoatRackBench => Vec3::new(0.80, 0.85, 0.42),
            Self::WallPainting => Vec3::new(0.65, 0.48, 0.14),
            Self::WallShelf => Vec3::new(0.60, 0.52, 0.24),
            Self::KitchenCounterSink => Vec3::new(1.05, 0.68, 0.48),
            Self::WallCabinets => Vec3::new(0.95, 0.46, 0.28),
            Self::NightstandLamp => Vec3::new(0.36, 0.58, 0.36),
            Self::DresserMirror => Vec3::new(0.85, 0.78, 0.42),
            Self::BedroomBench => Vec3::new(0.78, 0.34, 0.38),
            Self::StandingMirror => Vec3::new(0.42, 0.90, 0.34),
            Self::OfficeCabinet => Vec3::new(0.72, 0.76, 0.42),
            Self::BathTowelHamper => Vec3::new(0.50, 0.70, 0.38),
            Self::SuburbanCar => Vec3::new(1.08, 0.72, 2.05),
            Self::CurbBins => Vec3::new(0.62, 0.52, 0.38),
            Self::PorchRocker => Vec3::new(0.72, 0.56, 0.48),
            Self::GardenLampPost => Vec3::new(0.32, 1.20, 0.32),
            Self::FlowerPlanter => Vec3::new(0.72, 0.46, 0.36),
            Self::PatioUmbrellaSet => Vec3::new(0.95, 1.05, 0.95),
            Self::BrickFireplace => Vec3::new(1.05, 1.00, 0.50),
            Self::UprightPiano => Vec3::new(0.95, 0.85, 0.68),
            Self::ChessTable => Vec3::new(0.72, 0.52, 0.72),
            Self::PaintingEasel => Vec3::new(0.52, 1.05, 0.48),
            Self::FishAquarium => Vec3::new(0.82, 0.82, 0.38),
            Self::GrandfatherClock => Vec3::new(0.42, 1.28, 0.34),
            Self::HiFiStereo => Vec3::new(0.58, 0.68, 0.38),
            Self::LaundrySet => Vec3::new(0.95, 0.62, 0.48),
            Self::WindowCurtains => Vec3::new(1.30, 0.80, 0.16),
            Self::SideEndTable => Vec3::new(0.38, 0.58, 0.38),
            Self::PantryCart => Vec3::new(0.68, 0.72, 0.36),
            Self::CatTreePetBed => Vec3::new(0.58, 0.78, 0.48),
            Self::TreadmillGym => Vec3::new(0.56, 0.75, 0.98),
            Self::WallPhotoCollage => Vec3::new(0.75, 0.56, 0.14),
        }
    }
}

/// Single placed interactive furniture/prop instance inside or outside the 2-story house.
#[derive(Clone, Debug)]
pub struct SimsObject {
    pub id: u32,
    pub kind: SimsPropKind,
    pub label: String,
    /// Floor level (`1` = Ground/Yard, `2` = Upstairs).
    pub floor: u8,
    /// Room name shown in tooltip/Pie Menu (e.g. `"Kitchen"`, `"Master Bedroom"`).
    pub room: String,
    /// World center position at floor base (`y = floor_y`).
    pub pos: Vec3,
    /// Facing yaw in degrees (`0 = +Z`, `90 = -X`, `180 = -Z`, `270 = +X`).
    pub yaw_deg: f32,
    /// Clear collision-free standing approach point (e.g. beside the Bed or in front of Sofa/Chair)
    /// that 2D A* routes to BEFORE playing the smooth `Entering` mount animation, and steps back out
    /// to AFTER playing the `Exiting` stand-up / get-out-of-bed animation!
    pub approach_pos: Vec3,
    /// Exact stand/sit/lie interaction spot adopted during `Performing` (e.g. cushion/mattress center).
    pub interact_pos: Vec3,
    /// Facing yaw the Sim adopts while using this object.
    pub interact_yaw_deg: f32,
    /// Visual active state (e.g., TV glowing on, fireplace roaring, lamps lit, stereo playing).
    pub active_visual: bool,
    pub active_timer: f32,
}

/// Specific interaction verb selectable from the Sims radial Pie Menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SimsActionKind {
    WalkHere,
    JogHere,
    UseToilet,
    WashHands,
    TakeShower,
    GrabQuickMeal,
    CookGourmetDinner,
    BrewEspresso,
    SitAndRelax,
    WatchTv,
    PlayConsoleGames,
    SleepInBed,
    TakeNap,
    UseComputer,
    ReadBook,
    AdmireMirror,
    ViewArt,
    WaterPlant,
    ToggleLight,
    AdmireCar,
    TakeOutTrash,
    CheckMail,
    GrillBurgers,
    ChatWithSim,
    TellJoke,
    // ── V3 Iconic The Sims Interactions ─────────────────────────────────────
    WarmByFire,
    PlayPiano,
    PlayChess,
    PaintCanvas,
    WatchFish,
    WindClock,
    DanceToMusic,
    DoLaundry,
    WorkOut,
    AdmirePetCorner,
}

impl SimsActionKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::WalkHere => "Walk Here",
            Self::JogHere => "Jog Here",
            Self::UseToilet => "Use Toilet",
            Self::WashHands => "Wash Hands",
            Self::TakeShower => "Take Steam Shower",
            Self::GrabQuickMeal => "Grab Quick Meal",
            Self::CookGourmetDinner => "Cook Grilled Cheese",
            Self::BrewEspresso => "Brew Fresh Espresso",
            Self::SitAndRelax => "Sit & Relax",
            Self::WatchTv => "Watch Comedy TV",
            Self::PlayConsoleGames => "Play Voxel Games",
            Self::SleepInBed => "Sleep",
            Self::TakeNap => "Take a Nap",
            Self::UseComputer => "Play BlockCraft PC",
            Self::ReadBook => "Read a Book",
            Self::AdmireMirror => "Admire Self",
            Self::ViewArt => "View Artwork",
            Self::WaterPlant => "Water & Tend Plant",
            Self::ToggleLight => "Toggle Lamp",
            Self::AdmireCar => "Admire Family Sedan",
            Self::TakeOutTrash => "Empty Trash",
            Self::CheckMail => "Check Mail",
            Self::GrillBurgers => "Grill Backyard BBQ",
            Self::ChatWithSim => "Friendly Chat",
            Self::TellJoke => "Tell Hilarious Joke",
            Self::WarmByFire => "Warm Up by Fire",
            Self::PlayPiano => "Play Piano Melody",
            Self::PlayChess => "Play Strategic Chess",
            Self::PaintCanvas => "Paint Landscape (§120)",
            Self::WatchFish => "Watch Tropical Fish",
            Self::WindClock => "Wind Grandfather Clock",
            Self::DanceToMusic => "Dance to Stereo",
            Self::DoLaundry => "Wash Fresh Laundry",
            Self::WorkOut => "Run on Treadmill",
            Self::AdmirePetCorner => "Tidy Cozy Pet Corner",
        }
    }

    pub fn icon_key(self) -> &'static str {
        match self {
            Self::WalkHere | Self::JogHere => "sims:icon_sims_plumbob",
            Self::UseToilet => "sims:icon_need_bladder",
            Self::WashHands | Self::TakeShower | Self::TakeOutTrash | Self::DoLaundry => {
                "sims:icon_need_hygiene"
            }
            Self::GrabQuickMeal | Self::CookGourmetDinner | Self::GrillBurgers => {
                "sims:icon_need_hunger"
            }
            Self::SitAndRelax
            | Self::SleepInBed
            | Self::TakeNap
            | Self::BrewEspresso
            | Self::WarmByFire
            | Self::WorkOut => "sims:icon_need_energy",
            Self::WatchTv
            | Self::PlayConsoleGames
            | Self::UseComputer
            | Self::ReadBook
            | Self::ViewArt
            | Self::WaterPlant
            | Self::ToggleLight
            | Self::AdmireCar
            | Self::PlayPiano
            | Self::PlayChess
            | Self::PaintCanvas
            | Self::WatchFish
            | Self::WindClock
            | Self::DanceToMusic
            | Self::AdmirePetCorner => "sims:icon_need_fun",
            Self::CheckMail | Self::ChatWithSim | Self::TellJoke | Self::AdmireMirror => {
                "sims:icon_need_social"
            }
        }
    }

    pub fn requires_privacy_mosaic(self) -> bool {
        matches!(self, Self::UseToilet | Self::TakeShower)
    }

    pub fn is_seated_pose(self) -> bool {
        matches!(
            self,
            Self::UseToilet
                | Self::SitAndRelax
                | Self::WatchTv
                | Self::PlayConsoleGames
                | Self::UseComputer
                | Self::ReadBook
                | Self::GrabQuickMeal
                | Self::PlayPiano
                | Self::PlayChess
        )
    }

    pub fn is_lying_pose(self) -> bool {
        matches!(self, Self::SleepInBed | Self::TakeNap)
    }

    pub fn is_social(self) -> bool {
        matches!(self, Self::ChatWithSim | Self::TellJoke)
    }
}

/// Lifecycle phase of an active [`SimQueuedAction`] enabling smooth enter & exit animations
/// (e.g. sitting down onto a sofa/chair, getting into bed, rising & stretching out of bed!).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SimActionPhase {
    #[default]
    Approaching,
    /// Smoothly mounting seat or climbing into bed (`0.0 -> 1.0`).
    Entering,
    /// Performing the core interaction (`elapsed_s: 0.0 -> duration_s`).
    Performing,
    /// Smoothly getting up out of bed / standing up off chair & stepping to `approach_pos` (`1.0 -> 0.0`).
    Exiting,
}

/// One queued task in a Sim's vertical Sims-style Action Queue.
#[derive(Clone, Debug)]
pub struct SimQueuedAction {
    pub id: u32,
    pub kind: SimsActionKind,
    pub label: String,
    /// Clear collision-free standing entry/exit spot beside the furniture or partner Sim.
    pub approach_pos: Vec3,
    /// Exact seat/mattress/interaction position during `Performing`.
    pub target_pos: Vec3,
    pub target_floor: u8,
    pub target_object_id: Option<u32>,
    pub target_sim_idx: Option<usize>,
    pub duration_s: f32,
    pub elapsed_s: f32,
    pub phase: SimActionPhase,
    pub phase_t: f32,
    pub phase_duration_s: f32,
    pub arrived: bool,
    pub jog: bool,
}

/// Current expressive visual animation stance driving BOTH the in-world articulated 3D Sim
/// AND the live hardware-rendered 3D upper-body Sims HUD portrait!
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SimPoseKind {
    #[default]
    Idle,
    Walking,
    Jogging,
    /// Smooth transition sitting down onto (`transition_t: 0 -> 1`) or standing up from (`1 -> 0`) a seat!
    TransitionSeat,
    /// Smooth transition getting into (`0 -> 1`) or climbing out & stretching from (`1 -> 0`) a bed!
    TransitionBed,
    /// Relaxed seated stance on Sofa, Armchair, Bedroom Bench, Porch Rocker or Patio chair.
    Sitting,
    /// Seated on Sofa/Armchair watching TV / playing console with 3D remote / controller!
    WatchingTv,
    /// Seated on Reading Armchair/Sofa (or standing) holding an open 3D book & turning pages!
    ReadingBook,
    /// Seated at ergonomic office chair leaning toward monitor & typing rapidly on keyboard!
    UsingPc,
    /// Seated cleanly on porcelain toilet seat (bashful reaction in 3D portrait!).
    SittingToilet,
    /// Lying peacefully on Double Bed mattress atop pillows with gentle breathing & `Zzz`.
    Sleeping,
    /// Standing cooking / grilling with 3D spatula stirring & flipping motion.
    Cooking,
    /// Holding a steaming 3D ceramic espresso mug and sipping!
    DrinkingCoffee,
    /// Scrubbing hands over sink / taking steam shower.
    WashingHands,
    /// Standing posing & admiring self in mirror / viewing wall art.
    AdmiringMirror,
    /// General standing interaction (mailbox, light switch, watering plant, warming by fire, etc.).
    UsingStanding,
    /// Seated/standing eating with 3D meal plate & fork-to-mouth bite cycle.
    Eating,
    /// Expressive two-hand conversational gesturing & speaking with another Sim.
    Chatting,
    /// Attentive partner stance nodding, smiling & chuckling while another Sim speaks!
    Listening,
    /// Seated on piano bench playing ivory keys with both hands & musical sway!
    PlayingPiano,
    /// Seated at inlaid chess table stroking chin & moving chess pieces!
    PlayingChess,
    /// Standing at artist easel holding a 3D wooden palette & sweeping paintbrush strokes!
    PaintingEasel,
    /// Lively rhythmic full-body dancing & arm grooving beside the Hi-Fi Stereo!
    Dancing,
    /// Energetic jogging-in-place fitness workout on the Home Gym Treadmill!
    WorkingOut,
}

impl SimPoseKind {
    /// Short human-friendly activity badge displayed on the live 3D Sim portrait card.
    pub fn portrait_activity_label(self) -> Option<&'static str> {
        match self {
            Self::Idle => None,
            Self::Walking => Some("Walking"),
            Self::Jogging => Some("Jogging"),
            Self::TransitionSeat => Some("Getting Up"),
            Self::TransitionBed => Some("Getting Out of Bed"),
            Self::Sitting => Some("Relaxing"),
            Self::WatchingTv => Some("Watching TV"),
            Self::ReadingBook => Some("Reading Book"),
            Self::UsingPc => Some("Gaming on PC"),
            Self::SittingToilet => Some("In Bathroom"),
            Self::Sleeping => Some("Sleeping"),
            Self::Cooking => Some("Cooking"),
            Self::DrinkingCoffee => Some("Sipping Espresso"),
            Self::WashingHands => Some("Freshening Up"),
            Self::AdmiringMirror => Some("Admiring Self"),
            Self::UsingStanding => Some("Busy"),
            Self::Eating => Some("Eating Meal"),
            Self::Chatting => Some("Chatting"),
            Self::Listening => Some("Listening"),
            Self::PlayingPiano => Some("Playing Piano"),
            Self::PlayingChess => Some("Playing Chess"),
            Self::PaintingEasel => Some("Painting Art"),
            Self::Dancing => Some("Dancing!"),
            Self::WorkingOut => Some("Working Out"),
        }
    }

    /// Returns `true` when the Sim's legs should adopt the 90° bent-knee seated posture.
    pub fn is_seated(self) -> bool {
        matches!(
            self,
            Self::Sitting
                | Self::WatchingTv
                | Self::ReadingBook
                | Self::UsingPc
                | Self::SittingToilet
                | Self::Eating
                | Self::PlayingPiano
                | Self::PlayingChess
        )
    }
}

/// One playable household Sim (e.g. `Steve` or `Alex`).
#[derive(Clone, Debug)]
pub struct SimCharacter {
    pub id: u32,
    pub name: String,
    pub skin_name: String,
    pub bio: String,
    pub pos: Vec3,
    pub yaw_deg: f32,
    pub floor: u8,
    pub walk_cycle: f32,
    pub pose: SimPoseKind,
    /// Continuous `0.0..=1.0` blend factor for smooth `TransitionSeat` & `TransitionBed` animations
    /// (`0.0` = standing upright at `approach_pos`, `1.0` = fully seated / lying flat in bed!).
    pub transition_blend: f32,
    /// `true` while exiting (`1.0 -> 0.0`, triggering e.g. morning stretch on bed exit!).
    pub transition_exiting: bool,
    /// Active synchronized social conversation partner index (so both Sims turn, face, and react!).
    pub social_partner_idx: Option<usize>,
    /// `true` on this Sim's turn to speak/gesture while the partner listens & reacts!
    pub social_speaking: bool,
    pub privacy_mosaic: bool,
    pub needs: SimNeeds,
    pub emotion: SimEmotion,
    pub moodlets: Vec<SimMoodlet>,
    pub path: Vec<Vec3>,
    pub queue: Vec<SimQueuedAction>,
    pub speech_bubble: Option<(String, f32)>,
    pub autonomy_cooldown: f32,
}

/// One option petal inside the open Sims radial Pie Menu.
#[derive(Clone, Debug)]
pub struct SimsPieOption {
    pub label: String,
    pub icon_key: String,
    pub action: SimsActionKind,
    pub need_hint: Option<SimNeedKind>,
}

/// Live open radial Pie Menu triggered by clicking on the floor, an object, or another Sim.
#[derive(Clone, Debug)]
pub struct SimsPieMenu {
    pub screen_anchor: Pos2,
    pub world_pos: Vec3,
    pub target_floor: u8,
    pub title: String,
    pub subtitle: String,
    pub center_icon_key: String,
    pub target_object_id: Option<u32>,
    pub target_sim_idx: Option<usize>,
    pub options: Vec<SimsPieOption>,
    pub open_anim_t: f32,
}

/// World-space particle/callout effect (`Zzz`, steam, hearts, chat icons, water droplets, footsteps).
#[derive(Clone, Debug)]
pub struct SimsWorldParticle {
    pub pos: Vec3,
    pub vel: Vec3,
    pub text: Option<String>,
    pub color: [u8; 4],
    pub size: f32,
    pub age: f32,
    pub duration: f32,
}

/// Real Minecraft 26.3 sound event emitted by `SimsEngine` for `host.rs` to play via `play_mc_sound`.
#[derive(Clone, Debug)]
pub struct SimsSoundEvent {
    pub sound_id: String,
    pub pos: Option<Vec3>,
    pub volume: f32,
    pub pitch: f32,
}

/// Authorable configuration stored in `Sequence.extensions[SIMS_EXTENSION_KEY]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SimsConfig {
    pub start_simoleons: u32,
    pub autonomy_enabled: bool,
    pub need_decay_scale: f32,
}

impl Default for SimsConfig {
    fn default() -> Self {
        Self {
            start_simoleons: 2_450,
            autonomy_enabled: true,
            need_decay_scale: 1.0,
        }
    }
}

impl SimsConfig {
    pub fn save_to_extensions(&self, ext: &mut BTreeMap<String, serde_json::Value>) {
        if let Ok(val) = serde_json::to_value(self) {
            ext.insert(SIMS_EXTENSION_KEY.to_string(), val);
        }
    }

    pub fn load_from_extensions(ext: &BTreeMap<String, serde_json::Value>) -> Self {
        ext.get(SIMS_EXTENSION_KEY)
            .and_then(|v| serde_json::from_value::<Self>(v.clone()).ok())
            .unwrap_or_default()
    }
}

/// Per-frame camera & interaction inputs passed from `host.rs` into `SimsEngine::tick`.
#[derive(Clone, Debug, Default)]
pub struct SimsInput {
    /// Free camera XZ pan input in camera-relative `(right, forward)` axes (WASD / Arrows / MMB).
    pub cam_pan: Vec2,
    /// Free camera orbit delta in degrees `(delta_yaw_deg, delta_pitch_deg)` (RMB drag / Q-E).
    pub cam_orbit_delta: Vec2,
    /// Scroll wheel zoom delta.
    pub zoom_delta: f32,
    /// `PageUp` / `PageDown`: raise/lower visible house floor (`1F <-> 2F <-> Roof`).
    pub floor_delta: i8,
    /// `Home` / `End`: cycle wall cutaway mode (`WallsUp <-> Cutaway <-> WallsDown`).
    pub wall_mode_delta: i8,
    /// `Space`: smoothly glide camera to currently selected Sim.
    pub center_on_sim_pressed: bool,
    /// `0`/`P`, `1`, `2`, `3`: speed hotkeys.
    pub speed_hotkey: Option<SimsTimeSpeed>,
    /// `Tab`: switch active controlled Sim (`Steve <-> Alex`).
    pub switch_sim_pressed: bool,
    /// Current hovered world object id (raycasted against visible floor furniture).
    pub hovered_object_id: Option<u32>,
    /// Current hovered Sim index (if cursor is over another Sim).
    pub hovered_sim_idx: Option<usize>,
    /// Click event inside 3D viewport: `(screen_pos, world_hit_pos, floor, hit_obj_id, hit_sim_idx)`.
    #[allow(clippy::type_complexity)]
    pub world_click: Option<(Pos2, Vec3, u8, Option<u32>, Option<usize>)>,
    /// `Escape`: close Pie Menu.
    pub escape_pressed: bool,
}

/// Side effects returned by `SimsEngine::tick` / `apply_ui_action` for `host.rs` to apply in Horizon.
#[derive(Clone, Debug, Default)]
pub struct SimsStepEvents {
    /// Incremental block patches whenever floor view, wall mode, or camera cutaway angle changes!
    pub block_edits: Vec<(IVec3, String)>,
    /// Real Minecraft 26.3 sounds to play via `bridge.play_mc_sound`.
    pub sounds: Vec<SimsSoundEvent>,
}

/// Interactive UI actions emitted by `sims/ui.rs` overlays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SimsUiAction {
    None,
    SelectSim(usize),
    CenterCameraOnSim(usize),
    SetFloorView(SimsFloorView),
    FloorUp,
    FloorDown,
    SetWallMode(SimsWallMode),
    RotateCameraStep(i8), // -1 = CCW 45 deg, +1 = CW 45 deg
    SetSpeed(SimsTimeSpeed),
    PickPieOption(usize),
    ClosePieMenu,
    CancelQueuedAction(u32),
    ToggleNeedsPanel,
    ToggleControlsHelp,
    StartDemo,
}

/// Runtime texture map containing Nano Banana 3 Sims icons + vanilla Minecraft item sprites.
#[derive(Clone, Debug, Default)]
pub struct SimsTextureAtlas {
    pub textures: BTreeMap<String, (TextureId, [u32; 2])>,
}

impl SimsTextureAtlas {
    pub fn get(&self, key: &str) -> Option<TextureId> {
        self.textures.get(key).map(|(id, _)| *id)
    }
}

/// Architectural role of a house block so dynamic Floor & Wall Cutaway diffs are 100% lossless!
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HouseBlockRole {
    /// Permanent terrain, yard, street, foundation, porch floor, trees, fences.
    Permanent,
    /// Floor 1 interior floor slab & stairs.
    Floor1Base,
    /// Floor 1 exterior/interior wall block facing a compass side (or interior partition).
    Floor1Wall { side: WallSide, height_above_floor: u8 },
    /// Floor 2 floor slab & upstairs railings.
    Floor2Base,
    /// Floor 2 exterior/interior wall block.
    Floor2Wall { side: WallSide, height_above_floor: u8 },
    /// Pitched American suburban gable roof, eaves, dormer & chimney.
    Roof,
}

/// Compass orientation of a wall segment for dynamic camera-aware `Walls Cutaway` hiding!
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WallSide {
    South,    // +Z (Front porch wall)
    North,    // -Z (Backyard wall)
    East,     // +X (Right / Driveway wall)
    West,     // -X (Left wall)
    Interior, // Room partition wall
}

/// One blueprint entry of the 2-story American suburban house used for instant cutaway diffing.
#[derive(Clone, Debug)]
pub struct HouseBlueprintCell {
    pub cell: IVec3,
    pub block_id: String,
    pub role: HouseBlockRole,
}

/// Complete deterministic runtime state for **BlockSims — Suburban Life**.
#[derive(Clone, Debug)]
pub struct SimsEngine {
    pub origin: IVec3,
    pub config: SimsConfig,
    pub started: bool,
    pub next_id: u32,

    // ── Free Isometric Camera (Decoupled from Active Sim!) ──────────────────
    pub cam_focus: Vec3,
    pub cam_target_focus: Vec3,
    pub cam_yaw_deg: f32,
    pub cam_yaw_smooth: f32,
    pub cam_pitch_deg: f32,
    pub cam_pitch_smooth: f32,
    pub cam_distance: f32,
    pub cam_distance_smooth: f32,

    // ── Live Sims Floor & Wall Cutaway State ────────────────────────────────
    pub floor_view: SimsFloorView,
    pub wall_mode: SimsWallMode,
    /// Cached `(floor_view, wall_mode, cutaway_quadrant)` currently stamped in Horizon blocks.
    pub applied_cutaway_key: (SimsFloorView, SimsWallMode, u8),
    /// Lossless blueprint of every toggleable house block (walls, Floor 2, roof).
    pub house_blueprint: Vec<HouseBlueprintCell>,
    /// Currently applied block map for instant minimal-delta diffing.
    pub active_visible_blocks: BTreeMap<[i32; 3], String>,

    // ── Household, Economy & Simulation Clock ───────────────────────────────
    pub sim_time_minutes: f32, // 0..1440 (starts Monday 9:15 AM = 555.0)
    pub sim_day_index: u32,    // 0=MON .. 6=SUN
    pub speed: SimsTimeSpeed,
    pub simoleons: u32,
    pub selected_sim_idx: usize,
    pub sims: Vec<SimCharacter>,
    pub objects: Vec<SimsObject>,

    // ── Live Interaction, Pie Menu & World FX ───────────────────────────────
    pub hovered_object_id: Option<u32>,
    pub hovered_sim_idx: Option<usize>,
    pub pie_menu: Option<SimsPieMenu>,
    pub walk_marker: Option<(Vec3, f32)>, // (world_pos, age_s) pulsing green Sims destination ring!
    pub particles: Vec<SimsWorldParticle>,
    pub toast_banner: Option<(String, f32)>,
    pub needs_panel_open: bool,
    pub controls_help_open: bool,
    pub elapsed_real_s: f32,
    pub ui_animator: crate::ui_anim::UiReactiveAnimator,
}
