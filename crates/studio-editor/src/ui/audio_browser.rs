//! Dockable Audio & Legal Minecraft Sound Browser panel (`StudioTab::AudioBrowser`).
//!
//! Three cohesive tabs in Blender 4.2 matte graphite style:
//! 1. **MC Sounds (Legal)**: Runtime browser over Horizon's live `SoundRegistry` loaded from the
//!    user's own legal local Minecraft installation (never packaged or redistributed by Studio).
//!    Includes 1-click offline local import (`horizon-prepare` / verified launcher assets),
//!    instant search + category filter, virtualized 120 FPS list, pitch/volume audition, and
//!    1-click insert at playhead or binding to a selected clip/override.
//! 2. **SFX Overrides**: Modular replacement table allowing creators to swap any built-in or
//!    showcase procedural placeholder SFX with custom high-quality audio or legal MC sounds.
//! 3. **Custom Files**: Native OS file picker + drag-and-drop manager for creator-owned audio.

use super::{Selection, StudioCommand, StudioState, theme};
use crate::audio_waveform::{AudioDecodeState, BUILTIN_AUDIO_CUES, generate_demo_wav};
use egui::{Color32, RichText, Stroke};
use std::path::PathBuf;
use studio_timeline::{AudioBus, AudioSource, AudioTrackClip};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AudioBrowserTab {
    #[default]
    MinecraftSounds,
    ProjectOverrides,
    CustomAudio,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AudioPickerTarget {
    ReplaceClip(u64),
    SetOverride(String),
    InsertOnTrack { track_id: u64, start_time: f64 },
    SetInteractionActionSound { interaction_idx: usize, action_idx: usize },
}

#[derive(Clone, Debug)]
pub struct AudioBrowserUiState {
    pub active_tab: AudioBrowserTab,
    pub search: String,
    pub category_filter: String,
    pub preview_volume: f32,
    pub preview_pitch: f32,
    pub picker_target: Option<AudioPickerTarget>,
}

impl Default for AudioBrowserUiState {
    fn default() -> Self {
        Self {
            active_tab: AudioBrowserTab::MinecraftSounds,
            search: String::new(),
            category_filter: "all".to_owned(),
            preview_volume: 0.9,
            preview_pitch: 1.0,
            picker_target: None,
        }
    }
}

const MC_CATEGORIES: &[(&str, &str)] = &[
    ("all", "All"),
    ("block", "Block"),
    ("hostile", "Hostile"),
    ("neutral", "Neutral"),
    ("player", "Player"),
    ("ambient", "Ambient"),
    ("music", "Music"),
    ("ui", "UI"),
    ("weather", "Weather"),
    ("record", "Record"),
];

pub fn preferred_track_for_mc_category(state: &mut StudioState, category: &str) -> u64 {
    state.sequence.ensure_audio_tracks_and_ids();
    let target_bus = match category {
        "music" | "record" => AudioBus::Music,
        "ambient" | "weather" => AudioBus::Ambience,
        "voice" => AudioBus::Dialogue,
        _ => AudioBus::Sfx,
    };
    state
        .sequence
        .audio_tracks
        .iter()
        .find(|t| t.bus == target_bus)
        .or_else(|| state.sequence.audio_tracks.first())
        .map_or(1, |t| t.id)
}

pub fn draw_audio_browser(state: &mut StudioState, ui: &mut egui::Ui) {
    state.sequence.ensure_audio_tracks_and_ids();

    ui.add_space(4.0);
    // Top mode switcher + Stop button (Row 1) & Audition Vol/Pitch (Row 2) — never clips in narrow docks
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let tabs = [
            (AudioBrowserTab::MinecraftSounds, "MC Sounds"),
            (AudioBrowserTab::ProjectOverrides, "SFX Overrides"),
            (AudioBrowserTab::CustomAudio, "Custom Files"),
        ];
        for (tab, label) in tabs {
            let selected = state.audio_browser.active_tab == tab;
            let fill = if selected {
                theme::ACCENT_BLUE
            } else {
                theme::BG_SURFACE
            };
            let fg = if selected {
                Color32::WHITE
            } else {
                theme::TEXT_SECONDARY
            };
            if ui
                .add(
                    egui::Button::new(RichText::new(label).size(11.0).strong().color(fg))
                        .fill(fill)
                        .stroke(Stroke::new(
                            1.0,
                            if selected {
                                theme::ACCENT_BLUE
                            } else {
                                theme::BORDER_SUBTLE
                            },
                        ))
                        .corner_radius(3.0),
                )
                .clicked()
            {
                state.audio_browser.active_tab = tab;
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .small_button("Stop")
                .on_hover_text("Stop currently previewing sound")
                .clicked()
            {
                state.pending_commands.push(StudioCommand::StopAudioPreview);
            }
        });
    });
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new("Preview:").size(10.0).color(theme::TEXT_MUTED));
        ui.add(
            egui::DragValue::new(&mut state.audio_browser.preview_volume)
                .speed(0.02)
                .range(0.05..=1.5)
                .prefix("Vol ")
                .fixed_decimals(2),
        )
        .on_hover_text("Audition preview volume");
        ui.add(
            egui::DragValue::new(&mut state.audio_browser.preview_pitch)
                .speed(0.02)
                .range(0.5..=2.0)
                .prefix("Pitch ")
                .fixed_decimals(2),
        )
        .on_hover_text("Audition preview pitch");
    });

    // Active picker mode banner (when replacing a clip or binding an override)
    if let Some(target) = state.audio_browser.picker_target.clone() {
        ui.add_space(4.0);
        let desc = match &target {
            AudioPickerTarget::ReplaceClip(id) => {
                let name = state
                    .sequence
                    .audio_clip_by_id(*id)
                    .map(|c| c.name.as_str())
                    .unwrap_or("Clip");
                format!("Replacing clip: {name}")
            }
            AudioPickerTarget::SetOverride(key) => format!("Overriding SFX cue: {key}"),
            AudioPickerTarget::InsertOnTrack {
                track_id,
                start_time,
            } => {
                let tname = state
                    .sequence
                    .audio_track_by_id(*track_id)
                    .map(|t| t.name.as_str())
                    .unwrap_or("Audio");
                format!("Inserting on {tname} @ {start_time:.2}s")
            }
            AudioPickerTarget::SetInteractionActionSound {
                interaction_idx,
                action_idx,
            } => {
                let ilabel = state
                    .npc_world
                    .interactions
                    .get(*interaction_idx)
                    .map(|i| i.label.as_str())
                    .unwrap_or("Trigger");
                format!("Picking sound for {ilabel} (action #{})", action_idx + 1)
            }
        };
        egui::Frame::new()
            .fill(theme::ACCENT_BLUE_FILL)
            .stroke(Stroke::new(1.0, theme::ACCENT_BLUE))
            .corner_radius(3.0)
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(desc)
                            .size(11.0)
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Cancel").clicked() {
                            state.audio_browser.picker_target = None;
                        }
                    });
                });
            });
    }

    ui.add_space(4.0);
    ui.separator();

    match state.audio_browser.active_tab {
        AudioBrowserTab::MinecraftSounds => draw_mc_sounds_tab(state, ui),
        AudioBrowserTab::ProjectOverrides => draw_overrides_tab(state, ui),
        AudioBrowserTab::CustomAudio => draw_custom_files_tab(state, ui),
    }
}

