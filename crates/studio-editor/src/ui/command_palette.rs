//! `Ctrl+K` / `Ctrl+Shift+P` Floating Command Palette and Keyboard Shortcuts Modal.
//!
//! Provides unified fuzzy/token-ranked search across all 6 Studio command categories:
//! `Workspace`, `Panel`, `Showcase`, `Scene`, `Play`, and `Project / File`.

use super::schematics_panel::staging_pad_origin;
use super::theme::{
    self, ButtonRole, PillTone, card_frame, icon_button, paint_close_x, paint_search, status_pill,
    styled_button,
};
use super::toolbar::ensure_tab_open_and_focused;
use super::workspace::{self, Workspace};
use super::{
    BuiltinPropKind, StudioCommand, StudioShowcaseKind, StudioState, StudioTab,
    ViewportCameraBinding, ViewportLayoutPreset,
};
use crate::entity_library::ENTITY_LIBRARY;
use crate::gizmo::GizmoMode;
use crate::voxel_edit::VoxelEditTool;
use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Modifiers, Order, Pos2,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Vec2,
};
use std::path::PathBuf;
use studio_cinematics::ParticleKind;

/// Logical category tag displayed on each Command Palette result row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteCategory {
    Workspace,
    Panel,
    Showcase,
    Scene,
    Play,
    ProjectFile,
}

impl PaletteCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Workspace => "Workspace",
            Self::Panel => "Panel",
            Self::Showcase => "Showcase",
            Self::Scene => "Scene",
            Self::Play => "Play",
            Self::ProjectFile => "Project",
        }
    }

    pub fn tone(self) -> PillTone {
        match self {
            Self::Workspace => PillTone::Info,
            Self::Panel => PillTone::Info,
            Self::Showcase => PillTone::Warn,
            Self::Scene => PillTone::Neutral,
            Self::Play => PillTone::Success,
            Self::ProjectFile => PillTone::Neutral,
        }
    }
}

