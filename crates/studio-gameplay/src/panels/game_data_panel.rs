//! Data-driven RPG authoring panel ([`game_data_panel`]) with 8 sub-tabs, list+detail editors,
//! Add/Delete/Duplicate controls, Starter Fantasy loader, and live cross-reference validation.

use crate::rpg::items::{
    ItemDef, ItemStack, ItemUse, LootEntry, LootTable, ShopDef, ShopOffer,
};
use crate::rpg::npc_fsm::FsmConfig;
use crate::rpg::prefab::{PrefabDef, PrefabVisual, SpawnerDef};
use crate::rpg::quests::{ObjectiveDef, ObjectiveKind, QuestDef, QuestStage, Reward};
use crate::rpg::session::RpgProject;
use crate::rpg::stats::{StatDef, StatDelta, StatHud, StatModifier, StatusEffectDef};
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Ui};
use studio_ui_kit::{
    ACCENT_GREEN, ACCENT_GREEN_BRIGHT, ACCENT_GREEN_SOLID_BG, AMBER, AMBER_FILL, BG_ELEVATED,
    BG_SURFACE, BG_VOID, BORDER_SUBTLE, ButtonRole, CHIP_RADIUS_U8, DANGER_RED, PillTone,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY, card_frame, collapsible_section, empty_state_card,
    icon_button, paint_close_x, property_row, property_slider, status_pill, styled_button,
};

/// Active sub-tab inside [`game_data_panel`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GameDataSubTab {
    #[default]
    Stats,
    StatusFx,
    Items,
    Loot,
    Shops,
    Quests,
    Prefabs,
    Spawners,
}

impl GameDataSubTab {
    pub const ALL: [Self; 8] = [
        Self::Stats,
        Self::StatusFx,
        Self::Items,
        Self::Loot,
        Self::Shops,
        Self::Quests,
        Self::Prefabs,
        Self::Spawners,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Stats => "Stats",
            Self::StatusFx => "Status FX",
            Self::Items => "Items",
            Self::Loot => "Loot",
            Self::Shops => "Shops",
            Self::Quests => "Quests",
            Self::Prefabs => "Prefabs",
            Self::Spawners => "Spawners",
        }
    }

    fn singular_label(self) -> &'static str {
        match self {
            Self::Stats => "Stat",
            Self::StatusFx => "Status Effect",
            Self::Items => "Item",
            Self::Loot => "Loot Table",
            Self::Shops => "Shop",
            Self::Quests => "Quest",
            Self::Prefabs => "Prefab",
            Self::Spawners => "Spawner",
        }
    }
}

/// Persistent UI selection and preview state for [`game_data_panel`].
#[derive(Clone, Debug)]
pub struct GameDataPanelState {
    pub sub_tab: GameDataSubTab,
    pub selected: Option<usize>,
    pub show_validation_details: bool,
    pub loot_preview_seed: u64,
    pub last_loot_preview: Vec<ItemStack>,
    pub new_prefab_stat_key: String,
    pub new_prefab_stat_val: f64,
    pub new_prereq_text: String,
}

impl Default for GameDataPanelState {
    fn default() -> Self {
        Self {
            sub_tab: GameDataSubTab::Stats,
            selected: Some(0),
            show_validation_details: false,
            loot_preview_seed: 42,
            last_loot_preview: Vec::new(),
            new_prefab_stat_key: "hp".to_string(),
            new_prefab_stat_val: 30.0,
            new_prereq_text: String::new(),
        }
    }
}

/// Editor action requested by creator buttons inside [`game_data_panel`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameDataAction {
    SpawnPrefabAtCursor(String),
    TestQuest(String),
    PlaceSpawnerAtCursor(String),
    OpenShopPreview(String),
}