fn apply_picked_source(state: &mut StudioState, source: AudioSource, suggested_name: String, mc_cat: Option<&str>) {
    let target = state.audio_browser.picker_target.take();
    match target {
        Some(AudioPickerTarget::ReplaceClip(clip_id)) => {
            state.begin_doc_edit("Replace Audio Clip Source");
            if let Some(clip) = state.sequence.audio_clip_by_id_mut(clip_id) {
                clip.set_source(source.clone());
                clip.duration = None;
                clip.trim_in = 0.0;
                clip.trim_out = 0.0;
                if clip.name.trim().is_empty() || clip.name.starts_with("Audio ") {
                    clip.name = suggested_name;
                }
                state.status_message = format!("Replaced clip source with {}", source.display_label());
            }
            state.commit_doc_edit();
        }
        Some(AudioPickerTarget::SetOverride(cue_key)) => {
            state.begin_doc_edit("Override SFX Cue");
            state
                .sequence
                .audio_overrides
                .insert(cue_key.clone(), source.clone());
            state.status_message = format!("Overrode `{cue_key}` -> {}", source.display_label());
            state.commit_doc_edit();
            state.audio_browser.active_tab = AudioBrowserTab::ProjectOverrides;
        }
        Some(AudioPickerTarget::InsertOnTrack {
            track_id,
            start_time,
        }) => {
            state.begin_doc_edit("Add Timeline Audio Clip");
            let mut clip = AudioTrackClip {
                id: 0,
                track_id,
                name: suggested_name,
                start_time: start_time.max(0.0),
                ..AudioTrackClip::default()
            };
            clip.set_source(source);
            let new_id = state.sequence.add_audio_clip(clip);
            state.set_single_selection(Selection::AudioClip(new_id));
            state.commit_doc_edit();
            state.status_message = format!("Added audio clip #{new_id} at {start_time:.2}s");
        }
        Some(AudioPickerTarget::SetInteractionActionSound {
            interaction_idx,
            action_idx,
        }) => {
            let sound_str = match &source {
                AudioSource::MinecraftEvent { event_id, .. } => event_id.clone(),
                AudioSource::CustomFile { path } => path.clone(),
                AudioSource::StudioSfx { key } => key.clone(),
            };
            state.begin_doc_edit("Pick Trigger Sound");
            if let Some(inter) = state.npc_world.interactions.get_mut(interaction_idx)
                && let Some(studio_gameplay::TriggerAction::PlaySound { sound, .. }) =
                    inter.actions.get_mut(action_idx)
            {
                *sound = sound_str.clone();
                state.sync_extensions_to_sequence();
                state.status_message = format!("Bound trigger sound -> {sound_str}");
            }
            state.commit_doc_edit();
        }
        None => {
            let track_id = mc_cat
                .map(|c| preferred_track_for_mc_category(state, c))
                .unwrap_or_else(|| {
                    state
                        .sequence
                        .audio_tracks
                        .first()
                        .map_or(1, |t| t.id)
                });
            let start_time = state.sequence.current_time.max(0.0);
            state.begin_doc_edit("Add Timeline Audio Clip");
            let mut clip = AudioTrackClip {
                id: 0,
                track_id,
                name: suggested_name,
                start_time,
                ..AudioTrackClip::default()
            };
            clip.set_source(source.clone());
            let new_id = state.sequence.add_audio_clip(clip);
            state.set_single_selection(Selection::AudioClip(new_id));
            state.commit_doc_edit();
            state.status_message = format!(
                "Added {} on track #{track_id} @ {start_time:.2}s",
                source.display_label()
            );
        }
    }
}