/// Concrete executable action triggered from the Command Palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteAction {
    SwitchWorkspace(Workspace),
    OpenAiChatWorkspace,
    OpenUiDesigner,
    ResetWorkspaceLayout,
    FocusPanel(StudioTab),
    OpenShowcaseEditor(StudioShowcaseKind),
    PlayShowcaseStandalone(StudioShowcaseKind),
    LoadLegacyTemplate(&'static str),
    InsertActor(&'static str),
    InsertWarmPointLight,
    InsertNeonCyanLight,
    InsertVolumetricSpotlight,
    InsertParticleEmitter(ParticleKind),
    InsertTriggerZone,
    InsertNpcTalkTrigger,
    InsertInspectMarker,
    InsertBuiltinProp(BuiltinPropKind),
    SpawnEntityLibraryIndex(usize),
    OpenEntityLibraryPicker,
    OpenWorkbench,
    SetViewportLayout(ViewportLayoutPreset),
    ToggleGrid,
    ToggleFirstPersonFly,
    ToggleDirectorCamera,
    ToggleOnionSkinning,
    ToggleAutoKey,
    TogglePlayInEditor,
    LaunchStandaloneCurrent,
    ToggleMcprRecording,
    ToggleFlashbackRecording,
    BakeFlashbackClip,
    ToggleEditorWorldSim,
    OpenWorldHub(u8),
    SaveProject,
    LoadProject,
    OpenVideoExport,
    ExportHmod { test_in_horizon: bool },
    ExportStandalone,
    Undo,
    Redo,
    ToggleEditHistory,
    OpenShortcutsModal,
    ShowStartHereChecklist,
    CloseActiveWorld,
    // Blender 4.2 Transform, Selection, Building, Schematics & Views
    SelectObjectsTool,
    SetTransformTool(GizmoMode),
    ActivateVoxelTool(VoxelEditTool),
    SpawnSchematicStagingPad,
    DuplicateSelected,
    DeleteSelected,
    HideSelected,
    UnhideAll,
    FrameSelected,
    SetBlenderView(u8),
}

/// One searchable entry in the Command Palette catalog.
#[derive(Clone, Debug)]
pub struct PaletteItem {
    pub category: PaletteCategory,
    pub title: String,
    pub subtitle: String,
    pub shortcut: Option<&'static str>,
    pub keywords: String,
    pub base_priority: i32,
    pub action: PaletteAction,
}

/// Builds the full live command index for `state` across all 6 categories.
pub fn build_palette_items(state: &StudioState) -> Vec<PaletteItem> {
    let mut items = Vec::with_capacity(160);

    // 1. Workspaces (ordered cleanly Ctrl+1..Ctrl+6 + Ctrl+0 AI Chat on empty query)
    for ws in Workspace::ALL {
        let extra_kw = match ws {
            Workspace::Ui => " ui menu hud designer canvas layout widgets minimap",
            Workspace::AiChat => " ai chat acp spark assistant director prompt bridge",
            _ => "",
        };
        items.push(PaletteItem {
            category: PaletteCategory::Workspace,
            title: format!("Switch to {} Workspace", ws.label()),
            subtitle: "Window -> Workspaces".to_string(),
            shortcut: Some(ws.shortcut_hint()),
            keywords: format!(
                "workspace mode {} switch layout{extra_kw}",
                ws.label().to_ascii_lowercase()
            ),
            base_priority: 100 - ws.index() as i32,
            action: PaletteAction::SwitchWorkspace(ws),
        });
    }
    items.push(PaletteItem {
        category: PaletteCategory::Workspace,
        title: "Open AI Chat Workspace".to_string(),
        subtitle: "Window -> Unity Spark-style 2-Pane AI Chat & ACP Bridge".to_string(),
        shortcut: Some("Ctrl+0"),
        keywords: "open ai chat workspace acp spark director assistant prompt mcp bridge"
            .to_string(),
        base_priority: 99,
        action: PaletteAction::OpenAiChatWorkspace,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Workspace,
        title: "Open UI Designer".to_string(),
        subtitle: "Window -> Visual UI & Menu Designer Studio (3-Pane)".to_string(),
        shortcut: Some("Ctrl+4"),
        keywords: "open ui designer menu hud layout canvas inspector widgets minimap visual"
            .to_string(),
        base_priority: 98,
        action: PaletteAction::OpenUiDesigner,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Workspace,
        title: "Reset Current Workspace Layout".to_string(),
        subtitle: "Window -> Reset Current Workspace Layout".to_string(),
        shortcut: None,
        keywords: "reset dock workspace layout default restore panels".to_string(),
        base_priority: 65,
        action: PaletteAction::ResetWorkspaceLayout,
    });

    // 2. Play & Recording
    let play_title = if state.is_playing_experience() {
        "Stop & Return to Editor"
    } else {
        "Play in Editor"
    };
    let play_sc = if state.is_playing_experience() {
        Some("Shift+F5")
    } else {
        Some("F5")
    };
    items.push(PaletteItem {
        category: PaletteCategory::Play,
        title: play_title.to_string(),
        subtitle: "Play -> Play in Editor (PIE)".to_string(),
        shortcut: play_sc,
        keywords: "play stop pie run test game horizon f5".to_string(),
        base_priority: 105,
        action: PaletteAction::TogglePlayInEditor,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Play,
        title: "Launch Standalone Game Window".to_string(),
        subtitle: "Play -> Separate clean game window".to_string(),
        shortcut: None,
        keywords: "standalone game window launch external clean player".to_string(),
        base_priority: 92,
        action: PaletteAction::LaunchStandaloneCurrent,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Play,
        title: if state.editor_world_paused {
            "Resume Editor World Simulation (Live 20 TPS)"
        } else {
            "Pause Editor World Simulation"
        }
        .to_string(),
        subtitle: "Edit -> Editor World Simulation".to_string(),
        shortcut: None,
        keywords: "sim simulation pause live tick world 20tps".to_string(),
        base_priority: 72,
        action: PaletteAction::ToggleEditorWorldSim,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Play,
        title: if state.telemetry.mcpr_recording {
            "Stop Packet Replay Recording (.mcpr)"
        } else {
            "Record Packet Replay (.mcpr)"
        }
        .to_string(),
        subtitle: "Play -> Horizon Replay Mod Capture".to_string(),
        shortcut: None,
        keywords: "record rec mcpr replay packet capture video".to_string(),
        base_priority: 64,
        action: PaletteAction::ToggleMcprRecording,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Play,
        title: if state.flash_recording {
            "Stop Flashback Motion Recording"
        } else {
            "Record Flashback Motion (20Hz)"
        }
        .to_string(),
        subtitle: "Play -> Capture live player into Timeline".to_string(),
        shortcut: None,
        keywords: "flashback motion capture record actor animation".to_string(),
        base_priority: 58,
        action: PaletteAction::ToggleFlashbackRecording,
    });
    if !state.flash_clip.is_empty() {
        items.push(PaletteItem {
            category: PaletteCategory::Play,
            title: "Bake Flashback Clip to Timeline".to_string(),
            subtitle: "Play -> Convert recorded motion into keyframed Actor".to_string(),
            shortcut: None,
            keywords: "bake flashback clip timeline actor keyframes".to_string(),
            base_priority: 62,
            action: PaletteAction::BakeFlashbackClip,
        });
    }

    // 3. Project / File
    items.push(PaletteItem {
        category: PaletteCategory::ProjectFile,
        title: "Open Project & Showcase Hub".to_string(),
        subtitle: "File -> Browse Showcases, Worlds & New World".to_string(),
        shortcut: Some("Ctrl+O"),
        keywords: "open project world hub welcome showcases new".to_string(),
        base_priority: 103,
        action: PaletteAction::OpenWorldHub(0),
    });
    items.push(PaletteItem {
        category: PaletteCategory::ProjectFile,
        title: "Save Project".to_string(),
        subtitle: if state.telemetry.in_world {
            "File -> Save co-located world studio/ project"
        } else {
            "File -> Save .mcstudio.json"
        }
        .to_string(),
        shortcut: Some("Ctrl+S"),
        keywords: "save project world studio json disk".to_string(),
        base_priority: 94,
        action: PaletteAction::SaveProject,
    });
    items.push(PaletteItem {
        category: PaletteCategory::ProjectFile,
        title: "Load .mcstudio.json Project".to_string(),
        subtitle: "File -> Load project file from disk".to_string(),
        shortcut: None,
        keywords: "load open mcstudio json project".to_string(),
        base_priority: 60,
        action: PaletteAction::LoadProject,
    });
    items.push(PaletteItem {
        category: PaletteCategory::ProjectFile,
        title: "Import .mca Minecraft World Save".to_string(),
        subtitle: "File -> Project Hub Import tab".to_string(),
        shortcut: None,
        keywords: "import mca anvil region minecraft save world".to_string(),
        base_priority: 66,
        action: PaletteAction::OpenWorldHub(2),
    });
    items.push(PaletteItem {
        category: PaletteCategory::ProjectFile,
        title: "Export Video (MP4 / PNG Sequence)".to_string(),
        subtitle: "File -> Deterministic Cinema Render Export".to_string(),
        shortcut: None,
        keywords: "export video mp4 png render ffmpeg vertical 9:16 16:9".to_string(),
        base_priority: 78,
        action: PaletteAction::OpenVideoExport,
    });
    items.push(PaletteItem {
        category: PaletteCategory::ProjectFile,
        title: "Export Horizon Mod (.hmod)".to_string(),
        subtitle: "File -> Native Horizon API 0.2 content mod".to_string(),
        shortcut: None,
        keywords: "export hmod horizon mod package".to_string(),
        base_priority: 64,
        action: PaletteAction::ExportHmod {
            test_in_horizon: false,
        },
    });
    items.push(PaletteItem {
        category: PaletteCategory::ProjectFile,
        title: "Test Mod in Horizon (--dev-mod)".to_string(),
        subtitle: "File -> Build .hmod and test inside Horizon 26.3".to_string(),
        shortcut: None,
        keywords: "test dev-mod hmod horizon mod launch".to_string(),
        base_priority: 60,
        action: PaletteAction::ExportHmod {
            test_in_horizon: true,
        },
    });
    items.push(PaletteItem {
        category: PaletteCategory::ProjectFile,
        title: "Export Standalone Experience Bundle".to_string(),
        subtitle: "File -> Package standalone game bundle".to_string(),
        shortcut: None,
        keywords: "export standalone bundle ship game".to_string(),
        base_priority: 58,
        action: PaletteAction::ExportStandalone,
    });
    items.push(PaletteItem {
        category: PaletteCategory::ProjectFile,
        title: "Universal Undo".to_string(),
        subtitle: "Edit -> Revert latest scene or voxel edit".to_string(),
        shortcut: Some("Ctrl+Z"),
        keywords: "undo revert history back".to_string(),
        base_priority: 74,
        action: PaletteAction::Undo,
    });
    items.push(PaletteItem {
        category: PaletteCategory::ProjectFile,
        title: "Universal Redo".to_string(),
        subtitle: "Edit -> Re-apply undone edit".to_string(),
        shortcut: Some("Ctrl+Y"),
        keywords: "redo repeat history forward".to_string(),
        base_priority: 70,
        action: PaletteAction::Redo,
    });
    items.push(PaletteItem {
        category: PaletteCategory::ProjectFile,
        title: "Edit History Stack".to_string(),
        subtitle: "Edit -> Inspect universal undo/redo stack".to_string(),
        shortcut: None,
        keywords: "history stack undo redo inspector".to_string(),
        base_priority: 62,
        action: PaletteAction::ToggleEditHistory,
    });
    items.push(PaletteItem {
        category: PaletteCategory::ProjectFile,
        title: "Keyboard Shortcuts Reference".to_string(),
        subtitle: "Help -> View all Studio hotkeys".to_string(),
        shortcut: None,
        keywords: "help shortcuts hotkeys keys controls cheatsheet".to_string(),
        base_priority: 76,
        action: PaletteAction::OpenShortcutsModal,
    });
    items.push(PaletteItem {
        category: PaletteCategory::ProjectFile,
        title: "Show Start-Here Checklist".to_string(),
        subtitle: "Help -> Re-enable onboarding checklist".to_string(),
        shortcut: None,
        keywords: "start here checklist onboarding guide help".to_string(),
        base_priority: 48,
        action: PaletteAction::ShowStartHereChecklist,
    });
    if state.telemetry.in_world {
        items.push(PaletteItem {
            category: PaletteCategory::ProjectFile,
            title: "Close Active World".to_string(),
            subtitle: "File -> Unload active Horizon world".to_string(),
            shortcut: None,
            keywords: "close unload world exit".to_string(),
            base_priority: 52,
            action: PaletteAction::CloseActiveWorld,
        });
    }

    // 4. Panels (all 24 dockable non-viewport tabs)
    for &tab in workspace::all_dockable_panels() {
        let label = tab.panel_label();
        items.push(PaletteItem {
            category: PaletteCategory::Panel,
            title: format!("Open / Focus {label}"),
            subtitle: "Window -> Panels".to_string(),
            shortcut: None,
            keywords: format!("panel tab dock window open focus {}", label.to_ascii_lowercase()),
            base_priority: 82,
            action: PaletteAction::FocusPanel(tab),
        });
    }
    items.push(PaletteItem {
        category: PaletteCategory::Panel,
        title: "Open Schematics Panel".to_string(),
        subtitle: "Scene -> Blueprint Prefabs, 3D Preview & .schem/.nbt Import/Export".to_string(),
        shortcut: None,
        keywords: "open schematics panel blueprint prefab schem nbt structure paste capture"
            .to_string(),
        base_priority: 83,
        action: PaletteAction::FocusPanel(StudioTab::Schematics),
    });
    items.push(PaletteItem {
        category: PaletteCategory::Panel,
        title: "Open Schematic & Blueprint Studio".to_string(),
        subtitle: "Schematics -> Isolated 3D Voxel Editor, Layer Scrubber, Materials & Vanilla Browser"
            .to_string(),
        shortcut: None,
        keywords: "open schematic blueprint studio editor voxel layer scrubber materials vanilla nbt schem"
            .to_string(),
        base_priority: 85,
        action: PaletteAction::FocusPanel(StudioTab::SchematicStudio),
    });

    // 5. Showcases & Templates
    items.push(PaletteItem {
        category: PaletteCategory::Showcase,
        title: "Launch The Sign in the Dark Animation".to_string(),
        subtitle: "4-shot cinematic Steve animation: sad-face sign zoom, breaking floor & cave fall"
            .to_string(),
        shortcut: None,
        keywords: "launch sign in the dark animation cave fall cave_fall steve sad sign cinema short slowmo spotlight"
            .to_string(),
        base_priority: 91,
        action: PaletteAction::OpenShowcaseEditor(StudioShowcaseKind::CaveFallShort),
    });
    for kind in StudioShowcaseKind::ALL {
        let extra_keywords = match kind {
            StudioShowcaseKind::MinecraftDungeons => {
                " arpg isometric diablo creeper woods redstone golem loot artifacts"
            }
            StudioShowcaseKind::MinecraftSurvivors => {
                " survivors megabonk vampire horde waves overworld warden mace"
            }
            StudioShowcaseKind::BlockSims => {
                " sims life house suburban cutaway pie menu needs plumbob furniture"
            }
            StudioShowcaseKind::WheelieSkyBalance => {
                " wheelie wheel balance sky clouds unicycle pendulum disc bridge parkour"
            }
            StudioShowcaseKind::CaveFallShort => {
                " sign dark cave fall steve sad animation cinema short slowmo spotlight"
            }
            StudioShowcaseKind::ForestHorror => {
                " horror pine hollow house attic boxes car ghost glitch jumpscare first person"
            }
            _ => "",
        };
        items.push(PaletteItem {
            category: PaletteCategory::Showcase,
            title: format!("Open Showcase: {}", kind.short_label()),
            subtitle: kind.label().to_string(),
            shortcut: None,
            keywords: format!(
                "showcase open editor {} {}{extra_keywords}",
                kind.short_label().to_ascii_lowercase(),
                kind.cli_slug()
            ),
            base_priority: 86,
            action: PaletteAction::OpenShowcaseEditor(kind),
        });
        items.push(PaletteItem {
            category: PaletteCategory::Showcase,
            title: format!("Play Standalone: {}", kind.short_label()),
            subtitle: "Launch showcase in a clean Standalone Game Window".to_string(),
            shortcut: None,
            keywords: format!(
                "showcase play standalone game window {} {}{extra_keywords}",
                kind.short_label().to_ascii_lowercase(),
                kind.cli_slug()
            ),
            base_priority: 75,
            action: PaletteAction::PlayShowcaseStandalone(kind),
        });
    }
    for (title, path) in [
        (
            "Load Template: Mini-RPG Eldergrove",
            "examples/experiences/mini_rpg.mcstudio.json",
        ),
        (
            "Load Template: Narrative Whispering Cave",
            "examples/experiences/narrative_cave.mcstudio.json",
        ),
        (
            "Load Template: Arcade Subway Dash",
            "examples/experiences/subway_surfer_mc.mcstudio.json",
        ),
    ] {
        items.push(PaletteItem {
            category: PaletteCategory::Showcase,
            title: title.to_string(),
            subtitle: path.to_string(),
            shortcut: None,
            keywords: format!("template experience legacy {}", title.to_ascii_lowercase()),
            base_priority: 46,
            action: PaletteAction::LoadLegacyTemplate(path),
        });
    }

    // 6. Scene, View & Entity Spawning
    for (skin, label) in [("steve", "Steve"), ("alex", "Alex"), ("kai", "Kai")] {
        items.push(PaletteItem {
            category: PaletteCategory::Scene,
            title: format!("Add Animated Actor: {label}"),
            subtitle: "Scene -> Insert rigged character at focus".to_string(),
            shortcut: None,
            keywords: format!("add insert spawn actor rig character {skin}"),
            base_priority: 79,
            action: PaletteAction::InsertActor(skin),
        });
    }
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Insert Warm Point Light (2800K)".to_string(),
        subtitle: "Scene -> Dynamic Light".to_string(),
        shortcut: None,
        keywords: "insert add light warm point lantern kelvin 2800k".to_string(),
        base_priority: 77,
        action: PaletteAction::InsertWarmPointLight,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Insert Neon Cyan Point Light".to_string(),
        subtitle: "Scene -> Dynamic Light".to_string(),
        shortcut: None,
        keywords: "insert add light neon cyan cyberpunk point".to_string(),
        base_priority: 72,
        action: PaletteAction::InsertNeonCyanLight,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Insert Volumetric Spotlight".to_string(),
        subtitle: "Scene -> Cinema 4D Volumetric Cone Light".to_string(),
        shortcut: None,
        keywords: "insert add light volumetric spotlight cone cinema".to_string(),
        base_priority: 76,
        action: PaletteAction::InsertVolumetricSpotlight,
    });
    for kind in [
        ParticleKind::Magic,
        ParticleKind::Fire,
        ParticleKind::Smoke,
        ParticleKind::Dust,
        ParticleKind::Snow,
    ] {
        items.push(PaletteItem {
            category: PaletteCategory::Scene,
            title: format!("Insert Particle Emitter: {}", kind.label()),
            subtitle: "Scene -> 3D Particle FX".to_string(),
            shortcut: None,
            keywords: format!("insert add particle emitter fx {}", kind.label().to_ascii_lowercase()),
            base_priority: 66,
            action: PaletteAction::InsertParticleEmitter(kind),
        });
    }
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Insert Walk-In Trigger Zone".to_string(),
        subtitle: "Scene -> Interactive Volume".to_string(),
        shortcut: None,
        keywords: "insert add trigger zone walk-in area interaction".to_string(),
        base_priority: 74,
        action: PaletteAction::InsertTriggerZone,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Insert [F] NPC Talk Trigger".to_string(),
        subtitle: "Scene -> Dialogue Interaction".to_string(),
        shortcut: None,
        keywords: "insert add npc talk dialogue interact trigger".to_string(),
        base_priority: 73,
        action: PaletteAction::InsertNpcTalkTrigger,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Insert [E] Inspect Marker".to_string(),
        subtitle: "Scene -> Inspect Interaction".to_string(),
        shortcut: None,
        keywords: "insert add inspect marker interact point trigger".to_string(),
        base_priority: 68,
        action: PaletteAction::InsertInspectMarker,
    });
    for prop in [
        BuiltinPropKind::GoldenRelic,
        BuiltinPropKind::WoodenCrate,
        BuiltinPropKind::Pedestal,
    ] {
        items.push(PaletteItem {
            category: PaletteCategory::Scene,
            title: format!("Insert 3D Prop: {}", prop.label()),
            subtitle: "Scene -> Multi-cube Studio Model".to_string(),
            shortcut: None,
            keywords: format!("insert add prop 3d model {}", prop.label().to_ascii_lowercase()),
            base_priority: 69,
            action: PaletteAction::InsertBuiltinProp(prop),
        });
    }
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Open Creation Workbench".to_string(),
        subtitle: "Unified Blocks, Characters, Schematics, Props, Lights, Audio & Triggers"
            .to_string(),
        shortcut: Some("Shift+A"),
        keywords: "open creation workbench add create spawn shift+a blocks characters schematics props lights particles cameras audio triggers physics"
            .to_string(),
        base_priority: 95,
        action: PaletteAction::OpenWorkbench,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Browse Entity & Model Library (85+)".to_string(),
        subtitle: "Scene -> Search all mobs, actors & props".to_string(),
        shortcut: None,
        keywords: "browse entity model library summon mob catalog 85".to_string(),
        base_priority: 81,
        action: PaletteAction::OpenEntityLibraryPicker,
    });

    // Blender Transform, Selection, Fast Block Building, Schematics & Views
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Select Objects Tool (V)".to_string(),
        subtitle: "Tool -> Pick & manipulate 3D Actors, Lights, Triggers & Props".to_string(),
        shortcut: Some("V"),
        keywords: "select objects cursor tool pointer mode blender v".to_string(),
        base_priority: 80,
        action: PaletteAction::SelectObjectsTool,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Move Tool (G)".to_string(),
        subtitle: "Transform -> 3D Translate Gizmo (X/Y/Z axis lock)".to_string(),
        shortcut: Some("G"),
        keywords: "move translate grab gizmo transform tool g".to_string(),
        base_priority: 80,
        action: PaletteAction::SetTransformTool(GizmoMode::Translate),
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Rotate Tool (R)".to_string(),
        subtitle: "Transform -> 3D Rotation Rings Gizmo (X/Y/Z axis lock)".to_string(),
        shortcut: Some("R"),
        keywords: "rotate turn orientation rings gizmo transform tool r".to_string(),
        base_priority: 79,
        action: PaletteAction::SetTransformTool(GizmoMode::Rotate),
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Scale Tool (T / Alt+S)".to_string(),
        subtitle: "Transform -> 3D Scale Handles Gizmo (X/Y/Z axis lock)".to_string(),
        shortcut: Some("T / Alt+S"),
        keywords: "scale resize size handles gizmo transform tool t alt+s".to_string(),
        base_priority: 79,
        action: PaletteAction::SetTransformTool(GizmoMode::Scale),
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Extrude Block Face / Region (E)".to_string(),
        subtitle: "Build -> Extrude single block or connected coplanar face outward".to_string(),
        shortcut: Some("E"),
        keywords: "extrude block face coplanar region sculpt build voxel e".to_string(),
        base_priority: 78,
        action: PaletteAction::ActivateVoxelTool(VoxelEditTool::Extrude),
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Wall / Line Builder".to_string(),
        subtitle: "Build -> Click two endpoints to build a 3D straight wall".to_string(),
        shortcut: None,
        keywords: "wall line builder bresenham straight fence build voxel".to_string(),
        base_priority: 76,
        action: PaletteAction::ActivateVoxelTool(VoxelEditTool::WallLine),
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Paste Schematic in 3D".to_string(),
        subtitle: "Schematics -> Stamp selected schematic into the world (R rotates 90°)"
            .to_string(),
        shortcut: None,
        keywords: "paste schematic stamp blueprint prefab 3d world build".to_string(),
        base_priority: 78,
        action: PaletteAction::ActivateVoxelTool(VoxelEditTool::SchematicPaste),
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Capture Schematic Area in 3D".to_string(),
        subtitle: "Schematics -> Pick Pos 1 and Pos 2 corners directly in 3D".to_string(),
        shortcut: None,
        keywords: "capture schematic area region select pos1 pos2 mark blueprint".to_string(),
        base_priority: 77,
        action: PaletteAction::ActivateVoxelTool(VoxelEditTool::SchematicSelect),
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Spawn Blank Schematic Staging Pad".to_string(),
        subtitle: "Schematics -> Build a clean 16×16 quartz pad with Pos 1 / Pos 2 framed"
            .to_string(),
        shortcut: None,
        keywords: "spawn blank schematic staging pad platform 16x16 build area".to_string(),
        base_priority: 76,
        action: PaletteAction::SpawnSchematicStagingPad,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Place Interactive Trigger Volume".to_string(),
        subtitle: "Scene -> Click in 3D to drop a 3×3×3 Trigger Volume".to_string(),
        shortcut: None,
        keywords: "place interactive trigger volume zone box 3d click logic".to_string(),
        base_priority: 76,
        action: PaletteAction::ActivateVoxelTool(VoxelEditTool::PlaceTrigger),
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Duplicate Selected (Shift+D)".to_string(),
        subtitle: "Edit -> Clone selected Actor, Light, Emitter, Trigger or Prop".to_string(),
        shortcut: Some("Shift+D"),
        keywords: "duplicate clone copy selected object shift+d blender".to_string(),
        base_priority: 75,
        action: PaletteAction::DuplicateSelected,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Delete Selected (Delete)".to_string(),
        subtitle: "Edit -> Remove selected scene object or despawn live entity".to_string(),
        shortcut: Some("Delete"),
        keywords: "delete remove despawn selected object blender".to_string(),
        base_priority: 75,
        action: PaletteAction::DeleteSelected,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Hide Selected (H)".to_string(),
        subtitle: "Edit -> Toggle visibility of the selected object".to_string(),
        shortcut: Some("H"),
        keywords: "hide visibility toggle selected object blender h".to_string(),
        base_priority: 72,
        action: PaletteAction::HideSelected,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Unhide All (Alt+H)".to_string(),
        subtitle: "Edit -> Restore visibility on all hidden objects".to_string(),
        shortcut: Some("Alt+H"),
        keywords: "unhide show all reveal visibility blender alt+h".to_string(),
        base_priority: 71,
        action: PaletteAction::UnhideAll,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Frame Selected (.)".to_string(),
        subtitle: "View -> Focus active viewport camera on current selection".to_string(),
        shortcut: Some("."),
        keywords: "frame selected focus zoom center camera period numpad blender".to_string(),
        base_priority: 74,
        action: PaletteAction::FrameSelected,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "View: Front".to_string(),
        subtitle: "View -> Snap viewport camera to Front Orthographic".to_string(),
        shortcut: None,
        keywords: "view front ortho orthographic camera axis blender".to_string(),
        base_priority: 66,
        action: PaletteAction::SetBlenderView(1),
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "View: Right".to_string(),
        subtitle: "View -> Snap viewport camera to Right Orthographic".to_string(),
        shortcut: None,
        keywords: "view right ortho orthographic camera axis blender".to_string(),
        base_priority: 66,
        action: PaletteAction::SetBlenderView(3),
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "View: Top".to_string(),
        subtitle: "View -> Snap viewport camera to Top Orthographic blueprint".to_string(),
        shortcut: None,
        keywords: "view top ortho orthographic camera blueprint axis blender".to_string(),
        base_priority: 66,
        action: PaletteAction::SetBlenderView(7),
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "View: Toggle Ortho / Perspective".to_string(),
        subtitle: "View -> Switch active viewport between Orthographic and Perspective"
            .to_string(),
        shortcut: None,
        keywords: "view toggle ortho orthographic perspective projection camera blender"
            .to_string(),
        base_priority: 67,
        action: PaletteAction::SetBlenderView(5),
    });

    // Viewport Layout & View toggles under Scene
    for (preset, label) in [
        (ViewportLayoutPreset::Single, "Viewport Layout: Single (1x)"),
        (
            ViewportLayoutPreset::DualEditorAndDirector,
            "Viewport Layout: Dual Cam (3D + Director)",
        ),
        (
            ViewportLayoutPreset::DualEditorAndTopOrtho,
            "Viewport Layout: Top + 3D Ortho",
        ),
        (ViewportLayoutPreset::QuadView, "Viewport Layout: Quad (2x2)"),
    ] {
        items.push(PaletteItem {
            category: PaletteCategory::Scene,
            title: label.to_string(),
            subtitle: "View -> Viewport Layout".to_string(),
            shortcut: None,
            keywords: format!("view viewport layout split {} {}", preset.label(), preset.tooltip())
                .to_ascii_lowercase(),
            base_priority: 67,
            action: PaletteAction::SetViewportLayout(preset),
        });
    }
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Toggle Viewport Grid".to_string(),
        subtitle: "View -> Show Grid".to_string(),
        shortcut: None,
        keywords: "view toggle grid floor guide".to_string(),
        base_priority: 56,
        action: PaletteAction::ToggleGrid,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Toggle First-Person Fly Camera".to_string(),
        subtitle: "View -> Free-fly navigation".to_string(),
        shortcut: Some("F"),
        keywords: "view camera fly first person fps wasd".to_string(),
        base_priority: 63,
        action: PaletteAction::ToggleFirstPersonFly,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Toggle Director Camera Preview".to_string(),
        subtitle: "View -> Switch 3D Editor / Director Timeline Cam".to_string(),
        shortcut: Some("Tab"),
        keywords: "view director camera timeline preview cinema".to_string(),
        base_priority: 63,
        action: PaletteAction::ToggleDirectorCamera,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Toggle 3D Onion Skinning".to_string(),
        subtitle: "View -> Ghost animation frames".to_string(),
        shortcut: None,
        keywords: "view onion skinning ghost frames animation".to_string(),
        base_priority: 54,
        action: PaletteAction::ToggleOnionSkinning,
    });
    items.push(PaletteItem {
        category: PaletteCategory::Scene,
        title: "Toggle Auto-Keyframing".to_string(),
        subtitle: "Edit -> Auto-key gizmo & inspector transforms".to_string(),
        shortcut: None,
        keywords: "edit auto key keyframe animation".to_string(),
        base_priority: 55,
        action: PaletteAction::ToggleAutoKey,
    });

    // Full searchable Entity Library (85+ mobs, actors, props)
    for (idx, entry) in ENTITY_LIBRARY.iter().enumerate() {
        items.push(PaletteItem {
            category: PaletteCategory::Scene,
            title: format!("Summon {}", entry.display_name),
            subtitle: format!("{} · {}", entry.category.full_label(), entry.id),
            shortcut: None,
            keywords: format!("summon spawn entity {} {} {}", entry.id, entry.tags, entry.summary),
            base_priority: 25,
            action: PaletteAction::SpawnEntityLibraryIndex(idx),
        });
    }

    items
}