/// Renders the RPG Game Data authoring panel with 8 sub-tabs, list+detail editing,
/// Starter Fantasy loader, and live validation badges.
///
/// Returns `(Option<GameDataAction>, bool /* changed */)`.
pub fn game_data_panel(
    ui: &mut Ui,
    project: &mut RpgProject,
    panel_state: &mut GameDataPanelState,
) -> (Option<GameDataAction>, bool) {
    let mut action: Option<GameDataAction> = None;
    let mut changed = false;

    let issues = project.validate();

    // ── Header + Live Validation Pill ──
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("RPG Game Data")
                .strong()
                .size(12.5)
                .color(TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if issues.is_empty() {
                status_pill(ui, "Valid", PillTone::Success);
            } else {
                let btn = egui::Button::new(
                    RichText::new(format!("! {} issues", issues.len()))
                        .size(10.5)
                        .strong()
                        .color(AMBER),
                )
                .fill(AMBER_FILL)
                .stroke(Stroke::new(1.0, AMBER))
                .corner_radius(CornerRadius::same(CHIP_RADIUS_U8));
                if ui.add(btn).on_hover_text(issues.join("\n")).clicked() {
                    panel_state.show_validation_details = !panel_state.show_validation_details;
                }
            }
        });
    });

    if panel_state.show_validation_details && !issues.is_empty() {
        ui.add_space(4.0);
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Validation Issues")
                    .small()
                    .strong()
                    .color(AMBER),
            );
            for err in &issues {
                ui.label(RichText::new(format!("- {err}")).small().color(DANGER_RED));
            }
        });
    }

    ui.add_space(4.0);

    // ── Compact Studio-Styled Sub-Tab Switcher ──
    egui::Frame::NONE
        .fill(BG_VOID)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(CHIP_RADIUS_U8))
        .inner_margin(Margin::same(4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            ui.spacing_mut().button_padding = egui::vec2(6.0, 2.0);
            ui.horizontal_wrapped(|ui| {
                for tab in GameDataSubTab::ALL {
                    let count = tab_item_count(project, tab);
                    let active = panel_state.sub_tab == tab;
                    let (fill, stroke, fg) = if active {
                        (
                            ACCENT_GREEN_SOLID_BG,
                            Stroke::new(1.0, ACCENT_GREEN),
                            Color32::WHITE,
                        )
                    } else {
                        (BG_SURFACE, Stroke::new(1.0, BORDER_SUBTLE), TEXT_SECONDARY)
                    };
                    let mut text = RichText::new(format!("{} ({count})", tab.label()))
                        .size(11.0)
                        .color(fg);
                    if active {
                        text = text.strong();
                    }
                    let chip = egui::Button::new(text)
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(CHIP_RADIUS_U8));
                    if ui.add(chip).clicked() {
                        panel_state.sub_tab = tab;
                        panel_state.selected = if count > 0 { Some(0) } else { None };
                        panel_state.last_loot_preview.clear();
                    }
                }
            });
        });

    ui.add_space(5.0);

    // ── List Controls (+ Add / Duplicate / Delete / Starter RPG) ──
    clamp_selection(project, panel_state);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        if styled_button(ui, "+ Add", ButtonRole::Primary).clicked() {
            add_default_entry(project, panel_state);
            changed = true;
        }
        let has_sel = panel_state.selected.is_some();
        if ui
            .add_enabled_ui(has_sel, |ui| {
                styled_button(ui, "Duplicate", ButtonRole::Secondary)
            })
            .inner
            .clicked()
        {
            duplicate_selected_entry(project, panel_state);
            changed = true;
        }
        if ui
            .add_enabled_ui(has_sel, |ui| {
                styled_button(ui, "Delete", ButtonRole::Danger)
            })
            .inner
            .clicked()
        {
            delete_selected_entry(project, panel_state);
            changed = true;
        }
        if styled_button(ui, "Starter RPG", ButtonRole::Ghost)
            .on_hover_text("Load the built-in Emerald Vale fantasy RPG dataset")
            .clicked()
        {
            *project = RpgProject::starter_fantasy();
            panel_state.selected = Some(0);
            panel_state.last_loot_preview.clear();
            changed = true;
        }
    });

    clamp_selection(project, panel_state);
    ui.add_space(4.0);

    // ── Master List (or Empty State Card) ──
    let list_labels = tab_list_labels(project, panel_state.sub_tab);
    if list_labels.is_empty() {
        let cta = format!("+ New {}", panel_state.sub_tab.singular_label());
        if empty_state_card(
            ui,
            &format!("No {} Yet", panel_state.sub_tab.label()),
            "Create a new entry below or load the Starter RPG dataset above.",
            Some(&cta),
        ) {
            add_default_entry(project, panel_state);
            changed = true;
        }
    } else {
        egui::ScrollArea::vertical()
            .id_salt(("game_data_list", panel_state.sub_tab))
            .max_height(132.0)
            .show(ui, |ui| {
                let row_w = ui.available_width();
                for (idx, (id, display)) in list_labels.iter().enumerate() {
                    let is_sel = panel_state.selected == Some(idx);
                    let has_issue = id.trim().is_empty()
                        || issues.iter().any(|e| e.contains(&format!("'{id}'")));
                    let row_text = if display.is_empty() || display == id {
                        id.clone()
                    } else {
                        format!("{display} [{id}]")
                    };
                    ui.horizontal(|ui| {
                        ui.set_max_width(row_w);
                        if has_issue {
                            ui.label(RichText::new("!").strong().color(AMBER));
                        }
                        let resp = ui.add(
                            egui::Button::selectable(
                                is_sel,
                                RichText::new(&row_text).size(11.5).color(if is_sel {
                                    Color32::WHITE
                                } else {
                                    TEXT_PRIMARY
                                }),
                            )
                            .truncate(),
                        );
                        if resp.on_hover_text(&row_text).clicked() {
                            panel_state.selected = Some(idx);
                            panel_state.last_loot_preview.clear();
                        }
                    });
                }
            });
    }

    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);

    // ── Detail Editor ──
    egui::ScrollArea::vertical()
        .id_salt(("game_data_detail", panel_state.sub_tab))
        .show(ui, |ui| match panel_state.sub_tab {
            GameDataSubTab::Stats => {
                if let Some(idx) = panel_state.selected
                    && let Some(stat) = project.stats.get_mut(idx)
                {
                    changed |= edit_stat_detail(ui, stat, idx);
                }
                ui.add_space(6.0);
                collapsible_section(
                    ui,
                    "rpg_level_curve_section",
                    "Level Curve & Inventory",
                    None,
                    false,
                    |ui| {
                        property_row(ui, "XP Stat ID", None, |ui, w| {
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(&mut project.level_curve.xp_stat)
                                        .desired_width(w),
                                )
                                .changed();
                        });
                        property_row(ui, "Level Stat ID", None, |ui, w| {
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(&mut project.level_curve.level_stat)
                                        .desired_width(w),
                                )
                                .changed();
                        });
                        property_row(ui, "Base XP (Lv2)", None, |ui, _| {
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut project.level_curve.base)
                                        .speed(5.0)
                                        .range(1.0..=1_000_000.0),
                                )
                                .changed();
                        });
                        property_row(ui, "Growth Factor", None, |ui, _| {
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut project.level_curve.growth)
                                        .speed(0.05)
                                        .range(1.0..=5.0),
                                )
                                .changed();
                        });
                        property_row(ui, "Inventory Slots", None, |ui, _| {
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut project.player_inventory_capacity)
                                        .range(1..=108),
                                )
                                .changed();
                        });
                    },
                );
            }
            GameDataSubTab::StatusFx => {
                if let Some(idx) = panel_state.selected
                    && let Some(fx) = project.status_effects.get_mut(idx)
                {
                    changed |= edit_status_fx_detail(ui, fx, idx);
                }
            }
            GameDataSubTab::Items => {
                if let Some(idx) = panel_state.selected
                    && let Some(item) = project.items.get_mut(idx)
                {
                    changed |= edit_item_detail(ui, item, idx);
                }
            }
            GameDataSubTab::Loot => {
                if let Some(idx) = panel_state.selected
                    && let Some(table) = project.loot_tables.get_mut(idx)
                {
                    changed |= edit_loot_detail(ui, table, panel_state, idx);
                }
            }
            GameDataSubTab::Shops => {
                if let Some(idx) = panel_state.selected
                    && let Some(shop) = project.shops.get_mut(idx)
                {
                    let (act, ch) = edit_shop_detail(ui, shop, idx);
                    if act.is_some() {
                        action = act;
                    }
                    changed |= ch;
                }
            }
            GameDataSubTab::Quests => {
                if let Some(idx) = panel_state.selected
                    && let Some(quest) = project.quests.get_mut(idx)
                {
                    let (act, ch) = edit_quest_detail(ui, quest, panel_state, idx);
                    if act.is_some() {
                        action = act;
                    }
                    changed |= ch;
                }
            }
            GameDataSubTab::Prefabs => {
                if let Some(idx) = panel_state.selected
                    && let Some(prefab) = project.prefabs.get_mut(idx)
                {
                    let (act, ch) = edit_prefab_detail(ui, prefab, panel_state, idx);
                    if act.is_some() {
                        action = act;
                    }
                    changed |= ch;
                }
            }
            GameDataSubTab::Spawners => {
                if let Some(idx) = panel_state.selected
                    && let Some(spawner) = project.spawners.get_mut(idx)
                {
                    let (act, ch) = edit_spawner_detail(ui, spawner, idx);
                    if act.is_some() {
                        action = act;
                    }
                    changed |= ch;
                }
            }
        });

    (action, changed)
}

fn tab_item_count(project: &RpgProject, tab: GameDataSubTab) -> usize {
    match tab {
        GameDataSubTab::Stats => project.stats.len(),
        GameDataSubTab::StatusFx => project.status_effects.len(),
        GameDataSubTab::Items => project.items.len(),
        GameDataSubTab::Loot => project.loot_tables.len(),
        GameDataSubTab::Shops => project.shops.len(),
        GameDataSubTab::Quests => project.quests.len(),
        GameDataSubTab::Prefabs => project.prefabs.len(),
        GameDataSubTab::Spawners => project.spawners.len(),
    }
}

fn tab_list_labels(project: &RpgProject, tab: GameDataSubTab) -> Vec<(String, String)> {
    match tab {
        GameDataSubTab::Stats => project
            .stats
            .iter()
            .map(|s| (s.id.clone(), s.display_name.clone()))
            .collect(),
        GameDataSubTab::StatusFx => project
            .status_effects
            .iter()
            .map(|e| (e.id.clone(), e.display_name.clone()))
            .collect(),
        GameDataSubTab::Items => project
            .items
            .iter()
            .map(|i| (i.id.clone(), i.display_name.clone()))
            .collect(),
        GameDataSubTab::Loot => project
            .loot_tables
            .iter()
            .map(|l| (l.id.clone(), format!("{} ({} rolls)", l.id, l.rolls)))
            .collect(),
        GameDataSubTab::Shops => project
            .shops
            .iter()
            .map(|s| (s.id.clone(), s.display_name.clone()))
            .collect(),
        GameDataSubTab::Quests => project
            .quests
            .iter()
            .map(|q| (q.id.clone(), q.title.clone()))
            .collect(),
        GameDataSubTab::Prefabs => project
            .prefabs
            .iter()
            .map(|p| (p.id.clone(), p.display_name.clone()))
            .collect(),
        GameDataSubTab::Spawners => project
            .spawners
            .iter()
            .map(|s| (s.id.clone(), format!("{} x{}", s.prefab, s.count)))
            .collect(),
    }
}

fn clamp_selection(project: &RpgProject, state: &mut GameDataPanelState) {
    let count = tab_item_count(project, state.sub_tab);
    if count == 0 {
        state.selected = None;
    } else if let Some(idx) = state.selected {
        if idx >= count {
            state.selected = Some(count - 1);
        }
    } else {
        state.selected = Some(0);
    }
}