fn draw_mc_sounds_tab(state: &mut StudioState, ui: &mut egui::Ui) {
    if !state.mc_sounds_prepared || state.mc_sound_catalog.is_empty() {
        egui::Frame::new()
            .fill(theme::BG_SURFACE)
            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Legal Local Minecraft Sounds Not Imported Yet")
                        .size(12.5)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "MC Rust Studio never packages or redistributes Mojang audio. Click below to SHA-1 verify and adapt sounds directly from your own legal local Minecraft launcher (Official, Modrinth, Prism, ATLauncher, or CurseForge) into Horizon's local cache.",
                    )
                    .size(11.0)
                    .color(theme::TEXT_SECONDARY),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Custom .minecraft path (optional):")
                            .size(10.5)
                            .color(theme::TEXT_MUTED),
                    );
                });
                ui.add(
                    egui::TextEdit::singleline(&mut state.mc_custom_dir_input)
                        .desired_width(ui.available_width())
                        .hint_text("Auto-detect (%APPDATA%\\.minecraft, Modrinth, Prism...)"),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let btn_label = if state.mc_sound_prepare_busy {
                        "Importing Local Minecraft Sounds..."
                    } else {
                        "Import Local Minecraft Sounds"
                    };
                    let clicked = ui
                        .add_enabled(
                            !state.mc_sound_prepare_busy,
                            egui::Button::new(
                                RichText::new(btn_label)
                                    .size(11.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(theme::ACCENT_BLUE)
                            .corner_radius(3.0),
                        )
                        .clicked();
                    if clicked {
                        let custom = state.mc_custom_dir_input.trim();
                        state.pending_commands.push(StudioCommand::ImportLocalMcSounds {
                            custom_minecraft_dir: (!custom.is_empty()).then(|| custom.to_owned()),
                        });
                    }
                    if ui
                        .small_button("Refresh")
                        .on_hover_text("Re-check Horizon's active SoundRegistry")
                        .clicked()
                    {
                        state
                            .pending_commands
                            .push(StudioCommand::RefreshMcSoundCatalog);
                    }
                });
                if let Some(status) = &state.mc_sound_prepare_status {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(status)
                            .size(10.5)
                            .color(theme::ACCENT_BLUE),
                    );
                }
            });
        return;
    }

    // Search + status strip
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut state.audio_browser.search)
                .desired_width((ui.available_width() - 125.0).max(110.0))
                .hint_text("Search minecraft:* sounds (e.g. deepslate, warden, cave, explode)..."),
        );
        if !state.audio_browser.search.is_empty() && ui.small_button("×").clicked() {
            state.audio_browser.search.clear();
        }
        if ui
            .small_button("Re-scan")
            .on_hover_text("Re-import / refresh legal sounds from local Minecraft install")
            .clicked()
        {
            let custom = state.mc_custom_dir_input.trim();
            state
                .pending_commands
                .push(StudioCommand::ImportLocalMcSounds {
                    custom_minecraft_dir: (!custom.is_empty()).then(|| custom.to_owned()),
                });
        }
    });

    // Category filter chips
    ui.add_space(3.0);
    egui::ScrollArea::horizontal()
        .id_salt("mc_sound_cats_scroll")
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for &(cat_id, cat_label) in MC_CATEGORIES {
                    let active = state.audio_browser.category_filter == cat_id;
                    let fill = if active {
                        theme::ACCENT_BLUE
                    } else {
                        theme::BG_SURFACE
                    };
                    let fg = if active {
                        Color32::WHITE
                    } else {
                        theme::TEXT_SECONDARY
                    };
                    if ui
                        .add(
                            egui::Button::new(RichText::new(cat_label).size(10.0).color(fg))
                                .fill(fill)
                                .corner_radius(3.0),
                        )
                        .clicked()
                    {
                        state.audio_browser.category_filter = cat_id.to_owned();
                    }
                }
            });
        });

    let query = state.audio_browser.search.trim().to_ascii_lowercase();
    let cat_filter = state.audio_browser.category_filter.clone();
    let filtered_indices: Vec<usize> = state
        .mc_sound_catalog
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            if cat_filter != "all" && entry.category != cat_filter {
                return false;
            }
            if query.is_empty() {
                return true;
            }
            entry.id.to_ascii_lowercase().contains(&query)
                || entry
                    .subtitle
                    .as_deref()
                    .is_some_and(|s| s.to_ascii_lowercase().contains(&query))
        })
        .map(|(i, _)| i)
        .collect();

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "{} / {} legal local Minecraft sounds (resolved at runtime, never packaged)",
                filtered_indices.len(),
                state.mc_sound_catalog.len()
            ))
            .size(10.0)
            .color(theme::TEXT_MUTED),
        );
    });
    if let Some(status) = &state.mc_sound_prepare_status {
        ui.label(
            RichText::new(status)
                .size(10.0)
                .color(theme::ACCENT_GREEN_BRIGHT),
        );
    }

    ui.add_space(2.0);
    let mut pending_pick: Option<(AudioSource, String, String)> = None;
    let preview_vol = state.audio_browser.preview_volume;
    let preview_pitch = state.audio_browser.preview_pitch;
    let is_picker = state.audio_browser.picker_target.is_some();

    egui::ScrollArea::vertical()
        .id_salt("mc_sound_catalog_list")
        .auto_shrink([false, false])
        .show_rows(ui, 24.0, filtered_indices.len(), |ui, row_range| {
            for row_pos in row_range {
                let entry_idx = filtered_indices[row_pos];
                let entry = &state.mc_sound_catalog[entry_idx];
                let short_id = entry
                    .id
                    .strip_prefix("minecraft:")
                    .unwrap_or(&entry.id);
                let bg = if row_pos % 2 == 0 {
                    theme::BG_PANEL
                } else {
                    theme::BG_SURFACE
                };
                egui::Frame::new()
                    .fill(bg)
                    .inner_margin(egui::Margin::symmetric(4, 2))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            if ui
                                .small_button("▶")
                                .on_hover_text(format!("Audition {}", entry.id))
                                .clicked()
                            {
                                state.pending_commands.push(StudioCommand::PreviewAudioSource {
                                    source: AudioSource::MinecraftEvent {
                                        event_id: entry.id.clone(),
                                        variant_seed: 1,
                                    },
                                    volume: preview_vol,
                                    pitch: preview_pitch,
                                });
                            }
                            ui.label(
                                RichText::new(entry.category.to_ascii_uppercase())
                                    .size(9.0)
                                    .color(theme::ACCENT_GREEN_BRIGHT),
                            );
                            let label_resp = ui.add(
                                egui::Label::new(
                                    RichText::new(short_id)
                                        .size(11.0)
                                        .color(theme::TEXT_PRIMARY),
                                )
                                .truncate(),
                            );
                            if !entry.variants.is_empty() {
                                label_resp.on_hover_text(format!(
                                    "{}\nCategory: {} | Variants: {} | Range: {}m{}",
                                    entry.id,
                                    entry.category,
                                    entry.variants.len(),
                                    entry.attenuation_distance,
                                    if entry.stream { " | Streaming" } else { "" }
                                ));
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let action_label = if is_picker { "Use" } else { "+ Timeline" };
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(action_label)
                                                    .size(10.0)
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(if is_picker {
                                                theme::ACCENT_BLUE
                                            } else {
                                                Color32::from_rgb(52, 74, 96)
                                            })
                                            .corner_radius(2.5),
                                        )
                                        .clicked()
                                    {
                                        pending_pick = Some((
                                            AudioSource::MinecraftEvent {
                                                event_id: entry.id.clone(),
                                                variant_seed: 1,
                                            },
                                            short_id.to_owned(),
                                            entry.category.clone(),
                                        ));
                                    }
                                },
                            );
                        });
                    });
            }
        });

    if let Some((source, name, cat)) = pending_pick {
        apply_picked_source(state, source, name, Some(&cat));
    }
}