/// Scores a single query token against `haystack` (both already lowercase).
/// Returns `Some(score)` for contiguous substring or ordered fuzzy subsequence matches.
fn score_token(token: &str, haystack: &str, is_title: bool) -> Option<i32> {
    if token.is_empty() {
        return Some(0);
    }
    if let Some(pos) = haystack.find(token) {
        let mut score = if is_title { 180 } else { 85 };
        if pos == 0 {
            score += if is_title { 140 } else { 40 };
        } else if haystack[..pos]
            .chars()
            .next_back()
            .is_some_and(|c| !c.is_ascii_alphanumeric())
        {
            score += if is_title { 95 } else { 30 };
        }
        return Some(score);
    }

    // Ordered fuzzy subsequence match (e.g. "evr" -> "Emerald Vale RPG", "wslogic" -> "Workspace Logic")
    let mut hay_chars = haystack.char_indices().peekable();
    let mut prev_match_byte: Option<usize> = None;
    let mut consecutive = 0i32;
    let mut boundary_hits = 0i32;

    for tc in token.chars() {
        let mut found = None;
        for (byte_idx, hc) in hay_chars.by_ref() {
            if hc == tc {
                found = Some(byte_idx);
                break;
            }
        }
        let byte_idx = found?;
        if let Some(prev) = prev_match_byte
            && byte_idx == prev + tc.len_utf8()
        {
            consecutive += 1;
        }
        if byte_idx == 0
            || haystack[..byte_idx]
                .chars()
                .next_back()
                .is_some_and(|c| !c.is_ascii_alphanumeric())
        {
            boundary_hits += 1;
        }
        prev_match_byte = Some(byte_idx);
    }

    let base = if is_title { 45 } else { 15 };
    Some(base + consecutive * 14 + boundary_hits * 18)
}