fn add_default_entry(project: &mut RpgProject, state: &mut GameDataPanelState) {
    match state.sub_tab {
        GameDataSubTab::Stats => {
            let n = project.stats.len() + 1;
            project.stats.push(StatDef {
                id: format!("stat_{n}"),
                display_name: format!("Stat {n}"),
                ..StatDef::default()
            });
            state.selected = Some(project.stats.len() - 1);
        }
        GameDataSubTab::StatusFx => {
            let n = project.status_effects.len() + 1;
            project.status_effects.push(StatusEffectDef {
                id: format!("effect_{n}"),
                display_name: format!("Status Effect {n}"),
                ..StatusEffectDef::default()
            });
            state.selected = Some(project.status_effects.len() - 1);
        }
        GameDataSubTab::Items => {
            let n = project.items.len() + 1;
            project.items.push(ItemDef {
                id: format!("item_{n}"),
                display_name: format!("Item {n}"),
                ..ItemDef::default()
            });
            state.selected = Some(project.items.len() - 1);
        }
        GameDataSubTab::Loot => {
            let n = project.loot_tables.len() + 1;
            let first_item = project
                .items
                .first()
                .map(|i| i.id.clone())
                .unwrap_or_default();
            let entries = if first_item.is_empty() {
                Vec::new()
            } else {
                vec![LootEntry {
                    item: first_item,
                    ..LootEntry::default()
                }]
            };
            project.loot_tables.push(LootTable {
                id: format!("loot_table_{n}"),
                rolls: 1,
                entries,
            });
            state.selected = Some(project.loot_tables.len() - 1);
        }
        GameDataSubTab::Shops => {
            let n = project.shops.len() + 1;
            let currency = project
                .stat("gold")
                .map(|s| s.id.clone())
                .or_else(|| project.stats.first().map(|s| s.id.clone()))
                .unwrap_or_else(|| "gold".to_string());
            project.shops.push(ShopDef {
                id: format!("shop_{n}"),
                display_name: format!("Shop {n}"),
                currency_stat: currency,
                offers: Vec::new(),
            });
            state.selected = Some(project.shops.len() - 1);
        }
        GameDataSubTab::Quests => {
            let n = project.quests.len() + 1;
            project.quests.push(QuestDef {
                id: format!("quest_{n}"),
                title: format!("Quest {n}"),
                description: "Describe the adventure objective.".to_string(),
                stages: vec![QuestStage {
                    id: "stage_1".to_string(),
                    text: "Complete objective".to_string(),
                    objectives: vec![ObjectiveDef {
                        id: "obj_1".to_string(),
                        text: "Do something heroic".to_string(),
                        kind: ObjectiveKind::Event {
                            name: "custom.done".to_string(),
                            count: 1,
                        },
                        optional: false,
                    }],
                }],
                ..QuestDef::default()
            });
            state.selected = Some(project.quests.len() - 1);
        }
        GameDataSubTab::Prefabs => {
            let n = project.prefabs.len() + 1;
            project.prefabs.push(PrefabDef {
                id: format!("prefab_{n}"),
                display_name: format!("Prefab {n}"),
                ..PrefabDef::default()
            });
            state.selected = Some(project.prefabs.len() - 1);
        }
        GameDataSubTab::Spawners => {
            let n = project.spawners.len() + 1;
            let prefab = project
                .prefabs
                .first()
                .map(|p| p.id.clone())
                .unwrap_or_default();
            project.spawners.push(SpawnerDef {
                id: format!("spawner_{n}"),
                prefab,
                ..SpawnerDef::default()
            });
            state.selected = Some(project.spawners.len() - 1);
        }
    }
}

fn duplicate_selected_entry(project: &mut RpgProject, state: &mut GameDataPanelState) {
    let Some(idx) = state.selected else {
        return;
    };
    match state.sub_tab {
        GameDataSubTab::Stats => {
            if let Some(mut item) = project.stats.get(idx).cloned() {
                item.id = format!("{}_copy", item.id);
                project.stats.push(item);
                state.selected = Some(project.stats.len() - 1);
            }
        }
        GameDataSubTab::StatusFx => {
            if let Some(mut item) = project.status_effects.get(idx).cloned() {
                item.id = format!("{}_copy", item.id);
                project.status_effects.push(item);
                state.selected = Some(project.status_effects.len() - 1);
            }
        }
        GameDataSubTab::Items => {
            if let Some(mut item) = project.items.get(idx).cloned() {
                item.id = format!("{}_copy", item.id);
                project.items.push(item);
                state.selected = Some(project.items.len() - 1);
            }
        }
        GameDataSubTab::Loot => {
            if let Some(mut item) = project.loot_tables.get(idx).cloned() {
                item.id = format!("{}_copy", item.id);
                project.loot_tables.push(item);
                state.selected = Some(project.loot_tables.len() - 1);
            }
        }
        GameDataSubTab::Shops => {
            if let Some(mut item) = project.shops.get(idx).cloned() {
                item.id = format!("{}_copy", item.id);
                project.shops.push(item);
                state.selected = Some(project.shops.len() - 1);
            }
        }
        GameDataSubTab::Quests => {
            if let Some(mut item) = project.quests.get(idx).cloned() {
                item.id = format!("{}_copy", item.id);
                project.quests.push(item);
                state.selected = Some(project.quests.len() - 1);
            }
        }
        GameDataSubTab::Prefabs => {
            if let Some(mut item) = project.prefabs.get(idx).cloned() {
                item.id = format!("{}_copy", item.id);
                project.prefabs.push(item);
                state.selected = Some(project.prefabs.len() - 1);
            }
        }
        GameDataSubTab::Spawners => {
            if let Some(mut item) = project.spawners.get(idx).cloned() {
                item.id = format!("{}_copy", item.id);
                project.spawners.push(item);
                state.selected = Some(project.spawners.len() - 1);
            }
        }
    }
}

fn delete_selected_entry(project: &mut RpgProject, state: &mut GameDataPanelState) {
    let Some(idx) = state.selected else {
        return;
    };
    match state.sub_tab {
        GameDataSubTab::Stats if idx < project.stats.len() => {
            project.stats.remove(idx);
        }
        GameDataSubTab::StatusFx if idx < project.status_effects.len() => {
            project.status_effects.remove(idx);
        }
        GameDataSubTab::Items if idx < project.items.len() => {
            project.items.remove(idx);
        }
        GameDataSubTab::Loot if idx < project.loot_tables.len() => {
            project.loot_tables.remove(idx);
        }
        GameDataSubTab::Shops if idx < project.shops.len() => {
            project.shops.remove(idx);
        }
        GameDataSubTab::Quests if idx < project.quests.len() => {
            project.quests.remove(idx);
        }
        GameDataSubTab::Prefabs if idx < project.prefabs.len() => {
            project.prefabs.remove(idx);
        }
        GameDataSubTab::Spawners if idx < project.spawners.len() => {
            project.spawners.remove(idx);
        }
        _ => {}
    }
    clamp_selection(project, state);
}

fn edit_stat_detail(ui: &mut Ui, stat: &mut StatDef, idx: usize) -> bool {
    let mut changed = false;
    property_row(ui, "ID", None, |ui, w| {
        changed |= ui
            .add(egui::TextEdit::singleline(&mut stat.id).desired_width(w))
            .changed();
    });
    property_row(ui, "Display Name", None, |ui, w| {
        changed |= ui
            .add(egui::TextEdit::singleline(&mut stat.display_name).desired_width(w))
            .changed();
    });
    property_row(ui, "Min / Max", None, |ui, _| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            changed |= ui
                .add(egui::DragValue::new(&mut stat.min).speed(1.0))
                .changed();
            ui.label(RichText::new("..").color(TEXT_MUTED));
            changed |= ui
                .add(egui::DragValue::new(&mut stat.max).speed(1.0))
                .changed();
        });
    });
    property_row(ui, "Default", None, |ui, _| {
        changed |= ui
            .add(egui::DragValue::new(&mut stat.default).speed(1.0))
            .changed();
    });
    property_row(ui, "Regen / sec", None, |ui, _| {
        changed |= ui
            .add(egui::DragValue::new(&mut stat.regen_per_s).speed(0.1))
            .changed();
    });
    property_row(ui, "HUD Mode", None, |ui, w| {
        egui::ComboBox::from_id_salt(("rpg_stat_hud_combo", idx))
            .selected_text(stat.hud.label())
            .width(w)
            .truncate()
            .show_ui(ui, |ui| {
                for mode in StatHud::ALL {
                    changed |= ui
                        .selectable_value(&mut stat.hud, mode, mode.label())
                        .changed();
                }
            });
    });
    property_row(ui, "Color", None, |ui, _| {
        changed |= ui.color_edit_button_srgb(&mut stat.color_rgb).changed();
    });
    changed
}