fn draw_overrides_tab(state: &mut StudioState, ui: &mut egui::Ui) {
    ui.label(
        RichText::new(
            "Replace any built-in or showcase placeholder SFX with your own high-quality audio file (.wav/.ogg/.mp3/.flac) or a legal runtime Minecraft sound.",
        )
        .size(10.5)
        .color(theme::TEXT_SECONDARY),
    );
    ui.add_space(4.0);

    let mut reset_key: Option<String> = None;
    let preview_vol = state.audio_browser.preview_volume;
    let preview_pitch = state.audio_browser.preview_pitch;

    egui::ScrollArea::vertical()
        .id_salt("sfx_overrides_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for cue in BUILTIN_AUDIO_CUES {
                let current_override = state.sequence.audio_overrides.get(cue.key).cloned();
                let active_source = current_override.clone().unwrap_or_else(|| {
                    AudioSource::StudioSfx {
                        key: cue.default_sfx.to_owned(),
                    }
                });
                let is_overridden = current_override.is_some();

                egui::Frame::new()
                    .fill(theme::BG_SURFACE)
                    .stroke(Stroke::new(
                        1.0,
                        if is_overridden {
                            theme::ACCENT_BLUE
                        } else {
                            theme::BORDER_SUBTLE
                        },
                    ))
                    .corner_radius(3.0)
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(cue.label)
                                    .size(11.5)
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.label(
                                RichText::new(format!("[{}]", cue.category))
                                    .size(9.5)
                                    .color(theme::TEXT_MUTED),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let badge_col = match &active_source {
                                        AudioSource::CustomFile { .. } => theme::CYAN,
                                        AudioSource::MinecraftEvent { .. } => {
                                            theme::ACCENT_GREEN_BRIGHT
                                        }
                                        AudioSource::StudioSfx { .. } => theme::AMBER,
                                    };
                                    ui.label(
                                        RichText::new(active_source.source_badge())
                                            .size(9.5)
                                            .strong()
                                            .color(badge_col),
                                    );
                                },
                            );
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label(
                                RichText::new(active_source.display_label())
                                    .size(10.5)
                                    .color(theme::TEXT_SECONDARY),
                            );
                            if ui.small_button("▶ Test").clicked() {
                                state.pending_commands.push(StudioCommand::PreviewAudioSource {
                                    source: active_source.clone(),
                                    volume: preview_vol,
                                    pitch: preview_pitch,
                                });
                            }
                            if ui
                                .small_button("File...")
                                .on_hover_text("Choose a custom .wav/.ogg/.mp3/.flac replacement")
                                .clicked()
                            {
                                state
                                    .pending_commands
                                    .push(StudioCommand::BrowseAudioFileForOverride {
                                        cue_key: cue.key.to_owned(),
                                    });
                            }
                            if ui
                                .small_button("MC Sound...")
                                .on_hover_text("Pick a legal Minecraft sound from the browser")
                                .clicked()
                            {
                                state.audio_browser.picker_target =
                                    Some(AudioPickerTarget::SetOverride(cue.key.to_owned()));
                                state.audio_browser.active_tab = AudioBrowserTab::MinecraftSounds;
                            }
                            if is_overridden && ui.small_button("Reset").clicked() {
                                reset_key = Some(cue.key.to_owned());
                            }
                        });
                    });
                ui.add_space(4.0);
            }
        });

    if let Some(key) = reset_key {
        state.begin_doc_edit("Reset SFX Override");
        state.sequence.audio_overrides.remove(&key);
        state.commit_doc_edit();
        state.status_message = format!("Reset `{key}` back to default");
    }
}