/// Computes fuzzy + multi-token relevance score for `item` against `query`.
/// Returns `None` if any query token fails to match.
pub fn score_palette_item(item: &PaletteItem, query: &str) -> Option<i32> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Some(item.base_priority);
    }

    let q_lower = trimmed.to_ascii_lowercase();
    let title_lower = item.title.to_ascii_lowercase();
    let sub_lower = item.subtitle.to_ascii_lowercase();
    let kw_lower = item.keywords.to_ascii_lowercase();
    let cat_lower = item.category.label().to_ascii_lowercase();

    let mut total = item.base_priority / 3;

    if title_lower == q_lower {
        total += 1000;
    } else if title_lower.starts_with(&q_lower) {
        total += 520;
    } else if title_lower.contains(&q_lower) {
        total += 260;
    }

    for token in q_lower.split_whitespace() {
        let best = [
            score_token(token, &title_lower, true),
            score_token(token, &cat_lower, false).map(|s| s + 25),
            score_token(token, &sub_lower, false),
            score_token(token, &kw_lower, false),
        ]
        .into_iter()
        .flatten()
        .max()?;
        total += best;
    }

    Some(total)
}

/// Filters and ranks `items` for `query`, returning references sorted best-first.
pub fn rank_palette_items<'a>(items: &'a [PaletteItem], query: &str) -> Vec<&'a PaletteItem> {
    let mut scored: Vec<(i32, &'a PaletteItem)> = items
        .iter()
        .filter_map(|item| score_palette_item(item, query).map(|s| (s, item)))
        .collect();

    scored.sort_by(|(sa, a), (sb, b)| {
        sb.cmp(sa)
            .then_with(|| a.title.len().cmp(&b.title.len()))
            .then_with(|| a.title.cmp(&b.title))
    });

    // When query is empty, show curated top-level commands cleanly without overwhelming the list
    let limit = if query.trim().is_empty() { 40 } else { 64 };
    scored.into_iter().take(limit).map(|(_, item)| item).collect()
}