fn edit_status_fx_detail(ui: &mut Ui, fx: &mut StatusEffectDef, idx: usize) -> bool {
    let mut changed = false;
    property_row(ui, "ID", None, |ui, w| {
        changed |= ui
            .add(egui::TextEdit::singleline(&mut fx.id).desired_width(w))
            .changed();
    });
    property_row(ui, "Display Name", None, |ui, w| {
        changed |= ui
            .add(egui::TextEdit::singleline(&mut fx.display_name).desired_width(w))
            .changed();
    });
    property_row(ui, "Duration (s)", None, |ui, _| {
        changed |= ui
            .add(
                egui::DragValue::new(&mut fx.duration_s)
                    .speed(0.25)
                    .range(0.0..=3600.0)
                    .suffix(" s"),
            )
            .changed();
    });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Stat Modifiers")
                .strong()
                .size(12.0)
                .color(TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if styled_button(ui, "+ Add", ButtonRole::Secondary).clicked() {
                fx.modifiers.push(StatModifier {
                    stat: "hp".to_string(),
                    flat_max: 10.0,
                    mult_max: 0.0,
                    regen_bonus: 0.0,
                });
                changed = true;
            }
        });
    });
    ui.add_space(2.0);
    let mut del_mod = None;
    for (m_idx, m) in fx.modifiers.iter_mut().enumerate() {
        ui.push_id(("rpg_fx_mod_card", idx, m_idx), |ui| {
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                // Row 1: Target Stat ID + right-aligned compact × icon_button
                ui.horizontal(|ui| {
                    let stat_w = (ui.available_width() - 26.0).max(52.0);
                    changed |= ui
                        .add(
                            egui::TextEdit::singleline(&mut m.stat)
                                .hint_text("stat_id")
                                .desired_width(stat_w),
                        )
                        .changed();
                    if icon_button(ui, 20.0, false, true, "Delete modifier", paint_close_x)
                        .clicked()
                    {
                        del_mod = Some(m_idx);
                    }
                });
                ui.add_space(3.0);
                // Row 2: Flat / Mult / Regen fields comfortably spaced
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.label(RichText::new("Flat").small().color(TEXT_SECONDARY));
                    changed |= ui
                        .add(egui::DragValue::new(&mut m.flat_max).speed(1.0))
                        .changed();
                    ui.label(RichText::new("Mult").small().color(TEXT_SECONDARY));
                    changed |= ui
                        .add(egui::DragValue::new(&mut m.mult_max).speed(0.05))
                        .changed();
                    ui.label(RichText::new("Regen").small().color(TEXT_SECONDARY));
                    changed |= ui
                        .add(egui::DragValue::new(&mut m.regen_bonus).speed(0.2))
                        .changed();
                });
            });
            ui.add_space(3.0);
        });
    }
    if let Some(i) = del_mod {
        fx.modifiers.remove(i);
        changed = true;
    }

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Per-Second Ticks")
                .strong()
                .size(12.0)
                .color(TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if styled_button(ui, "+ Add", ButtonRole::Secondary).clicked() {
                fx.tick.push(StatDelta {
                    stat: "hp".to_string(),
                    per_s: -2.0,
                });
                changed = true;
            }
        });
    });
    ui.add_space(2.0);
    let mut del_tick = None;
    for (t_idx, t) in fx.tick.iter_mut().enumerate() {
        ui.push_id(("rpg_fx_tick_card", idx, t_idx), |ui| {
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let stat_w = (ui.available_width() - 26.0).max(52.0);
                    changed |= ui
                        .add(
                            egui::TextEdit::singleline(&mut t.stat)
                                .hint_text("stat_id")
                                .desired_width(stat_w),
                        )
                        .changed();
                    if icon_button(ui, 20.0, false, true, "Delete tick", paint_close_x).clicked() {
                        del_tick = Some(t_idx);
                    }
                });
                ui.add_space(3.0);
                property_row(ui, "Delta / sec", None, |ui, _| {
                    changed |= ui
                        .add(egui::DragValue::new(&mut t.per_s).speed(0.25).suffix(" /s"))
                        .changed();
                });
            });
            ui.add_space(3.0);
        });
    }
    if let Some(i) = del_tick {
        fx.tick.remove(i);
        changed = true;
    }

    changed
}

fn edit_item_detail(ui: &mut Ui, item: &mut ItemDef, idx: usize) -> bool {
    let mut changed = false;
    property_row(ui, "ID", None, |ui, w| {
        changed |= ui
            .add(egui::TextEdit::singleline(&mut item.id).desired_width(w))
            .changed();
    });
    property_row(ui, "Display Name", None, |ui, w| {
        changed |= ui
            .add(egui::TextEdit::singleline(&mut item.display_name).desired_width(w))
            .changed();
    });
    property_row(ui, "MC Icon ID", None, |ui, w| {
        changed |= ui
            .add(egui::TextEdit::singleline(&mut item.icon_mc_item).desired_width(w))
            .changed();
    });
    property_row(ui, "Stackable", None, |ui, _| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            changed |= ui.checkbox(&mut item.stackable, "").changed();
            if item.stackable {
                ui.label(RichText::new("Max").small().color(TEXT_SECONDARY));
                changed |= ui
                    .add(egui::DragValue::new(&mut item.max_stack).range(1..=999))
                    .changed();
            }
        });
    });
    property_row(ui, "Value", None, |ui, _| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            changed |= ui
                .add(egui::DragValue::new(&mut item.value).speed(1))
                .changed();
            changed |= ui.checkbox(&mut item.consumable, "Consumable").changed();
        });
    });
    property_row(ui, "On Use", None, |ui, w| {
        egui::ComboBox::from_id_salt(("rpg_item_use_combo", idx))
            .selected_text(item.on_use.kind_label())
            .width(w)
            .truncate()
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(matches!(item.on_use, ItemUse::None), "None")
                    .clicked()
                {
                    item.on_use = ItemUse::None;
                    changed = true;
                }
                if ui
                    .selectable_label(
                        matches!(item.on_use, ItemUse::ModifyStat { .. }),
                        "Modify Stat",
                    )
                    .clicked()
                {
                    item.on_use = ItemUse::ModifyStat {
                        stat: "hp".to_string(),
                        delta: 20.0,
                    };
                    changed = true;
                }
                if ui
                    .selectable_label(
                        matches!(item.on_use, ItemUse::ApplyEffect(_)),
                        "Apply Status Effect",
                    )
                    .clicked()
                {
                    item.on_use = ItemUse::ApplyEffect("regeneration".to_string());
                    changed = true;
                }
                if ui
                    .selectable_label(matches!(item.on_use, ItemUse::EmitEvent(_)), "Emit Event")
                    .clicked()
                {
                    item.on_use = ItemUse::EmitEvent("item.custom_use".to_string());
                    changed = true;
                }
                if ui
                    .selectable_label(matches!(item.on_use, ItemUse::RunRhai(_)), "Run Rhai")
                    .clicked()
                {
                    item.on_use = ItemUse::RunRhai("on_item_special".to_string());
                    changed = true;
                }
            });
    });

    match &mut item.on_use {
        ItemUse::None => {}
        ItemUse::ModifyStat { stat, delta } => {
            property_row(ui, "Stat & Delta", None, |ui, w| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let sw = (w - 50.0).max(44.0);
                    changed |= ui
                        .add(egui::TextEdit::singleline(stat).desired_width(sw))
                        .changed();
                    changed |= ui.add(egui::DragValue::new(delta).speed(1.0)).changed();
                });
            });
        }
        ItemUse::ApplyEffect(fx) => {
            property_row(ui, "Effect ID", None, |ui, w| {
                changed |= ui
                    .add(egui::TextEdit::singleline(fx).desired_width(w))
                    .changed();
            });
        }
        ItemUse::EmitEvent(ev) => {
            property_row(ui, "Event Name", None, |ui, w| {
                changed |= ui
                    .add(egui::TextEdit::singleline(ev).desired_width(w))
                    .changed();
            });
        }
        ItemUse::RunRhai(hook) => {
            property_row(ui, "Rhai Hook", None, |ui, w| {
                changed |= ui
                    .add(egui::TextEdit::singleline(hook).desired_width(w))
                    .changed();
            });
        }
    }

    property_row(ui, "Tags (comma)", None, |ui, w| {
        let mut joined = item.tags.join(", ");
        if ui
            .add(egui::TextEdit::singleline(&mut joined).desired_width(w))
            .changed()
        {
            item.tags = joined
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            changed = true;
        }
    });
    changed
}