fn draw_custom_files_tab(state: &mut StudioState, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        if ui
            .add(
                egui::Button::new(
                    RichText::new("+ Import Audio File (.wav / .ogg / .mp3 / .flac)")
                        .size(11.0)
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(theme::ACCENT_BLUE)
                .corner_radius(3.0),
            )
            .clicked()
        {
            let track_id = state.sequence.audio_tracks.first().map(|t| t.id);
            state
                .pending_commands
                .push(StudioCommand::BrowseAudioFileForClip {
                    clip_id: match &state.audio_browser.picker_target {
                        Some(AudioPickerTarget::ReplaceClip(id)) => Some(*id),
                        _ => None,
                    },
                    track_id,
                    start_time: state.sequence.current_time.max(0.0),
                });
        }
        if ui
            .small_button("+ Demo Beat WAV")
            .on_hover_text("Generate a 120 BPM test WAV at .local/demo_beat.wav and add at playhead")
            .clicked()
        {
            let p = PathBuf::from(".local/demo_beat.wav");
            let dur_s = state.sequence.duration.clamp(2.0, 15.0) as f32;
            match generate_demo_wav(&p, dur_s) {
                Ok(()) => {
                    let path_str = p.display().to_string();
                    apply_picked_source(
                        state,
                        AudioSource::CustomFile { path: path_str },
                        "demo_beat.wav".to_owned(),
                        Some("music"),
                    );
                }
                Err(e) => state.status_message = format!("Demo WAV error: {e}"),
            }
        }
    });

    ui.add_space(3.0);
    ui.label(
        RichText::new(
            "Tip: You can also drag & drop .wav, .ogg, .mp3, or .flac files directly onto the Studio window or Dope Sheet to insert them at the playhead.",
        )
        .size(10.0)
        .color(theme::TEXT_MUTED),
    );
    ui.add_space(6.0);

    // Collect unique custom file paths currently referenced in project
    let mut paths: Vec<String> = Vec::new();
    for clip in &state.sequence.audio_clips {
        if let AudioSource::CustomFile { path } = clip.effective_source()
            && !path.trim().is_empty()
            && !paths.contains(&path)
        {
            paths.push(path);
        }
    }
    for src in state.sequence.audio_overrides.values() {
        if let AudioSource::CustomFile { path } = src
            && !path.trim().is_empty()
            && !paths.contains(path)
        {
            paths.push(path.clone());
        }
    }

    if paths.is_empty() {
        ui.label(
            RichText::new("No custom audio files added to this project yet.")
                .size(11.0)
                .color(theme::TEXT_MUTED),
        );
        return;
    }

    let preview_vol = state.audio_browser.preview_volume;
    let preview_pitch = state.audio_browser.preview_pitch;
    let mut pick_file: Option<(AudioSource, String)> = None;

    egui::ScrollArea::vertical()
        .id_salt("custom_audio_files_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for path in &paths {
                let src = AudioSource::CustomFile { path: path.clone() };
                let key = src.cache_key();
                let status_text = match state.audio_decode_states.get(&key) {
                    Some(AudioDecodeState::Ready(wf)) => {
                        format!("{:.2}s · {} Hz · {}ch", wf.duration_secs, wf.sample_rate, wf.channels)
                    }
                    Some(AudioDecodeState::Loading) => "Decoding...".to_owned(),
                    Some(AudioDecodeState::Failed(err)) => format!("Error: {err}"),
                    None => "Queued".to_owned(),
                };
                let short = src.display_label();
                egui::Frame::new()
                    .fill(theme::BG_SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .corner_radius(3.0)
                    .inner_margin(egui::Margin::symmetric(6, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui.small_button("▶").clicked() {
                                state.pending_commands.push(StudioCommand::PreviewAudioSource {
                                    source: src.clone(),
                                    volume: preview_vol,
                                    pitch: preview_pitch,
                                });
                            }
                            ui.label(
                                RichText::new(&short)
                                    .size(11.0)
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.label(
                                RichText::new(status_text)
                                    .size(9.5)
                                    .color(theme::TEXT_MUTED),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("+ Timeline").clicked() {
                                        pick_file = Some((src.clone(), short.clone()));
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(3.0);
            }
        });

    if let Some((src, name)) = pick_file {
        apply_picked_source(state, src, name, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_waveform::McSoundCatalogEntry;
    use crate::showcase_experiences::build_cave_fall_animation_experience;

    #[test]
    fn cave_fall_short_ships_with_modular_editable_timeline_audio_clips() {
        let seq = build_cave_fall_animation_experience();
        assert!(
            seq.audio_tracks.len() >= 4,
            "expected default SFX/Dialogue/Music/Ambience tracks"
        );
        assert!(
            seq.audio_clips.len() >= 5,
            "expected modular timeline audio clips on CaveFallShort"
        );
        assert!(
            seq.audio_clips
                .iter()
                .any(|c| c.name == "Floor Shatter" && (c.start_time - 6.2).abs() < 1e-4),
            "Floor Shatter clip should replace hardcoded host.rs SFX at 6.20s"
        );
        for clip in &seq.audio_clips {
            assert!(
                clip.effective_source().is_minecraft(),
                "default showcase clips should reference legal runtime minecraft:* IDs, not packaged assets"
            );
        }
    }

    #[test]
    fn headless_audio_browser_dope_sheet_and_inspector_render_cleanly() {
        let mut state = StudioState {
            sequence: build_cave_fall_animation_experience(),
            mc_sounds_prepared: true,
            mc_sound_catalog: vec![
                McSoundCatalogEntry {
                    id: "minecraft:block.deepslate.break".into(),
                    category: "block".into(),
                    subtitle: Some("subtitles.block.generic.break".into()),
                    variants: vec!["minecraft:block/deepslate/break1".into()],
                    stream: false,
                    attenuation_distance: 16,
                },
                McSoundCatalogEntry {
                    id: "minecraft:ambient.cave".into(),
                    category: "ambient".into(),
                    subtitle: None,
                    variants: vec!["minecraft:ambient/cave/cave1".into()],
                    stream: false,
                    attenuation_distance: 16,
                },
            ],
            ..StudioState::default()
        };
        state.set_single_selection(Selection::AudioClip(2));

        let ctx = egui::Context::default();
        for tab in [
            AudioBrowserTab::MinecraftSounds,
            AudioBrowserTab::ProjectOverrides,
            AudioBrowserTab::CustomAudio,
        ] {
            state.audio_browser.active_tab = tab;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    draw_audio_browser(&mut state, ui);
                    super::super::dope_sheet::draw_dope_sheet(&mut state, ui);
                    let _ = super::super::inspector::draw_inspector_v2(&mut state, ui);
                });
            });
            out.textures_delta.clear();
        }
    }
}