/// Executes a [`PaletteAction`] directly against `state`.
pub fn execute_palette_action(state: &mut StudioState, action: &PaletteAction, screen_center: Pos2) {
    let anchor = state.default_insert_anchor();
    match action {
        PaletteAction::SwitchWorkspace(ws) => {
            state.forced_workspace = None;
            state.set_workspace(*ws);
        }
        PaletteAction::OpenAiChatWorkspace => {
            state.forced_workspace = None;
            state.set_workspace(Workspace::AiChat);
            ensure_tab_open_and_focused(state, StudioTab::AiChat);
            state.status_message = "Opened AI Chat & ACP Workspace".to_string();
        }
        PaletteAction::OpenUiDesigner => {
            state.forced_workspace = None;
            state.set_workspace(Workspace::Ui);
            ensure_tab_open_and_focused(state, StudioTab::UiCanvas);
            state.status_message = "Opened Visual UI & Menu Designer".to_string();
        }
        PaletteAction::ResetWorkspaceLayout => {
            state.reset_workspace_layout();
        }
        PaletteAction::FocusPanel(tab) => {
            ensure_tab_open_and_focused(state, *tab);
        }
        PaletteAction::OpenShowcaseEditor(kind) => {
            state
                .pending_commands
                .push(StudioCommand::LaunchShowcase(*kind));
            state.push_event_log(format!(
                "[showcase] Opening {} in Editor",
                kind.short_label()
            ));
            state.status_message =
                format!("Opening Showcase in Editor: {}...", kind.short_label());
        }
        PaletteAction::PlayShowcaseStandalone(kind) => {
            state
                .pending_commands
                .push(StudioCommand::LaunchStandaloneWindow(Some(*kind)));
            state.status_message = format!(
                "Launching {} in Standalone Game Window...",
                kind.short_label()
            );
        }
        PaletteAction::LoadLegacyTemplate(path) => {
            state
                .pending_commands
                .push(StudioCommand::LoadExperience(PathBuf::from(path)));
        }
        PaletteAction::InsertActor(skin) => {
            state.insert_animated_actor_at(skin, anchor);
        }
        PaletteAction::InsertWarmPointLight => {
            state.insert_warm_point_light_at(anchor);
        }
        PaletteAction::InsertNeonCyanLight => {
            state.insert_neon_cyan_point_light_at(anchor);
        }
        PaletteAction::InsertVolumetricSpotlight => {
            state.insert_volumetric_spotlight_at(anchor);
        }
        PaletteAction::InsertParticleEmitter(kind) => {
            state.insert_particle_emitter_at(*kind, anchor);
        }
        PaletteAction::InsertTriggerZone => {
            state.insert_trigger_zone_at(anchor);
        }
        PaletteAction::InsertNpcTalkTrigger => {
            state.insert_npc_talk_interaction_at("Villager NPC", anchor);
        }
        PaletteAction::InsertInspectMarker => {
            state.insert_inspect_marker_at(anchor);
        }
        PaletteAction::InsertBuiltinProp(kind) => {
            state.insert_builtin_prop_at(*kind, anchor);
        }
        PaletteAction::SpawnEntityLibraryIndex(idx) => {
            if let Some(entry) = ENTITY_LIBRARY.get(*idx) {
                state.spawn_from_entity_library(entry, anchor);
            }
        }
        PaletteAction::OpenEntityLibraryPicker => {
            state.open_entity_library_picker(anchor, screen_center);
        }
        PaletteAction::OpenWorkbench => {
            state.open_workbench(None, Some(anchor));
        }
        PaletteAction::SetViewportLayout(preset) => {
            state.apply_viewport_layout(*preset);
        }
        PaletteAction::ToggleGrid => {
            state.overlays.show_grid = !state.overlays.show_grid;
            state.status_message = if state.overlays.show_grid {
                "Viewport Grid: Shown".to_string()
            } else {
                "Viewport Grid: Hidden".to_string()
            };
        }
        PaletteAction::ToggleFirstPersonFly => {
            state.toggle_first_person_camera();
        }
        PaletteAction::ToggleDirectorCamera => {
            let next = if state.use_director_camera() {
                ViewportCameraBinding::EditorPerspective
            } else {
                ViewportCameraBinding::DirectorTimeline
            };
            state.set_active_camera_binding(next);
        }
        PaletteAction::ToggleOnionSkinning => {
            state.overlays.onion_skin_enabled = !state.overlays.onion_skin_enabled;
        }
        PaletteAction::ToggleAutoKey => {
            state.auto_key = !state.auto_key;
            state.status_message = if state.auto_key {
                "Auto-Key ON".to_string()
            } else {
                "Auto-Key OFF".to_string()
            };
        }
        PaletteAction::TogglePlayInEditor => {
            state.toggle_runtime_mode();
        }
        PaletteAction::LaunchStandaloneCurrent => {
            state.sync_extensions_to_sequence();
            state
                .pending_commands
                .push(StudioCommand::LaunchStandaloneWindow(state.active_showcase));
            state.status_message =
                "Launching Standalone Game Window (zero Editor UI)...".to_string();
        }
        PaletteAction::ToggleMcprRecording => {
            state
                .pending_commands
                .push(StudioCommand::ToggleMcprRecording);
        }
        PaletteAction::ToggleFlashbackRecording => {
            if state.flash_recording {
                state.stop_flash_recording();
            } else {
                state.start_flash_recording();
            }
        }
        PaletteAction::BakeFlashbackClip => {
            state.bake_flashback_clip_to_timeline();
        }
        PaletteAction::ToggleEditorWorldSim => {
            state.set_editor_paused(!state.editor_world_paused);
        }
        PaletteAction::OpenWorldHub(tab) => {
            state.open_world_hub(*tab);
        }
        PaletteAction::SaveProject => {
            state.trigger_save_project();
        }
        PaletteAction::LoadProject => {
            let path = PathBuf::from(state.project_path_input.trim());
            state.pending_commands.push(StudioCommand::LoadProject(path));
        }
        PaletteAction::OpenVideoExport => {
            state.video_export_open = true;
            if state.video_export_end_s <= state.video_export_start_s {
                state.video_export_start_s = 0.0;
                state.video_export_end_s = state.sequence.duration.max(1.0);
            }
        }
        PaletteAction::ExportHmod { test_in_horizon } => {
            state.sync_extensions_to_sequence();
            let fallback = if state.active_experience_name.trim().is_empty() {
                state.sequence.name.clone()
            } else {
                state.active_experience_name.clone()
            };
            let name = if state.hmod_name_input.trim().is_empty() {
                fallback
            } else {
                state.hmod_name_input.clone()
            };
            state.pending_commands.push(StudioCommand::ExportHmod {
                output_dir: PathBuf::from(".local/hmod_export"),
                name,
                test_in_horizon: *test_in_horizon,
            });
        }
        PaletteAction::ExportStandalone => {
            state.sync_extensions_to_sequence();
            let name = if state.active_experience_name.trim().is_empty() {
                state.sequence.name.clone()
            } else {
                state.active_experience_name.clone()
            };
            state.pending_commands.push(StudioCommand::ExportStandalone {
                output_dir: PathBuf::from(".local/standalone_export"),
                name,
            });
        }
        PaletteAction::Undo => {
            state.universal_undo();
        }
        PaletteAction::Redo => {
            state.universal_redo();
        }
        PaletteAction::ToggleEditHistory => {
            state.undo_history_popup_open = !state.undo_history_popup_open;
        }
        PaletteAction::OpenShortcutsModal => {
            state.shortcuts_modal_open = true;
        }
        PaletteAction::ShowStartHereChecklist => {
            state.start_here_dismissed = false;
        }
        PaletteAction::CloseActiveWorld => {
            state.pending_commands.push(StudioCommand::CloseWorld);
        }
        PaletteAction::SelectObjectsTool => {
            state.enter_object_select_mode();
        }
        PaletteAction::SetTransformTool(mode) => {
            state.set_transform_tool(*mode);
        }
        PaletteAction::ActivateVoxelTool(tool) => {
            state.voxel.enabled = true;
            state.voxel.tool = *tool;
            state.status_message = match tool {
                VoxelEditTool::Extrude => {
                    "Extrude Tool (E) — click a block face to extrude single block or coplanar region"
                        .to_string()
                }
                VoxelEditTool::WallLine => {
                    "Wall / Line Builder — click start and end points in 3D to build a wall"
                        .to_string()
                }
                VoxelEditTool::SchematicPaste => {
                    "Paste Schematic in 3D — click in viewport to stamp (R rotates 90°)"
                        .to_string()
                }
                VoxelEditTool::SchematicSelect => {
                    "Capture Schematic Area — click Pos 1 and Pos 2 corners in 3D".to_string()
                }
                VoxelEditTool::PlaceTrigger => {
                    "Place Trigger Volume — click in 3D to drop a 3×3×3 interactive trigger"
                        .to_string()
                }
                other => format!("Active Build Tool: {}", other.label()),
            };
        }
        PaletteAction::SpawnSchematicStagingPad => {
            let origin = staging_pad_origin(state);
            state
                .pending_commands
                .push(StudioCommand::SpawnSchematicStagingArea { origin });
            state.status_message = format!(
                "Spawning 16×16 Schematic Staging Pad at ({}, {}, {})...",
                origin.x, origin.y, origin.z
            );
        }
        PaletteAction::DuplicateSelected => {
            state.duplicate_selected();
        }
        PaletteAction::DeleteSelected => {
            state.delete_selected();
        }
        PaletteAction::HideSelected => {
            state.toggle_hide_selected();
        }
        PaletteAction::UnhideAll => {
            state.unhide_all();
        }
        PaletteAction::FrameSelected => {
            state.frame_selected_camera();
        }
        PaletteAction::SetBlenderView(view) => {
            state.set_blender_ortho_view(*view);
        }
    }
}