fn edit_loot_detail(
    ui: &mut Ui,
    table: &mut LootTable,
    state: &mut GameDataPanelState,
    idx: usize,
) -> bool {
    let mut changed = false;
    property_row(ui, "ID", None, |ui, w| {
        changed |= ui
            .add(egui::TextEdit::singleline(&mut table.id).desired_width(w))
            .changed();
    });
    property_row(ui, "Rolls", None, |ui, _| {
        changed |= ui
            .add(egui::DragValue::new(&mut table.rolls).range(0..=50))
            .changed();
    });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Entries")
                .strong()
                .size(12.0)
                .color(TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if styled_button(ui, "+ Add Entry", ButtonRole::Secondary).clicked() {
                table.entries.push(LootEntry::default());
                changed = true;
            }
        });
    });
    ui.add_space(2.0);
    let mut del_entry = None;
    for (e_idx, entry) in table.entries.iter_mut().enumerate() {
        ui.push_id(("rpg_loot_entry_card", idx, e_idx), |ui| {
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                // Row 1: Item ID + right-aligned compact × icon_button
                ui.horizontal(|ui| {
                    let item_w = (ui.available_width() - 26.0).max(52.0);
                    changed |= ui
                        .add(
                            egui::TextEdit::singleline(&mut entry.item)
                                .hint_text("item_id")
                                .desired_width(item_w),
                        )
                        .changed();
                    if icon_button(ui, 20.0, false, true, "Delete entry", paint_close_x).clicked() {
                        del_entry = Some(e_idx);
                    }
                });
                ui.add_space(3.0);
                // Row 2: Weight + Min..Max count comfortably spaced
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.label(RichText::new("Weight").small().color(TEXT_SECONDARY));
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut entry.weight)
                                .speed(0.2)
                                .range(0.0..=1000.0),
                        )
                        .changed();
                    ui.label(RichText::new("Qty").small().color(TEXT_SECONDARY));
                    changed |= ui
                        .add(egui::DragValue::new(&mut entry.min).range(0..=999))
                        .changed();
                    ui.label(RichText::new("..").small().color(TEXT_MUTED));
                    changed |= ui
                        .add(egui::DragValue::new(&mut entry.max).range(0..=999))
                        .changed();
                });
            });
            ui.add_space(3.0);
        });
    }
    if let Some(i) = del_entry {
        table.entries.remove(i);
        changed = true;
    }

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Seed").small().color(TEXT_SECONDARY));
        ui.add(egui::DragValue::new(&mut state.loot_preview_seed));
        if styled_button(ui, "Test Roll", ButtonRole::Secondary).clicked() {
            state.last_loot_preview = table.roll(state.loot_preview_seed);
        }
    });
    if !state.last_loot_preview.is_empty() {
        let summary: Vec<String> = state
            .last_loot_preview
            .iter()
            .map(|s| format!("{} x{}", s.item, s.count))
            .collect();
        ui.label(
            RichText::new(format!("Result: {}", summary.join(", ")))
                .small()
                .color(ACCENT_GREEN_BRIGHT),
        );
    }

    changed
}

fn edit_shop_detail(
    ui: &mut Ui,
    shop: &mut ShopDef,
    idx: usize,
) -> (Option<GameDataAction>, bool) {
    let mut action = None;
    let mut changed = false;

    ui.horizontal(|ui| {
        if styled_button(ui, "Open Shop Preview", ButtonRole::Primary).clicked() {
            action = Some(GameDataAction::OpenShopPreview(shop.id.clone()));
        }
    });
    ui.add_space(4.0);

    property_row(ui, "ID", None, |ui, w| {
        changed |= ui
            .add(egui::TextEdit::singleline(&mut shop.id).desired_width(w))
            .changed();
    });
    property_row(ui, "Display Name", None, |ui, w| {
        changed |= ui
            .add(egui::TextEdit::singleline(&mut shop.display_name).desired_width(w))
            .changed();
    });
    property_row(ui, "Currency Stat", None, |ui, w| {
        changed |= ui
            .add(egui::TextEdit::singleline(&mut shop.currency_stat).desired_width(w))
            .changed();
    });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Offers")
                .strong()
                .size(12.0)
                .color(TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if styled_button(ui, "+ Add Offer", ButtonRole::Secondary).clicked() {
                shop.offers.push(ShopOffer::default());
                changed = true;
            }
        });
    });
    ui.add_space(2.0);
    let mut del_offer = None;
    for (o_idx, offer) in shop.offers.iter_mut().enumerate() {
        ui.push_id(("rpg_shop_offer_card", idx, o_idx), |ui| {
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                // Row 1: Item ID + right-aligned compact × icon_button
                ui.horizontal(|ui| {
                    let item_w = (ui.available_width() - 26.0).max(52.0);
                    changed |= ui
                        .add(
                            egui::TextEdit::singleline(&mut offer.item)
                                .hint_text("item_id")
                                .desired_width(item_w),
                        )
                        .changed();
                    if icon_button(ui, 20.0, false, true, "Delete offer", paint_close_x).clicked() {
                        del_offer = Some(o_idx);
                    }
                });
                ui.add_space(3.0);
                // Row 2: Buy / Sell / Stock controls comfortably spaced
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.label(RichText::new("Buy").small().color(TEXT_SECONDARY));
                    changed |= ui.add(egui::DragValue::new(&mut offer.buy_price)).changed();
                    ui.label(RichText::new("Sell").small().color(TEXT_SECONDARY));
                    changed |= ui.add(egui::DragValue::new(&mut offer.sell_price)).changed();
                    let mut limited = offer.stock.is_some();
                    if ui.checkbox(&mut limited, "Limited").changed() {
                        offer.stock = if limited { Some(5) } else { None };
                        changed = true;
                    }
                    if let Some(stock) = &mut offer.stock {
                        changed |= ui.add(egui::DragValue::new(stock)).changed();
                    }
                });
            });
            ui.add_space(3.0);
        });
    }
    if let Some(i) = del_offer {
        shop.offers.remove(i);
        changed = true;
    }

    (action, changed)
}