/// Renders a dimmed full-viewport modal backdrop; returns `true` if clicked.
fn draw_modal_backdrop(ctx: &egui::Context, id_salt: &'static str, alpha: u8) -> bool {
    let screen = ctx.content_rect();
    let resp = egui::Area::new(Id::unique(id_salt))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (rect, sense_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(8, 10, 14, alpha));
            sense_resp.clicked()
        });
    resp.inner
}

/// Renders the `Ctrl+K` floating Command Palette modal when `state.command_palette_open` is set.
pub fn draw_command_palette(state: &mut StudioState, ctx: &egui::Context) {
    if !state.command_palette_open {
        return;
    }

    let items = build_palette_items(state);
    let results = rank_palette_items(&items, &state.command_palette_query);
    let result_count = results.len();
    if result_count == 0 {
        state.command_palette_selected = 0;
    } else if state.command_palette_selected >= result_count {
        state.command_palette_selected = result_count - 1;
    }

    // Handle keyboard navigation before TextEdit consumes Arrow/Enter/Escape
    let mut close_now = false;
    let mut execute_selected = false;
    let mut kb_moved = false;

    ctx.input_mut(|i| {
        if i.consume_key(Modifiers::NONE, Key::Escape) {
            close_now = true;
        } else if i.consume_key(Modifiers::NONE, Key::ArrowDown) && result_count > 0 {
            state.command_palette_selected = (state.command_palette_selected + 1) % result_count;
            kb_moved = true;
        } else if i.consume_key(Modifiers::NONE, Key::ArrowUp) && result_count > 0 {
            state.command_palette_selected =
                (state.command_palette_selected + result_count - 1) % result_count;
            kb_moved = true;
        } else if i.consume_key(Modifiers::NONE, Key::Enter) && result_count > 0 {
            execute_selected = true;
        }
    });

    if close_now {
        state.command_palette_open = false;
        state.command_palette_just_opened = false;
        return;
    }

    if draw_modal_backdrop(ctx, "studio_command_palette_backdrop", 150) {
        state.command_palette_open = false;
        state.command_palette_just_opened = false;
        return;
    }

    let screen = ctx.content_rect();
    let modal_w = 540.0f32.min((screen.width() - 32.0).max(300.0));
    let modal_x = screen.center().x - modal_w * 0.5;
    let modal_y = (screen.top() + 72.0).min((screen.bottom() - 260.0).max(screen.top() + 16.0));
    let list_max_h = (screen.height() - 220.0).clamp(180.0, 340.0);

    let mut chosen_action: Option<PaletteAction> = if execute_selected {
        results
            .get(state.command_palette_selected)
            .map(|it| it.action.clone())
    } else {
        None
    };

    let area_resp = egui::Area::new(Id::unique("studio_command_palette_modal"))
        .order(Order::Foreground)
        .fixed_pos(Pos2::new(modal_x, modal_y))
        .interactable(true)
        .show(ctx, |ui| {
            Frame::new()
                .fill(theme::BG_PANEL)
                .stroke(Stroke::new(1.2, theme::BORDER_STRONG))
                .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
                .inner_margin(Margin::same(10))
                .shadow(egui::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(0, 0, 0, 140),
                })
                .show(ui, |ui| {
                    let inner_w = (modal_w - 20.0).max(260.0);
                    ui.set_width(inner_w);
                    ui.spacing_mut().item_spacing.y = 6.0;

                    // Header search input bar (auto-focused on open)
                    let mut query_changed = false;
                    Frame::new()
                        .fill(theme::BG_VOID)
                        .stroke(Stroke::new(1.0, theme::ACCENT_BLUE))
                        .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
                        .inner_margin(Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.set_width((inner_w - 18.0).max(220.0));
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let (icon_rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                paint_search(ui.painter(), icon_rect, theme::TEXT_SECONDARY);

                                let clear_reserve = if state.command_palette_query.is_empty() {
                                    0.0
                                } else {
                                    20.0
                                };
                                let edit_w = (ui.available_width() - clear_reserve).max(80.0);
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut state.command_palette_query)
                                        .id_salt("studio_command_palette_input")
                                        .hint_text(
                                            RichText::new(
                                                "Search commands, workspaces, panels, showcases, entities...",
                                            )
                                            .size(12.0)
                                            .color(theme::TEXT_MUTED),
                                        )
                                        .frame(Frame::NONE)
                                        .desired_width(edit_w),
                                );
                                if state.command_palette_just_opened {
                                    resp.request_focus();
                                    state.command_palette_just_opened = false;
                                }
                                if resp.changed() {
                                    query_changed = true;
                                }

                                if !state.command_palette_query.is_empty() {
                                    let (x_rect, x_resp) =
                                        ui.allocate_exact_size(Vec2::splat(15.0), Sense::click());
                                    let x_col = if x_resp.hovered() {
                                        Color32::WHITE
                                    } else {
                                        theme::TEXT_MUTED
                                    };
                                    paint_close_x(ui.painter(), x_rect.shrink(2.0), x_col);
                                    if x_resp.on_hover_text("Clear search").clicked() {
                                        state.command_palette_query.clear();
                                        query_changed = true;
                                    }
                                }
                            });
                        });

                    if query_changed {
                        state.command_palette_selected = 0;
                    }

                    // Scrollable results list
                    ScrollArea::vertical()
                        .id_salt("studio_command_palette_scroll")
                        .max_height(list_max_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.set_width(inner_w);
                            if results.is_empty() {
                                ui.add_space(10.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "No matching commands for \"{}\"",
                                            state.command_palette_query.trim()
                                        ))
                                        .size(12.0)
                                        .color(theme::TEXT_MUTED),
                                    );
                                });
                                ui.add_space(10.0);
                                return;
                            }

                            ui.spacing_mut().item_spacing.y = 2.0;
                            for (idx, item) in results.iter().enumerate() {
                                let selected = idx == state.command_palette_selected;
                                let row_resp = draw_palette_row(ui, item, selected, inner_w - 6.0);
                                if kb_moved && selected {
                                    row_resp.scroll_to_me(Some(Align::Center));
                                }
                                if row_resp.hovered() && ui.input(|i| i.pointer.delta().length_sq() > 0.0) {
                                    state.command_palette_selected = idx;
                                }
                                if row_resp.clicked() {
                                    chosen_action = Some(item.action.clone());
                                }
                            }
                        });

                    // Calm footer bar
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Up/Down Navigate · Enter Execute · Esc Close")
                                .size(10.5)
                                .color(theme::TEXT_MUTED),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{result_count} commands"))
                                    .monospace()
                                    .size(10.5)
                                    .color(theme::TEXT_MUTED),
                            );
                        });
                    });
                });
        });

    ctx.move_to_top(area_resp.response.layer_id);

    if let Some(action) = chosen_action {
        state.command_palette_open = false;
        state.command_palette_just_opened = false;
        execute_palette_action(state, &action, screen.center());
    }
}

fn draw_palette_row(
    ui: &mut egui::Ui,
    item: &PaletteItem,
    selected: bool,
    width: f32,
) -> egui::Response {
    let row_h = 34.0f32;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width.max(200.0), row_h), Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let (fill, stroke) = if selected {
            (theme::ACCENT_BLUE_FILL, Stroke::new(1.0, theme::ACCENT_BLUE))
        } else if hovered {
            (theme::BG_HOVER, Stroke::new(1.0, theme::BORDER_SUBTLE))
        } else {
            (Color32::TRANSPARENT, Stroke::NONE)
        };

        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            fill,
            stroke,
            StrokeKind::Inside,
        );

        // Render structured row inside child Ui
        let inner_rect = rect.shrink2(Vec2::new(8.0, 3.0));
        let mut row_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        row_ui.spacing_mut().item_spacing.x = 8.0;

        // Category status_pill
        let _ = status_pill(&mut row_ui, item.category.label(), item.category.tone());

        // Right-aligned shortcut badge measurement
        let sc_reserve = if let Some(sc) = item.shortcut {
            (sc.len() as f32 * 7.0 + 18.0).max(40.0)
        } else {
            0.0
        };
        let text_w = (row_ui.available_width() - sc_reserve - 6.0).max(80.0);

        row_ui.allocate_ui_with_layout(
            Vec2::new(text_w, inner_rect.height()),
            Layout::top_down(Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.set_max_width(text_w);
                ui.add(
                    egui::Label::new(
                        RichText::new(&item.title)
                            .size(12.0)
                            .strong()
                            .color(if selected {
                                Color32::WHITE
                            } else {
                                theme::TEXT_PRIMARY
                            }),
                    )
                    .truncate()
                    .selectable(false),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(&item.subtitle)
                            .size(10.5)
                            .color(theme::TEXT_MUTED),
                    )
                    .truncate()
                    .selectable(false),
                );
            },
        );

        if let Some(sc) = item.shortcut {
            row_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                draw_keycap(ui, sc);
            });
        }
    }

    resp
}

fn draw_keycap(ui: &mut egui::Ui, text: &str) {
    let font = FontId::monospace(10.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, theme::TEXT_PRIMARY);
    let size = galley.size() + Vec2::new(10.0, 4.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect(
            rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            theme::BG_VOID,
            Stroke::new(1.0, theme::BORDER_STRONG),
            StrokeKind::Inside,
        );
        p.galley(
            Pos2::new(
                rect.center().x - galley.size().x * 0.5,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            theme::TEXT_PRIMARY,
        );
    }
}

/// Renders the categorized 2-column Keyboard Shortcuts reference modal when
/// `state.shortcuts_modal_open` is set.
pub fn draw_shortcuts_modal(state: &mut StudioState, ctx: &egui::Context) {
    if !state.shortcuts_modal_open {
        return;
    }

    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        state.shortcuts_modal_open = false;
        return;
    }

    if draw_modal_backdrop(ctx, "studio_shortcuts_backdrop", 150) {
        state.shortcuts_modal_open = false;
        return;
    }

    let screen = ctx.content_rect();
    let modal_w = 680.0f32.min((screen.width() - 32.0).max(340.0));
    let modal_max_h = (screen.height() - 64.0).clamp(260.0, 540.0);
    let modal_pos = Pos2::new(
        screen.center().x - modal_w * 0.5,
        (screen.center().y - modal_max_h * 0.5).max(screen.top() + 24.0),
    );

    let mut close_clicked = false;

    let area_resp = egui::Area::new(Id::unique("studio_shortcuts_modal"))
        .order(Order::Foreground)
        .fixed_pos(modal_pos)
        .interactable(true)
        .show(ctx, |ui| {
            Frame::new()
                .fill(theme::BG_PANEL)
                .stroke(Stroke::new(1.2, theme::BORDER_STRONG))
                .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
                .inner_margin(Margin::same(14))
                .shadow(egui::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(0, 0, 0, 145),
                })
                .show(ui, |ui| {
                    let inner_w = (modal_w - 28.0).max(280.0);
                    ui.set_width(inner_w);
                    ui.spacing_mut().item_spacing.y = 8.0;

                    // Header
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Keyboard Shortcuts")
                                .strong()
                                .size(15.0)
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(
                                ui,
                                22.0,
                                false,
                                true,
                                "Close (Esc)",
                                paint_close_x,
                            )
                            .clicked()
                            {
                                close_clicked = true;
                            }
                        });
                    });
                    ui.separator();

                    // Categorized 2-column grid
                    ScrollArea::vertical()
                        .id_salt("studio_shortcuts_scroll")
                        .max_height((modal_max_h - 104.0).max(160.0))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.columns(2, |cols| {
                                // Left Column
                                cols[0].spacing_mut().item_spacing.y = 8.0;
                                draw_shortcut_section(
                                    &mut cols[0],
                                    "Camera Navigation",
                                    &[
                                        ("WASD / Arrows", "Move Camera"),
                                        ("Space", "Move Up"),
                                        ("Ctrl (solo) / C", "Move Down"),
                                        ("Shift", "Fast Move"),
                                        ("RMB Drag", "Orbit / Look Around"),
                                        ("MMB Drag", "Orbit Camera"),
                                        ("Shift+MMB", "Pan Camera"),
                                        (".", "Frame Selected"),
                                        ("F", "First-Person Fly"),
                                    ],
                                );
                                draw_shortcut_section(
                                    &mut cols[0],
                                    "Global & Modals",
                                    &[
                                        ("Shift+A", "Open Creation Workbench"),
                                        ("Ctrl+K", "Open Command Palette"),
                                        ("Ctrl+Shift+P", "Open Command Palette (Alt)"),
                                        ("Ctrl+O", "Project & Showcase Hub"),
                                        ("Ctrl+S", "Save Active Project / World"),
                                        ("Ctrl+Z / Ctrl+Y", "Universal Undo / Redo"),
                                        ("Esc", "Dismiss Modal / Cancel Tool"),
                                    ],
                                );
                                draw_shortcut_section(
                                    &mut cols[0],
                                    "Workspaces & Play",
                                    &[
                                        ("Ctrl+0", "AI Chat Workspace (ACP)"),
                                        ("Ctrl+1 .. 6", "Build / Anim / Logic / UI / Game / Play"),
                                        ("F5", "Play in Editor (PIE)"),
                                        ("Shift+F5", "Stop & Return to Editor"),
                                    ],
                                );

                                // Right Column
                                cols[1].spacing_mut().item_spacing.y = 8.0;
                                draw_shortcut_section(
                                    &mut cols[1],
                                    "Transform & Selection",
                                    &[
                                        ("V", "Select Objects Tool"),
                                        ("G", "Move Tool"),
                                        ("R", "Rotate Tool"),
                                        ("T / Alt+S", "Scale Tool"),
                                        ("X / Y / Z", "Axis Lock (while dragging)"),
                                        ("Shift+D", "Duplicate Selected"),
                                        ("Delete", "Delete Selected"),
                                        ("H / Alt+H", "Hide / Unhide All"),
                                    ],
                                );
                                draw_shortcut_section(
                                    &mut cols[1],
                                    "Fast Block Building",
                                    &[
                                        ("E", "Extrude Face / Region"),
                                        ("Alt+1..6", "Switch Sculpt Tools"),
                                        ("MMB Click", "Eyedropper Block"),
                                        ("R (in Paste)", "Rotate Schematic 90°"),
                                        ("B", "Toggle Voxel Block Editor"),
                                        ("1 .. 9", "Select Hotbar Block Slot"),
                                        ("[ / ]", "Brush Radius Down / Up"),
                                    ],
                                );
                                draw_shortcut_section(
                                    &mut cols[1],
                                    "Timeline & Animation",
                                    &[
                                        ("Shift+Space", "Play / Pause Timeline"),
                                        ("I", "Insert Keyframe on Selection"),
                                        ("Tab", "Toggle Director Camera Preview"),
                                    ],
                                );
                            });
                        });

                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Press Esc or click outside to close.")
                                .size(11.0)
                                .color(theme::TEXT_MUTED),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if styled_button(ui, "Close", ButtonRole::Secondary).clicked() {
                                close_clicked = true;
                            }
                        });
                    });
                });
        });

    ctx.move_to_top(area_resp.response.layer_id);

    if close_clicked {
        state.shortcuts_modal_open = false;
    }
}