fn edit_quest_detail(
    ui: &mut Ui,
    quest: &mut QuestDef,
    state: &mut GameDataPanelState,
    idx: usize,
) -> (Option<GameDataAction>, bool) {
    let mut action = None;
    let mut changed = false;

    ui.horizontal_wrapped(|ui| {
        if styled_button(ui, "Test Quest", ButtonRole::Primary).clicked() {
            action = Some(GameDataAction::TestQuest(quest.id.clone()));
        }
        changed |= ui.checkbox(&mut quest.auto_start, "Auto Start").changed();
    });
    ui.add_space(4.0);

    property_row(ui, "ID", None, |ui, w| {
        changed |= ui
            .add(egui::TextEdit::singleline(&mut quest.id).desired_width(w))
            .changed();
    });
    property_row(ui, "Title", None, |ui, w| {
        changed |= ui
            .add(egui::TextEdit::singleline(&mut quest.title).desired_width(w))
            .changed();
    });
    ui.add_space(2.0);
    ui.label(
        RichText::new("Description")
            .size(11.5)
            .color(TEXT_SECONDARY),
    );
    changed |= ui
        .add(
            egui::TextEdit::multiline(&mut quest.description)
                .desired_rows(2)
                .desired_width(ui.available_width()),
        )
        .changed();

    // Prerequisites (collapsible when empty)
    ui.add_space(6.0);
    let prereq_badge = format!("{}", quest.prerequisites.len());
    let prereq_tone = if quest.prerequisites.is_empty() {
        PillTone::Neutral
    } else {
        PillTone::Info
    };
    collapsible_section(
        ui,
        ("rpg_quest_prereqs", idx),
        "Prerequisites",
        Some((prereq_badge.as_str(), prereq_tone)),
        !quest.prerequisites.is_empty(),
        |ui| {
            ui.horizontal(|ui| {
                let input_w = (ui.available_width() - 56.0).max(52.0);
                ui.add(
                    egui::TextEdit::singleline(&mut state.new_prereq_text)
                        .desired_width(input_w)
                        .hint_text("quest_id"),
                );
                if styled_button(ui, "+ Add", ButtonRole::Secondary).clicked()
                    && !state.new_prereq_text.trim().is_empty()
                {
                    quest
                        .prerequisites
                        .push(state.new_prereq_text.trim().to_string());
                    state.new_prereq_text.clear();
                    changed = true;
                }
            });
            let mut del_pre = None;
            for (p_idx, pre) in quest.prerequisites.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let pre_w = (ui.available_width() - 26.0).max(52.0);
                    changed |= ui
                        .add(egui::TextEdit::singleline(pre).desired_width(pre_w))
                        .changed();
                    if icon_button(ui, 20.0, false, true, "Remove prerequisite", paint_close_x)
                        .clicked()
                    {
                        del_pre = Some(p_idx);
                    }
                });
            }
            if let Some(i) = del_pre {
                quest.prerequisites.remove(i);
                changed = true;
            }
        },
    );

    // Stages & Objectives (clean 2-row stacked cards — zero crushed text, zero orphan ×)
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Stages")
                .strong()
                .size(12.0)
                .color(TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if styled_button(ui, "+ Add Stage", ButtonRole::Secondary).clicked() {
                let n = quest.stages.len() + 1;
                quest.stages.push(QuestStage {
                    id: format!("stage_{n}"),
                    text: format!("Stage {n}"),
                    objectives: Vec::new(),
                });
                changed = true;
            }
        });
    });
    ui.add_space(3.0);

    let mut del_stage = None;
    for (s_idx, stage) in quest.stages.iter_mut().enumerate() {
        ui.push_id(("rpg_quest_stage_card", idx, s_idx), |ui| {
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                // Stage Row 1: Stage pill + stage_id + right-aligned compact ×
                ui.horizontal(|ui| {
                    status_pill(ui, &format!("Stage {}", s_idx + 1), PillTone::Info);
                    let id_w = (ui.available_width() - 26.0).max(52.0);
                    changed |= ui
                        .add(
                            egui::TextEdit::singleline(&mut stage.id)
                                .hint_text("stage_id")
                                .desired_width(id_w),
                        )
                        .changed();
                    if icon_button(ui, 20.0, false, true, "Delete stage", paint_close_x).clicked() {
                        del_stage = Some(s_idx);
                    }
                });
                ui.add_space(3.0);
                // Stage Row 2: Full-width Stage summary/title
                changed |= ui
                    .add(
                        egui::TextEdit::singleline(&mut stage.text)
                            .hint_text("Stage title / journal summary")
                            .desired_width(ui.available_width()),
                    )
                    .changed();

                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Objectives ({})", stage.objectives.len()))
                            .small()
                            .strong()
                            .color(TEXT_SECONDARY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if styled_button(ui, "+ Objective", ButtonRole::Ghost).clicked() {
                            let on = stage.objectives.len() + 1;
                            stage.objectives.push(ObjectiveDef {
                                id: format!("obj_{on}"),
                                text: format!("Objective {on}"),
                                kind: ObjectiveKind::Kill {
                                    entity_or_prefab: "zombie_grunt".to_string(),
                                    count: 1,
                                },
                                optional: false,
                            });
                            changed = true;
                        }
                    });
                });
                ui.add_space(2.0);

                let mut del_obj = None;
                for (o_idx, obj) in stage.objectives.iter_mut().enumerate() {
                    ui.push_id(("rpg_obj_card", idx, s_idx, o_idx), |ui| {
                        egui::Frame::new()
                            .fill(BG_ELEVATED)
                            .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(CHIP_RADIUS_U8))
                            .inner_margin(Margin::same(6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                // Objective Row 1: Primary text + right-aligned compact ×
                                ui.horizontal(|ui| {
                                    let text_w = (ui.available_width() - 26.0).max(52.0);
                                    changed |= ui
                                        .add(
                                            egui::TextEdit::singleline(&mut obj.text)
                                                .hint_text("Objective description")
                                                .desired_width(text_w),
                                        )
                                        .changed();
                                    if icon_button(
                                        ui,
                                        20.0,
                                        false,
                                        true,
                                        "Delete objective",
                                        paint_close_x,
                                    )
                                    .clicked()
                                    {
                                        del_obj = Some(o_idx);
                                    }
                                });
                                ui.add_space(3.0);

                                // Objective Row 2: Kind combo + Target + Count/Value
                                let row_w = ui.available_width();
                                let combo_w = (row_w * 0.34).clamp(64.0, 96.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    egui::ComboBox::from_id_salt((
                                        "rpg_obj_kind",
                                        idx,
                                        s_idx,
                                        o_idx,
                                    ))
                                    .selected_text(obj.kind.kind_label())
                                    .width(combo_w)
                                    .truncate()
                                    .show_ui(ui, |ui| {
                                        if ui
                                            .selectable_label(
                                                matches!(obj.kind, ObjectiveKind::Collect { .. }),
                                                "Collect",
                                            )
                                            .clicked()
                                        {
                                            obj.kind = ObjectiveKind::Collect {
                                                item: "ancient_relic".to_string(),
                                                count: 1,
                                            };
                                            changed = true;
                                        }
                                        if ui
                                            .selectable_label(
                                                matches!(obj.kind, ObjectiveKind::Kill { .. }),
                                                "Kill",
                                            )
                                            .clicked()
                                        {
                                            obj.kind = ObjectiveKind::Kill {
                                                entity_or_prefab: "zombie_grunt".to_string(),
                                                count: 3,
                                            };
                                            changed = true;
                                        }
                                        if ui
                                            .selectable_label(
                                                matches!(obj.kind, ObjectiveKind::TalkTo { .. }),
                                                "Talk To",
                                            )
                                            .clicked()
                                        {
                                            obj.kind = ObjectiveKind::TalkTo {
                                                npc: "villager_quest_giver".to_string(),
                                            };
                                            changed = true;
                                        }
                                        if ui
                                            .selectable_label(
                                                matches!(obj.kind, ObjectiveKind::Reach { .. }),
                                                "Reach Zone",
                                            )
                                            .clicked()
                                        {
                                            obj.kind = ObjectiveKind::Reach {
                                                zone: "crypt_entrance".to_string(),
                                            };
                                            changed = true;
                                        }
                                        if ui
                                            .selectable_label(
                                                matches!(obj.kind, ObjectiveKind::Event { .. }),
                                                "Event",
                                            )
                                            .clicked()
                                        {
                                            obj.kind = ObjectiveKind::Event {
                                                name: "custom.event".to_string(),
                                                count: 1,
                                            };
                                            changed = true;
                                        }
                                        if ui
                                            .selectable_label(
                                                matches!(
                                                    obj.kind,
                                                    ObjectiveKind::VarAtLeast { .. }
                                                ),
                                                "Var At Least",
                                            )
                                            .clicked()
                                        {
                                            obj.kind = ObjectiveKind::VarAtLeast {
                                                var: "score".to_string(),
                                                value: 10.0,
                                            };
                                            changed = true;
                                        }
                                    });

                                    match &mut obj.kind {
                                        ObjectiveKind::Collect { item, count } => {
                                            let tw = (ui.available_width() - 50.0).max(48.0);
                                            changed |= ui
                                                .add(
                                                    egui::TextEdit::singleline(item)
                                                        .hint_text("item_id")
                                                        .desired_width(tw),
                                                )
                                                .changed();
                                            changed |= ui
                                                .add(egui::DragValue::new(count).range(1..=999))
                                                .changed();
                                        }
                                        ObjectiveKind::Kill {
                                            entity_or_prefab,
                                            count,
                                        } => {
                                            let tw = (ui.available_width() - 50.0).max(48.0);
                                            changed |= ui
                                                .add(
                                                    egui::TextEdit::singleline(entity_or_prefab)
                                                        .hint_text("prefab_id")
                                                        .desired_width(tw),
                                                )
                                                .changed();
                                            changed |= ui
                                                .add(egui::DragValue::new(count).range(1..=999))
                                                .changed();
                                        }
                                        ObjectiveKind::TalkTo { npc } => {
                                            let tw = ui.available_width().max(48.0);
                                            changed |= ui
                                                .add(
                                                    egui::TextEdit::singleline(npc)
                                                        .hint_text("npc_id")
                                                        .desired_width(tw),
                                                )
                                                .changed();
                                        }
                                        ObjectiveKind::Reach { zone } => {
                                            let tw = ui.available_width().max(48.0);
                                            changed |= ui
                                                .add(
                                                    egui::TextEdit::singleline(zone)
                                                        .hint_text("zone_id")
                                                        .desired_width(tw),
                                                )
                                                .changed();
                                        }
                                        ObjectiveKind::Event { name, count } => {
                                            let tw = (ui.available_width() - 50.0).max(48.0);
                                            changed |= ui
                                                .add(
                                                    egui::TextEdit::singleline(name)
                                                        .hint_text("event.name")
                                                        .desired_width(tw),
                                                )
                                                .changed();
                                            changed |= ui
                                                .add(egui::DragValue::new(count).range(1..=999))
                                                .changed();
                                        }
                                        ObjectiveKind::VarAtLeast { var, value } => {
                                            let tw = (ui.available_width() - 50.0).max(48.0);
                                            changed |= ui
                                                .add(
                                                    egui::TextEdit::singleline(var)
                                                        .hint_text("var_name")
                                                        .desired_width(tw),
                                                )
                                                .changed();
                                            changed |= ui
                                                .add(egui::DragValue::new(value).speed(1.0))
                                                .changed();
                                        }
                                    }
                                });
                                ui.add_space(3.0);

                                // Objective Row 3: Compact metadata (Objective ID + Optional toggle)
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    ui.label(RichText::new("ID").small().color(TEXT_MUTED));
                                    let id_w = (ui.available_width() - 78.0).max(48.0);
                                    changed |= ui
                                        .add(
                                            egui::TextEdit::singleline(&mut obj.id)
                                                .hint_text("obj_id")
                                                .desired_width(id_w),
                                        )
                                        .changed();
                                    changed |=
                                        ui.checkbox(&mut obj.optional, "Optional").changed();
                                });
                            });
                        ui.add_space(3.0);
                    });
                }
                if let Some(oi) = del_obj {
                    stage.objectives.remove(oi);
                    changed = true;
                }
            });
            ui.add_space(4.0);
        });
    }
    if let Some(si) = del_stage {
        quest.stages.remove(si);
        changed = true;
    }

    // Rewards (clean 2-row stacked cards)
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Rewards")
                .strong()
                .size(12.0)
                .color(TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if styled_button(ui, "+ Add Reward", ButtonRole::Secondary).clicked() {
                quest.rewards.push(Reward::default());
                changed = true;
            }
        });
    });
    ui.add_space(2.0);
    let mut del_rew = None;
    for (r_idx, reward) in quest.rewards.iter_mut().enumerate() {
        ui.push_id(("rpg_reward_card", idx, r_idx), |ui| {
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                // Row 1: Reward kind selector + right-aligned compact ×
                ui.horizontal(|ui| {
                    let combo_w = (ui.available_width() - 26.0).max(72.0);
                    egui::ComboBox::from_id_salt(("rpg_reward_kind", idx, r_idx))
                        .selected_text(reward.kind_label())
                        .width(combo_w)
                        .truncate()
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(matches!(reward, Reward::Stat { .. }), "Stat")
                                .clicked()
                            {
                                *reward = Reward::Stat {
                                    stat: "xp".to_string(),
                                    delta: 100.0,
                                };
                                changed = true;
                            }
                            if ui
                                .selectable_label(matches!(reward, Reward::Item { .. }), "Item")
                                .clicked()
                            {
                                *reward = Reward::Item {
                                    item: "health_potion".to_string(),
                                    count: 1,
                                };
                                changed = true;
                            }
                            if ui
                                .selectable_label(matches!(reward, Reward::Event(_)), "Event")
                                .clicked()
                            {
                                *reward = Reward::Event("quest.reward".to_string());
                                changed = true;
                            }
                        });
                    if icon_button(ui, 20.0, false, true, "Delete reward", paint_close_x).clicked()
                    {
                        del_rew = Some(r_idx);
                    }
                });
                ui.add_space(3.0);
                // Row 2: Target + count/delta
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    match reward {
                        Reward::Item { item, count } => {
                            let tw = (ui.available_width() - 56.0).max(52.0);
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(item)
                                        .hint_text("item_id")
                                        .desired_width(tw),
                                )
                                .changed();
                            changed |= ui
                                .add(egui::DragValue::new(count).range(1..=999))
                                .changed();
                        }
                        Reward::Stat { stat, delta } => {
                            let tw = (ui.available_width() - 56.0).max(52.0);
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(stat)
                                        .hint_text("stat_id")
                                        .desired_width(tw),
                                )
                                .changed();
                            changed |= ui
                                .add(egui::DragValue::new(delta).speed(5.0))
                                .changed();
                        }
                        Reward::Event(ev) => {
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(ev)
                                        .hint_text("event.name")
                                        .desired_width(ui.available_width()),
                                )
                                .changed();
                        }
                    }
                });
            });
            ui.add_space(3.0);
        });
    }
    if let Some(ri) = del_rew {
        quest.rewards.remove(ri);
        changed = true;
    }

    (action, changed)
}

fn edit_prefab_detail(
    ui: &mut Ui,
    prefab: &mut PrefabDef,
    state: &mut GameDataPanelState,
    idx: usize,
) -> (Option<GameDataAction>, bool) {
    let mut action = None;
    let mut changed = false;

    ui.horizontal(|ui| {
        if styled_button(ui, "Spawn Prefab at Cursor", ButtonRole::Primary).clicked() {
            action = Some(GameDataAction::SpawnPrefabAtCursor(prefab.id.clone()));
        }
    });
    ui.add_space(4.0);

    property_row(ui, "ID", None, |ui, w| {
        changed |= ui
            .add(egui::TextEdit::singleline(&mut prefab.id).desired_width(w))
            .changed();
    });
    property_row(ui, "Display Name", None, |ui, w| {
        changed |= ui
            .add(egui::TextEdit::singleline(&mut prefab.display_name).desired_width(w))
            .changed();
    });
    property_row(ui, "Visual", None, |ui, w| {
        egui::ComboBox::from_id_salt(("rpg_prefab_vis", idx))
            .selected_text(prefab.visual.kind_label())
            .width(w)
            .truncate()
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(
                        matches!(prefab.visual, PrefabVisual::McEntity { .. }),
                        "Minecraft Entity",
                    )
                    .clicked()
                {
                    prefab.visual = PrefabVisual::McEntity {
                        kind: "minecraft:zombie".to_string(),
                    };
                    changed = true;
                }
                if ui
                    .selectable_label(
                        matches!(prefab.visual, PrefabVisual::Actor { .. }),
                        "Studio Actor",
                    )
                    .clicked()
                {
                    prefab.visual = PrefabVisual::Actor {
                        skin: "steve".to_string(),
                    };
                    changed = true;
                }
                if ui
                    .selectable_label(
                        matches!(prefab.visual, PrefabVisual::BbModel { .. }),
                        "Blockbench Model",
                    )
                    .clicked()
                {
                    prefab.visual = PrefabVisual::BbModel {
                        path: "models/enemy.bbmodel".to_string(),
                    };
                    changed = true;
                }
            });
    });

    match &mut prefab.visual {
        PrefabVisual::McEntity { kind } => {
            property_row(ui, "Entity Kind", None, |ui, w| {
                changed |= ui
                    .add(egui::TextEdit::singleline(kind).desired_width(w))
                    .changed();
            });
        }
        PrefabVisual::Actor { skin } => {
            property_row(ui, "Actor Skin", None, |ui, w| {
                changed |= ui
                    .add(egui::TextEdit::singleline(skin).desired_width(w))
                    .changed();
            });
        }
        PrefabVisual::BbModel { path } => {
            property_row(ui, "Model Path", None, |ui, w| {
                changed |= ui
                    .add(egui::TextEdit::singleline(path).desired_width(w))
                    .changed();
            });
        }
    }

    property_row(ui, "Loot Table", None, |ui, w| {
        changed |= edit_opt_string(ui, &mut prefab.loot_table, "none", w);
    });
    property_row(ui, "Dialogue ID", None, |ui, w| {
        changed |= edit_opt_string(ui, &mut prefab.dialogue, "none", w);
    });
    property_row(ui, "On Interact Ev", None, |ui, w| {
        changed |= edit_opt_string(ui, &mut prefab.on_interact_event, "none", w);
    });
    property_row(ui, "On Death Ev", None, |ui, w| {
        changed |= edit_opt_string(ui, &mut prefab.on_death_event, "none", w);
    });
    property_row(ui, "Respawn (s)", None, |ui, _| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let mut has_respawn = prefab.respawn_s.is_some();
            if ui.checkbox(&mut has_respawn, "").changed() {
                prefab.respawn_s = if has_respawn { Some(25.0) } else { None };
                changed = true;
            }
            if let Some(sec) = &mut prefab.respawn_s {
                changed |= ui
                    .add(
                        egui::DragValue::new(sec)
                            .speed(1.0)
                            .range(0.5..=3600.0)
                            .suffix(" s"),
                    )
                    .changed();
            }
        });
    });

    // Stat Overrides (collapsed when empty)
    ui.add_space(6.0);
    let stat_count = prefab.stats.len();
    let stat_badge = format!("{stat_count}");
    let stat_tone = if stat_count == 0 {
        PillTone::Neutral
    } else {
        PillTone::Info
    };
    collapsible_section(
        ui,
        ("rpg_prefab_stat_overrides", idx),
        "Stat Overrides",
        Some((stat_badge.as_str(), stat_tone)),
        !prefab.stats.is_empty(),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let key_w = (ui.available_width() - 96.0).max(48.0);
                ui.add(
                    egui::TextEdit::singleline(&mut state.new_prefab_stat_key)
                        .hint_text("stat_id")
                        .desired_width(key_w),
                );
                ui.add(egui::DragValue::new(&mut state.new_prefab_stat_val).speed(1.0));
                if styled_button(ui, "+ Set", ButtonRole::Secondary).clicked()
                    && !state.new_prefab_stat_key.trim().is_empty()
                {
                    prefab.stats.insert(
                        state.new_prefab_stat_key.trim().to_string(),
                        state.new_prefab_stat_val,
                    );
                    changed = true;
                }
            });
            ui.add_space(3.0);
            let mut del_stat_key = None;
            for (k, v) in &mut prefab.stats {
                property_row(ui, k.as_str(), None, |ui, _| {
                    ui.horizontal(|ui| {
                        changed |= ui.add(egui::DragValue::new(v).speed(1.0)).changed();
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(
                                ui,
                                20.0,
                                false,
                                true,
                                "Remove stat override",
                                paint_close_x,
                            )
                            .clicked()
                            {
                                del_stat_key = Some(k.clone());
                            }
                        });
                    });
                });
            }
            if let Some(k) = del_stat_key {
                prefab.stats.remove(&k);
                changed = true;
            }
        },
    );

    // FSM AI Config (open by default when prefab.fsm.is_some())
    ui.add_space(4.0);
    let fsm_active = prefab.fsm.is_some();
    let fsm_badge = if fsm_active {
        ("Active", PillTone::Success)
    } else {
        ("Off", PillTone::Neutral)
    };
    collapsible_section(
        ui,
        ("rpg_prefab_fsm_config", idx),
        "FSM AI Config",
        Some(fsm_badge),
        fsm_active,
        |ui| {
            let mut has_fsm = prefab.fsm.is_some();
            if ui.checkbox(&mut has_fsm, "Enable FSM AI").changed() {
                prefab.fsm = if has_fsm {
                    Some(FsmConfig::default())
                } else {
                    None
                };
                changed = true;
            }
            if let Some(fsm) = &mut prefab.fsm {
                ui.add_space(3.0);
                property_row(ui, "Aggro / Leash", None, |ui, _| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        changed |= ui
                            .add(egui::DragValue::new(&mut fsm.aggro_radius).speed(0.5))
                            .changed();
                        ui.label(RichText::new("/").color(TEXT_MUTED));
                        changed |= ui
                            .add(egui::DragValue::new(&mut fsm.leash_radius).speed(0.5))
                            .changed();
                    });
                });
                property_row(ui, "Range / Damage", None, |ui, _| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        changed |= ui
                            .add(egui::DragValue::new(&mut fsm.attack_range).speed(0.2))
                            .changed();
                        ui.label(RichText::new("/").color(TEXT_MUTED));
                        changed |= ui
                            .add(egui::DragValue::new(&mut fsm.attack_damage).speed(0.5))
                            .changed();
                    });
                });
                property_row(ui, "Cooldown / Speed", None, |ui, _| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        changed |= ui
                            .add(egui::DragValue::new(&mut fsm.attack_cooldown_s).speed(0.1))
                            .changed();
                        ui.label(RichText::new("/").color(TEXT_MUTED));
                        changed |= ui
                            .add(egui::DragValue::new(&mut fsm.move_speed).speed(0.2))
                            .changed();
                    });
                });
                changed |= property_slider(
                    ui,
                    "Flee Below HP",
                    &mut fsm.flee_below_hp_frac,
                    0.0..=1.0,
                    "",
                    Some("Fraction of max HP below which the AI flees (0.0 disables fleeing)"),
                )
                .changed();
            }
        },
    );

    (action, changed)
}