fn draw_shortcut_section(ui: &mut egui::Ui, title: &str, rows: &[(&str, &str)]) {
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.label(
            RichText::new(title)
                .strong()
                .size(12.5)
                .color(Color32::from_rgb(132, 174, 232)),
        );
        ui.separator();
        for &(key, desc) in rows {
            ui.horizontal(|ui| {
                ui.label(RichText::new(desc).size(11.5).color(theme::TEXT_SECONDARY));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    draw_keycap(ui, key);
                });
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Selection;
    use egui::Rect;

    #[test]
    fn fuzzy_ranking_prioritizes_exact_prefix_tokens_and_subsequences() {
        let state = StudioState::default();
        let items = build_palette_items(&state);

        // Multi-token query finds Game workspace first
        let ws_results = rank_palette_items(&items, "switch game");
        assert!(!ws_results.is_empty());
        assert_eq!(
            ws_results[0].action,
            PaletteAction::SwitchWorkspace(Workspace::Game)
        );

        // UI Designer & UI workspace queries resolve cleanly
        let ui_designer_results = rank_palette_items(&items, "open ui designer");
        assert!(!ui_designer_results.is_empty());
        assert_eq!(ui_designer_results[0].action, PaletteAction::OpenUiDesigner);
        let ui_ws_results = rank_palette_items(&items, "switch ui");
        assert!(
            ui_ws_results
                .iter()
                .any(|it| it.action == PaletteAction::SwitchWorkspace(Workspace::Ui))
        );

        // Panel lookup ranks Lighting & FX first
        let fx_results = rank_palette_items(&items, "lighting fx");
        assert!(!fx_results.is_empty());
        assert_eq!(
            fx_results[0].action,
            PaletteAction::FocusPanel(StudioTab::CinematicsFx)
        );

        // Showcase lookup ranks Emerald Vale RPG & Minecraft Dungeons
        let rpg_results = rank_palette_items(&items, "emerald vale");
        assert!(rpg_results.iter().any(|it| matches!(
            it.action,
            PaletteAction::OpenShowcaseEditor(StudioShowcaseKind::EmeraldValeRpg)
        )));

        let dungeons_results = rank_palette_items(&items, "minecraft dungeons");
        assert!(dungeons_results.iter().any(|it| {
            it.title == "Open Showcase: Minecraft Dungeons"
                && it.action
                    == PaletteAction::OpenShowcaseEditor(StudioShowcaseKind::MinecraftDungeons)
        }));
        assert!(dungeons_results.iter().any(|it| {
            it.title == "Play Standalone: Minecraft Dungeons"
                && it.action
                    == PaletteAction::PlayShowcaseStandalone(StudioShowcaseKind::MinecraftDungeons)
        }));
        let arpg_results = rank_palette_items(&items, "isometric arpg");
        assert!(arpg_results.iter().any(|it| {
            it.action == PaletteAction::OpenShowcaseEditor(StudioShowcaseKind::MinecraftDungeons)
        }));
        let survivors_results = rank_palette_items(&items, "megabonk horde");
        assert!(survivors_results.iter().any(|it| {
            it.action == PaletteAction::OpenShowcaseEditor(StudioShowcaseKind::MinecraftSurvivors)
        }));
        let sims_results = rank_palette_items(&items, "suburban cutaway pie menu plumbob");
        assert!(sims_results.iter().any(|it| {
            it.action == PaletteAction::OpenShowcaseEditor(StudioShowcaseKind::BlockSims)
        }));

        // AI Chat Workspace & The Sign in the Dark Animation resolve cleanly
        let ai_chat_results = rank_palette_items(&items, "open ai chat");
        assert!(!ai_chat_results.is_empty());
        assert_eq!(ai_chat_results[0].action, PaletteAction::OpenAiChatWorkspace);

        let cave_fall_results = rank_palette_items(&items, "sign in the dark");
        assert!(cave_fall_results.iter().any(|it| {
            it.title == "Launch The Sign in the Dark Animation"
                && it.action
                    == PaletteAction::OpenShowcaseEditor(StudioShowcaseKind::CaveFallShort)
        }));

        // Entity lookup finds Warden summon
        let warden_results = rank_palette_items(&items, "summon warden");
        assert!(
            warden_results
                .iter()
                .any(|it| it.title.contains("Warden")),
            "expected Warden entity in palette results"
        );

        // Subsequence fuzzy match works (e.g. "pih" / "plst")
        let fuzzy_results = rank_palette_items(&items, "plst");
        assert!(
            fuzzy_results
                .iter()
                .any(|it| it.action == PaletteAction::SwitchWorkspace(Workspace::Playtest)),
            "expected Playtest workspace via fuzzy subsequence match"
        );
    }

    #[test]
    fn palette_executes_workspace_panel_showcase_and_entity_actions() {
        let mut state = StudioState::default();
        let center = Pos2::new(640.0, 380.0);

        // 1. Workspace switch, Open AI Chat Workspace & Open UI Designer
        execute_palette_action(
            &mut state,
            &PaletteAction::OpenAiChatWorkspace,
            center,
        );
        assert_eq!(state.workspace, Workspace::AiChat);
        assert!(state.dock_state.find_tab(&StudioTab::AiChat).is_some());

        execute_palette_action(
            &mut state,
            &PaletteAction::OpenUiDesigner,
            center,
        );
        assert_eq!(state.workspace, Workspace::Ui);
        assert!(state.dock_state.find_tab(&StudioTab::UiCanvas).is_some());
        assert!(state.dock_state.find_tab(&StudioTab::UiInspector).is_some());

        execute_palette_action(
            &mut state,
            &PaletteAction::SwitchWorkspace(Workspace::Logic),
            center,
        );
        assert_eq!(state.workspace, Workspace::Logic);

        // 2. Panel focus (opens absent Behaviors panel and keeps it open)
        assert!(state.dock_state.find_tab(&StudioTab::Behaviors).is_none());
        execute_palette_action(
            &mut state,
            &PaletteAction::FocusPanel(StudioTab::Behaviors),
            center,
        );
        assert!(state.dock_state.find_tab(&StudioTab::Behaviors).is_some());

        // 3. Showcase launch (Editor + Standalone)
        let _ = state.take_commands();
        execute_palette_action(
            &mut state,
            &PaletteAction::OpenShowcaseEditor(StudioShowcaseKind::EmeraldValeRpg),
            center,
        );
        execute_palette_action(
            &mut state,
            &PaletteAction::PlayShowcaseStandalone(StudioShowcaseKind::DoomcraftFps),
            center,
        );
        execute_palette_action(
            &mut state,
            &PaletteAction::OpenShowcaseEditor(StudioShowcaseKind::MinecraftDungeons),
            center,
        );
        execute_palette_action(
            &mut state,
            &PaletteAction::PlayShowcaseStandalone(StudioShowcaseKind::MinecraftDungeons),
            center,
        );
        let cmds = state.take_commands();
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::LaunchShowcase(StudioShowcaseKind::EmeraldValeRpg)
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::LaunchStandaloneWindow(Some(StudioShowcaseKind::DoomcraftFps))
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::LaunchShowcase(StudioShowcaseKind::MinecraftDungeons)
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::LaunchStandaloneWindow(Some(StudioShowcaseKind::MinecraftDungeons))
        )));

        // 4. Scene & Entity insertion (actor, light, and ENTITY_LIBRARY mob)
        let actors_before = state.sequence.actors.len();
        execute_palette_action(&mut state, &PaletteAction::InsertActor("alex"), center);
        assert_eq!(state.sequence.actors.len(), actors_before + 1);

        let lights_before = state.cinematics.lighting.lights.len();
        execute_palette_action(&mut state, &PaletteAction::InsertWarmPointLight, center);
        assert_eq!(state.cinematics.lighting.lights.len(), lights_before + 1);
        assert!(matches!(state.selection, Selection::SceneLight(_)));

        let villager_idx = ENTITY_LIBRARY
            .iter()
            .position(|e| e.id == "minecraft:villager")
            .expect("villager exists in ENTITY_LIBRARY");
        let _ = state.take_commands();
        execute_palette_action(
            &mut state,
            &PaletteAction::SpawnEntityLibraryIndex(villager_idx),
            center,
        );
        let spawn_cmds = state.take_commands();
        assert!(spawn_cmds.iter().any(|c| matches!(
            c,
            StudioCommand::SummonEntityEx { kind, .. } if kind == "minecraft:villager"
        )));
    }

    #[test]
    fn headless_command_palette_and_shortcuts_modal_render_and_navigate() {
        let ctx = egui::Context::default();
        theme::apply_theme(&ctx);
        let mut state = StudioState::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 760.0));

        // 1. Open Command Palette and render empty + filtered states
        state.open_command_palette();
        let raw = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            draw_command_palette(&mut state, ui.ctx());
        });
        out.textures_delta.clear();
        assert!(!state.command_palette_just_opened);

        // 2. Navigate down via ArrowDown and execute via Enter
        state.command_palette_query = "switch animate".into();
        state.command_palette_selected = 0;
        let enter_raw = egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut out = ctx.run_ui(enter_raw, |ui| {
            draw_command_palette(&mut state, ui.ctx());
        });
        out.textures_delta.clear();
        assert!(!state.command_palette_open);
        assert_eq!(state.workspace, Workspace::Animate);

        // 3. Render Keyboard Shortcuts modal and dismiss with Escape
        state.shortcuts_modal_open = true;
        let mut out = ctx.run_ui(raw, |ui| {
            draw_shortcuts_modal(&mut state, ui.ctx());
        });
        out.textures_delta.clear();
        assert!(state.shortcuts_modal_open);

        let esc_raw = egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut out = ctx.run_ui(esc_raw, |ui| {
            draw_shortcuts_modal(&mut state, ui.ctx());
        });
        out.textures_delta.clear();
        assert!(!state.shortcuts_modal_open);
    }

    #[test]
    fn blender_and_schematics_palette_commands_rank_and_execute() {
        let mut state = StudioState::default();
        let center = Pos2::new(640.0, 380.0);
        let items = build_palette_items(&state);

        // Verify key new entries are discoverable via search
        assert!(
            rank_palette_items(&items, "extrude")
                .iter()
                .any(|it| it.action == PaletteAction::ActivateVoxelTool(VoxelEditTool::Extrude))
        );
        assert!(
            rank_palette_items(&items, "paste schematic")
                .iter()
                .any(|it| it.action == PaletteAction::ActivateVoxelTool(VoxelEditTool::SchematicPaste))
        );
        assert!(
            rank_palette_items(&items, "staging pad")
                .iter()
                .any(|it| it.action == PaletteAction::SpawnSchematicStagingPad)
        );
        assert!(
            rank_palette_items(&items, "open schematics panel")
                .iter()
                .any(|it| it.action == PaletteAction::FocusPanel(StudioTab::Schematics))
        );
        assert!(
            rank_palette_items(&items, "creation workbench")
                .iter()
                .any(|it| it.action == PaletteAction::OpenWorkbench)
        );
        execute_palette_action(&mut state, &PaletteAction::OpenWorkbench, center);
        assert!(state.workbench.drawer_open);
        assert!(state.workbench.drawer_anchor.is_some());
        assert!(
            rank_palette_items(&items, "duplicate selected")
                .iter()
                .any(|it| it.action == PaletteAction::DuplicateSelected)
        );
        assert!(
            rank_palette_items(&items, "toggle ortho")
                .iter()
                .any(|it| it.action == PaletteAction::SetBlenderView(5))
        );

        // Execute transform, voxel, staging pad, and view actions
        execute_palette_action(
            &mut state,
            &PaletteAction::SetTransformTool(GizmoMode::Scale),
            center,
        );
        assert_eq!(state.gizmo_mode, GizmoMode::Scale);
        assert_eq!(state.voxel.tool, VoxelEditTool::Select);

        execute_palette_action(
            &mut state,
            &PaletteAction::ActivateVoxelTool(VoxelEditTool::WallLine),
            center,
        );
        assert!(state.voxel.enabled);
        assert_eq!(state.voxel.tool, VoxelEditTool::WallLine);

        execute_palette_action(&mut state, &PaletteAction::SelectObjectsTool, center);
        assert_eq!(state.voxel.tool, VoxelEditTool::Select);

        let _ = state.take_commands();
        execute_palette_action(&mut state, &PaletteAction::SpawnSchematicStagingPad, center);
        let cmds = state.take_commands();
        assert!(
            cmds.iter()
                .any(|c| matches!(c, StudioCommand::SpawnSchematicStagingArea { .. }))
        );

        execute_palette_action(&mut state, &PaletteAction::SetBlenderView(7), center);
        assert_eq!(
            state.active_viewport().camera_binding,
            ViewportCameraBinding::OrthoTop
        );
        execute_palette_action(&mut state, &PaletteAction::SetBlenderView(5), center);
        assert_eq!(
            state.active_viewport().camera_binding,
            ViewportCameraBinding::EditorPerspective
        );
    }
}