fn edit_spawner_detail(
    ui: &mut Ui,
    spawner: &mut SpawnerDef,
    _idx: usize,
) -> (Option<GameDataAction>, bool) {
    let mut action = None;
    let mut changed = false;

    ui.horizontal(|ui| {
        if styled_button(ui, "Place Spawner at Cursor", ButtonRole::Primary).clicked() {
            action = Some(GameDataAction::PlaceSpawnerAtCursor(spawner.id.clone()));
        }
    });
    ui.add_space(4.0);

    property_row(ui, "ID", None, |ui, w| {
        changed |= ui
            .add(egui::TextEdit::singleline(&mut spawner.id).desired_width(w))
            .changed();
    });
    property_row(ui, "Prefab ID", None, |ui, w| {
        changed |= ui
            .add(egui::TextEdit::singleline(&mut spawner.prefab).desired_width(w))
            .changed();
    });
    property_row(ui, "Position", None, |ui, _| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            changed |= ui
                .add(egui::DragValue::new(&mut spawner.pos[0]).speed(0.5))
                .changed();
            changed |= ui
                .add(egui::DragValue::new(&mut spawner.pos[1]).speed(0.5))
                .changed();
            changed |= ui
                .add(egui::DragValue::new(&mut spawner.pos[2]).speed(0.5))
                .changed();
        });
    });
    property_row(ui, "Count / Radius", None, |ui, _| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            changed |= ui
                .add(egui::DragValue::new(&mut spawner.count).range(1..=64))
                .changed();
            ui.label(RichText::new("r=").small().color(TEXT_MUTED));
            changed |= ui
                .add(
                    egui::DragValue::new(&mut spawner.radius)
                        .speed(0.5)
                        .range(0.0..=128.0),
                )
                .changed();
        });
    });

    (action, changed)
}

fn edit_opt_string(ui: &mut Ui, field: &mut Option<String>, hint: &str, width: f32) -> bool {
    let mut buf = field.clone().unwrap_or_default();
    let resp = ui.add(
        egui::TextEdit::singleline(&mut buf)
            .hint_text(hint)
            .desired_width(width),
    );
    if resp.changed() {
        let trimmed = buf.trim().to_string();
        *field = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
        true
    } else {
        false
    }
}
