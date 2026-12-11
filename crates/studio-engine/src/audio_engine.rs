//! Real-time, zero-asset, pure-Rust procedural stereo audio engine for MC Rust Studio.
//!
//! Synthesizes tactile Editor/UI/Narrative sounds, cozy fishing & physics SFX, Minecraft Surfer
//! arcade SFX, classic DOOMCRAFT: Deep Dark FPS SFX, and four original MIT procedural music beds
//! with zero external asset dependencies and zero `unsafe` code.
//!
//! # Real-Time Audio Safety & Multi-Channel Support
//! - Audio playback commands flow from the UI/gameplay thread into the `cpal` callback over
//!   a bounded non-blocking [`std::sync::mpsc::SyncSender`] (`try_send` / `try_recv`), while
//!   master volume and mute flags use lock-free atomics. The audio thread never blocks on a
//!   mutex and never allocates while mixing.
//! - Multi-channel output devices (for example, USB interfaces reporting `48000 Hz, 8 channels,
//!   f32` such as the Yeti Classic) receive crystal-clear stereo on channels `0` (Left) and `1`
//!   (Right), with channels `2..channels` written to exact sample-format equilibrium silence
//!   (`0.0_f32`, `0_i16`, `32768_u16`), eliminating pitch scaling and channel-offset noise.

#![allow(dead_code)]

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::f32::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};

/// Maximum number of simultaneously playing one-shot SFX voices.
pub const MAX_VOICES: usize = 24;

/// Maximum number of simultaneously playing decoded PCM voices (timeline clips, previews, custom SFX).
pub const MAX_DECODED_VOICES: usize = 16;

/// Voice tag reserved for untagged one-shot decoded playback.
pub const AUDIO_TAG_ONESHOT: u64 = 0;

/// Voice tag reserved for Browser / Inspector audition previews (replaces previous preview cleanly).
pub const AUDIO_TAG_PREVIEW: u64 = 1;

/// Base tag for active Timeline clips (`AUDIO_TAG_TIMELINE_BASE + clip.id`).
pub const AUDIO_TAG_TIMELINE_BASE: u64 = 100;

/// Pre-decoded immutable stereo PCM clip shared lock-free with the real-time audio callback.
#[derive(Clone, Debug)]
pub struct DecodedClip {
    pub samples: Vec<[f32; 2]>,
    pub sample_rate: u32,
    pub channels: u16,
    pub duration_s: f64,
    pub peaks: Vec<f32>,
}

/// Playback parameters for triggering a decoded clip on the real-time mixer.
#[derive(Clone, Debug)]
pub struct DecodedPlaySpec {
    pub clip: Arc<DecodedClip>,
    pub tag: u64,
    pub start_offset_s: f64,
    pub trim_in_s: f64,
    pub trim_end_s: f64,
    pub fade_in_s: f32,
    pub fade_out_s: f32,
    pub gain_l: f32,
    pub gain_r: f32,
    pub pitch: f32,
    pub looping: bool,
}

/// Default master output volume (`0.0..=1.0`).
pub const DEFAULT_VOLUME: f32 = 0.75;

/// Bounded command queue capacity between the main thread and audio callback.
const COMMAND_QUEUE_CAPACITY: usize = 256;

/// Maximum queued commands drained per audio callback invocation.
const MAX_COMMANDS_PER_CALLBACK: usize = 64;

/// All procedural one-shot sound effects available across MC Rust Studio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StudioSfx {
    // Editor / UI / Narrative
    UiClick,
    BlockPlace,
    BlockBreak,
    TriggerChime,
    DialogueBlip,
    DialogueConfirm,

    // Minecraft Surfer
    CoinPickup,
    LaneSwipe,
    Jump,
    DuckSlide,
    WardenRoar,
    StartleSting,
    StumbleCrash,
    BustedAlarm,

    // DOOMCRAFT: Deep Dark (Classic DOOM FPS)
    DoomChainsaw,
    DoomShotgun,
    DoomPlasma,
    DoomBfg,
    DoomEnemyHit,
    DoomZombieDie,
    DoomSkeletonDie,
    DoomCreeperHiss,
    DoomCreeperExplode,
    DoomWardenRoar,
    DoomPickup,
    DoomPlayerHurt,
    DoomPlayerDie,
    DoomVictory,

    // Cozy Fishing, Typewriter & Physics
    TypewriterTick,
    FishCast,
    WaterSplash,
    FishBite,
    ReelClick,
    CatchFanfare,
    FishEscaped,
    RowOar,
    PhysicsThud,

    // Pine Hollow (First-Person Horror Adventure)
    BoxPickup,
    BoxPlace,
    FlashlightClick,
    HorrorCreak,
    HorrorThud,
    HorrorHeartbeat,
    HorrorGlitch,
    HorrorJumpscare,
}

impl StudioSfx {
    /// Total number of sound effect variants.
    pub const COUNT: usize = 45;

    /// Complete ordered list of every [`StudioSfx`] variant.
    pub const ALL: [StudioSfx; Self::COUNT] = [
        Self::UiClick,
        Self::BlockPlace,
        Self::BlockBreak,
        Self::TriggerChime,
        Self::DialogueBlip,
        Self::DialogueConfirm,
        Self::CoinPickup,
        Self::LaneSwipe,
        Self::Jump,
        Self::DuckSlide,
        Self::WardenRoar,
        Self::StartleSting,
        Self::StumbleCrash,
        Self::BustedAlarm,
        Self::DoomChainsaw,
        Self::DoomShotgun,
        Self::DoomPlasma,
        Self::DoomBfg,
        Self::DoomEnemyHit,
        Self::DoomZombieDie,
        Self::DoomSkeletonDie,
        Self::DoomCreeperHiss,
        Self::DoomCreeperExplode,
        Self::DoomWardenRoar,
        Self::DoomPickup,
        Self::DoomPlayerHurt,
        Self::DoomPlayerDie,
        Self::DoomVictory,
        Self::TypewriterTick,
        Self::FishCast,
        Self::WaterSplash,
        Self::FishBite,
        Self::ReelClick,
        Self::CatchFanfare,
        Self::FishEscaped,
        Self::RowOar,
        Self::PhysicsThud,
        Self::BoxPickup,
        Self::BoxPlace,
        Self::FlashlightClick,
        Self::HorrorCreak,
        Self::HorrorThud,
        Self::HorrorHeartbeat,
        Self::HorrorGlitch,
        Self::HorrorJumpscare,
    ];

    #[inline]
    const fn index(self) -> usize {
        match self {
            Self::UiClick => 0,
            Self::BlockPlace => 1,
            Self::BlockBreak => 2,
            Self::TriggerChime => 3,
            Self::DialogueBlip => 4,
            Self::DialogueConfirm => 5,
            Self::CoinPickup => 6,
            Self::LaneSwipe => 7,
            Self::Jump => 8,
            Self::DuckSlide => 9,
            Self::WardenRoar => 10,
            Self::StartleSting => 11,
            Self::StumbleCrash => 12,
            Self::BustedAlarm => 13,
            Self::DoomChainsaw => 14,
            Self::DoomShotgun => 15,
            Self::DoomPlasma => 16,
            Self::DoomBfg => 17,
            Self::DoomEnemyHit => 18,
            Self::DoomZombieDie => 19,
            Self::DoomSkeletonDie => 20,
            Self::DoomCreeperHiss => 21,
            Self::DoomCreeperExplode => 22,
            Self::DoomWardenRoar => 23,
            Self::DoomPickup => 24,
            Self::DoomPlayerHurt => 25,
            Self::DoomPlayerDie => 26,
            Self::DoomVictory => 27,
            Self::TypewriterTick => 28,
            Self::FishCast => 29,
            Self::WaterSplash => 30,
            Self::FishBite => 31,
            Self::ReelClick => 32,
            Self::CatchFanfare => 33,
            Self::FishEscaped => 34,
            Self::RowOar => 35,
            Self::PhysicsThud => 36,
            Self::BoxPickup => 37,
            Self::BoxPlace => 38,
            Self::FlashlightClick => 39,
            Self::HorrorCreak => 40,
            Self::HorrorThud => 41,
            Self::HorrorHeartbeat => 42,
            Self::HorrorGlitch => 43,
            Self::HorrorJumpscare => 44,
        }
    }

    /// Pitch randomization depth applied when triggering rapidly repeated organic sounds.
    /// Musical/tonal chimes keep `0.0` so intervals always stay cleanly in tune.
    #[inline]
    const fn pitch_jitter(self) -> f32 {
        match self {
            Self::TriggerChime
            | Self::DialogueConfirm
            | Self::CoinPickup
            | Self::StartleSting
            | Self::BustedAlarm
            | Self::DoomPickup
            | Self::DoomPlayerDie
            | Self::DoomVictory
            | Self::FishBite
            | Self::CatchFanfare
            | Self::FishEscaped => 0.0,
            Self::UiClick | Self::DialogueBlip => 0.015,
            Self::BlockPlace
            | Self::BlockBreak
            | Self::LaneSwipe
            | Self::Jump
            | Self::DuckSlide
            | Self::StumbleCrash
            | Self::DoomChainsaw
            | Self::DoomShotgun
            | Self::DoomPlasma
            | Self::DoomEnemyHit
            | Self::DoomZombieDie
            | Self::DoomSkeletonDie
            | Self::DoomCreeperHiss
            | Self::DoomCreeperExplode
            | Self::DoomPlayerHurt
            | Self::FishCast
            | Self::WaterSplash
            | Self::ReelClick
            | Self::RowOar
            | Self::PhysicsThud
            | Self::BoxPickup
            | Self::BoxPlace
            | Self::FlashlightClick
            | Self::HorrorCreak => 0.03,
            Self::WardenRoar
            | Self::DoomBfg
            | Self::DoomWardenRoar
            | Self::TypewriterTick
            | Self::HorrorThud
            | Self::HorrorHeartbeat
            | Self::HorrorGlitch
            | Self::HorrorJumpscare => 0.02,
        }
    }

    /// Canonical snake_case lookup key for serialization and override registries.
    pub const fn key(self) -> &'static str {
        match self {
            Self::UiClick => "ui_click",
            Self::BlockPlace => "block_place",
            Self::BlockBreak => "block_break",
            Self::TriggerChime => "trigger_chime",
            Self::DialogueBlip => "dialogue_blip",
            Self::DialogueConfirm => "dialogue_confirm",
            Self::CoinPickup => "coin_pickup",
            Self::LaneSwipe => "lane_swipe",
            Self::Jump => "jump",
            Self::DuckSlide => "duck_slide",
            Self::WardenRoar => "warden_roar",
            Self::StartleSting => "startle_sting",
            Self::StumbleCrash => "stumble_crash",
            Self::BustedAlarm => "busted_alarm",
            Self::DoomChainsaw => "doom_chainsaw",
            Self::DoomShotgun => "doom_shotgun",
            Self::DoomPlasma => "doom_plasma",
            Self::DoomBfg => "doom_bfg",
            Self::DoomEnemyHit => "doom_enemy_hit",
            Self::DoomZombieDie => "doom_zombie_die",
            Self::DoomSkeletonDie => "doom_skeleton_die",
            Self::DoomCreeperHiss => "doom_creeper_hiss",
            Self::DoomCreeperExplode => "doom_creeper_explode",
            Self::DoomWardenRoar => "doom_warden_roar",
            Self::DoomPickup => "doom_pickup",
            Self::DoomPlayerHurt => "doom_player_hurt",
            Self::DoomPlayerDie => "doom_player_die",
            Self::DoomVictory => "doom_victory",
            Self::TypewriterTick => "typewriter_tick",
            Self::FishCast => "fish_cast",
            Self::WaterSplash => "water_splash",
            Self::FishBite => "fish_bite",
            Self::ReelClick => "reel_click",
            Self::CatchFanfare => "catch_fanfare",
            Self::FishEscaped => "fish_escaped",
            Self::RowOar => "row_oar",
            Self::PhysicsThud => "physics_thud",
            Self::BoxPickup => "box_pickup",
            Self::BoxPlace => "box_place",
            Self::FlashlightClick => "flashlight_click",
            Self::HorrorCreak => "horror_creak",
            Self::HorrorThud => "horror_thud",
            Self::HorrorHeartbeat => "horror_heartbeat",
            Self::HorrorGlitch => "horror_glitch",
            Self::HorrorJumpscare => "horror_jumpscare",
        }
    }

    /// Human-readable display name shown in the Timeline, Inspector, and Sound Browser.
    pub const fn label(self) -> &'static str {
        match self {
            Self::UiClick => "UI Click",
            Self::BlockPlace => "Block Place",
            Self::BlockBreak => "Block Break",
            Self::TriggerChime => "Trigger Chime",
            Self::DialogueBlip => "Dialogue Blip",
            Self::DialogueConfirm => "Dialogue Confirm",
            Self::CoinPickup => "Coin Pickup",
            Self::LaneSwipe => "Whoosh / Swipe",
            Self::Jump => "Jump",
            Self::DuckSlide => "Slide",
            Self::WardenRoar => "Warden Roar",
            Self::StartleSting => "Startle Sting",
            Self::StumbleCrash => "Stumble Crash",
            Self::BustedAlarm => "Alarm",
            Self::DoomChainsaw => "Chainsaw",
            Self::DoomShotgun => "Heavy Shatter / Shotgun",
            Self::DoomPlasma => "Plasma Blast",
            Self::DoomBfg => "BFG Surge",
            Self::DoomEnemyHit => "Enemy Hit",
            Self::DoomZombieDie => "Zombie Defeat",
            Self::DoomSkeletonDie => "Skeleton Rattle",
            Self::DoomCreeperHiss => "Creeper Hiss",
            Self::DoomCreeperExplode => "Explosion",
            Self::DoomWardenRoar => "Deep Warden Roar",
            Self::DoomPickup => "Item Pickup",
            Self::DoomPlayerHurt => "Player Hurt",
            Self::DoomPlayerDie => "Player Defeat",
            Self::DoomVictory => "Victory Fanfare",
            Self::TypewriterTick => "Typewriter Tick",
            Self::FishCast => "Bow / Cast",
            Self::WaterSplash => "Water Splash",
            Self::FishBite => "Fish Bite",
            Self::ReelClick => "Reel Click",
            Self::CatchFanfare => "Catch Fanfare",
            Self::FishEscaped => "Fish Escaped",
            Self::RowOar => "Row Oar",
            Self::PhysicsThud => "Physics Thud",
            Self::BoxPickup => "Box Pickup",
            Self::BoxPlace => "Box Place",
            Self::FlashlightClick => "Flashlight Click",
            Self::HorrorCreak => "Horror Creak",
            Self::HorrorThud => "Attic Thud",
            Self::HorrorHeartbeat => "Horror Heartbeat",
            Self::HorrorGlitch => "Reality Glitch",
            Self::HorrorJumpscare => "Horror Jumpscare",
        }
    }

    /// Resolves any canonical snake_case key or common legacy alias to a [`StudioSfx`].
    pub fn by_key(key: &str) -> Option<Self> {
        let lower = key.trim().to_ascii_lowercase();
        let normalized = lower.strip_prefix("sfx:").unwrap_or(&lower);
        for sfx in Self::ALL {
            if sfx.key() == normalized {
                return Some(sfx);
            }
        }
        match normalized {
            "cave_fall.floor_break" | "cave_floor_break" | "shatter" | "shotgun" => {
                Some(Self::DoomShotgun)
            }
            "cave_fall.whoosh" | "cave_fall_whoosh" | "whoosh" | "swipe" => Some(Self::LaneSwipe),
            "cave_fall.impact" | "cave_impact" | "thud" | "land" | "fall" => {
                Some(Self::PhysicsThud)
            }
            "voxel.place" | "place" => Some(Self::BlockPlace),
            "voxel.break" | "break" => Some(Self::BlockBreak),
            "ui.click" | "click" => Some(Self::UiClick),
            "dialogue.typewriter" | "typewriter" => Some(Self::TypewriterTick),
            "dialogue.confirm" | "confirm" => Some(Self::DialogueConfirm),
            "trigger.chime" | "chime" | "bell" => Some(Self::TriggerChime),
            "gameplay.coin" | "coin" | "pickup" => Some(Self::CoinPickup),
            "gameplay.jump" => Some(Self::Jump),
            "gameplay.explosion" | "explode" | "explosion" | "cave_rumble" => {
                Some(Self::DoomCreeperExplode)
            }
            "gameplay.warden_roar" | "roar" => Some(Self::WardenRoar),
            "gameplay.fanfare" | "fanfare" | "quest_complete" | "victory" => {
                Some(Self::CatchFanfare)
            }
            "hit" | "damage" => Some(Self::DoomEnemyHit),
            "splash" | "water" => Some(Self::WaterSplash),
            "bow" | "cast" => Some(Self::FishCast),
            _ => None,
        }
    }
}

/// Real-time procedural background music modes (100% original MIT compositions).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum MusicMode {
    #[default]
    Off,
    /// Energetic upbeat retro synth bass + crisp hi-hat/kick pulse at ~132 BPM.
    SurferArcade,
    /// Driving classic-FPS-inspired E-Phrygian chugging bass riff + punchy snare/kick at ~142 BPM.
    DoomMetal,
    /// Calm warm atmospheric fifths/ninths pad shimmer.
    NarrativeAmbient,
    /// Warm peaceful riverside acoustic/kalimba pentatonic arpeggio + soft flowing-water breeze bed.
    RiverFishing,
    /// Haunting sub-bass horror tension drone with cold pine wind & eerie dissonant shimmer.
    HorrorAmbient,
}

impl MusicMode {
    /// Total number of background music mode variants (including [`MusicMode::Off`]).
    pub const COUNT: usize = 6;

    /// Complete ordered list of every [`MusicMode`] variant.
    pub const ALL: [MusicMode; Self::COUNT] = [
        Self::Off,
        Self::SurferArcade,
        Self::DoomMetal,
        Self::NarrativeAmbient,
        Self::RiverFishing,
        Self::HorrorAmbient,
    ];

    #[inline]
    const fn to_u8(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::SurferArcade => 1,
            Self::DoomMetal => 2,
            Self::NarrativeAmbient => 3,
            Self::RiverFishing => 4,
            Self::HorrorAmbient => 5,
        }
    }

    #[inline]
    const fn from_u8(val: u8) -> Self {
        match val {
            1 => Self::SurferArcade,
            2 => Self::DoomMetal,
            3 => Self::NarrativeAmbient,
            4 => Self::RiverFishing,
            5 => Self::HorrorAmbient,
            _ => Self::Off,
        }
    }
}

/// Lock-free commands dispatched from gameplay/UI threads into the audio callback.
#[derive(Clone, Debug)]
enum AudioCommand {
    Play { sfx: StudioSfx, gain: f32 },
    SetMusic(MusicMode),
    PlayDecoded(DecodedPlaySpec),
    UpdateDecodedTag {
        tag: u64,
        gain_l: f32,
        gain_r: f32,
        pitch: f32,
    },
    StopTag(u64),
    StopAllTimeline,
    StopPreview,
}

/// Main real-time stereo audio engine owned by the Studio host.
pub struct StudioAudioEngine {
    /// Kept alive for the lifetime of the engine; `None` in headless or unavailable setups.
    _stream: Option<cpal::Stream>,
    /// Bounded non-blocking command channel into the audio callback.
    cmd_tx: Option<SyncSender<AudioCommand>>,
    /// Active hardware output sample rate (default `48_000` when silent/headless).
    device_sample_rate: u32,
    /// Atomic f32 bit-representation of master volume in `0.0..=1.0`.
    volume_bits: Arc<AtomicU32>,
    /// Atomic master mute flag.
    muted: Arc<AtomicBool>,
    /// Atomic mirror of the active music mode.
    music_mode: Arc<AtomicU8>,
}

impl Default for StudioAudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl StudioAudioEngine {
    /// Opens the system default output audio stream and pre-synthesizes all procedural SFX.
    ///
    /// If no audio output device is available (for example, in headless CI), logs a warning
    /// to stderr and degrades gracefully to a no-op engine without panicking.
    pub fn new() -> Self {
        let volume_bits = Arc::new(AtomicU32::new(DEFAULT_VOLUME.to_bits()));
        let muted = Arc::new(AtomicBool::new(false));
        let music_mode = Arc::new(AtomicU8::new(MusicMode::Off.to_u8()));

        match open_default_audio_stream(
            Arc::clone(&volume_bits),
            Arc::clone(&muted),
            Arc::clone(&music_mode),
        ) {
            Ok((stream, cmd_tx, device_sample_rate)) => Self {
                _stream: Some(stream),
                cmd_tx: Some(cmd_tx),
                device_sample_rate,
                volume_bits,
                muted,
                music_mode,
            },
            Err(reason) => {
                eprintln!("[studio-audio] Audio output unavailable (running silent): {reason}");
                Self {
                    _stream: None,
                    cmd_tx: None,
                    device_sample_rate: 48_000,
                    volume_bits,
                    muted,
                    music_mode,
                }
            }
        }
    }

    /// Returns the active output sample rate in Hz (`48_000` when running headless/silent).
    pub fn sample_rate(&self) -> u32 {
        self.device_sample_rate
    }

    /// Returns `true` when an active hardware audio output stream is open and running.
    pub fn is_available(&self) -> bool {
        self._stream.is_some()
    }

    /// Triggers a procedural sound effect at unity gain (`1.0`).
    pub fn play(&self, sfx: StudioSfx) {
        self.play_with_gain(sfx, 1.0);
    }

    /// Triggers a procedural sound effect scaled by `gain` (clamped safely to `0.0..=2.0`).
    pub fn play_with_gain(&self, sfx: StudioSfx, gain: f32) {
        let sanitized_gain = if gain.is_finite() {
            gain.clamp(0.0, 2.0)
        } else {
            1.0
        };
        if sanitized_gain <= 0.0 {
            return;
        }
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.try_send(AudioCommand::Play {
                sfx,
                gain: sanitized_gain,
            });
        }
    }

    /// Starts (or replaces if `tag != 0`) a decoded stereo PCM voice (custom audio, legal MC sound,
    /// or timeline clip) with exact trim, fade, pan, gain, pitch, and looping parameters.
    pub fn play_decoded(&self, spec: DecodedPlaySpec) {
        if spec.clip.samples.is_empty() {
            return;
        }
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.try_send(AudioCommand::PlayDecoded(spec));
        }
    }

    /// Smoothly updates gain/pan/pitch on an active tagged decoded voice (e.g. 3D spatial tracking
    /// or live timeline `time_scale` / track mute changes) without restarting playback.
    pub fn update_decoded_tag(&self, tag: u64, gain_l: f32, gain_r: f32, pitch: f32) {
        if tag == AUDIO_TAG_ONESHOT {
            return;
        }
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.try_send(AudioCommand::UpdateDecodedTag {
                tag,
                gain_l,
                gain_r,
                pitch,
            });
        }
    }

    /// Stops any active decoded voice with `tag`.
    pub fn stop_tag(&self, tag: u64) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.try_send(AudioCommand::StopTag(tag));
        }
    }

    /// Immediately stops all timeline clip voices (`tag >= AUDIO_TAG_TIMELINE_BASE`).
    pub fn stop_all_timeline(&self) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.try_send(AudioCommand::StopAllTimeline);
        }
    }

    /// Stops any currently playing Browser/Inspector audition preview (`AUDIO_TAG_PREVIEW`).
    pub fn stop_preview(&self) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.try_send(AudioCommand::StopPreview);
        }
    }

    /// Switches the real-time procedural music sequencer mode (click-free crossfade).
    pub fn set_music(&self, mode: MusicMode) {
        self.music_mode.store(mode.to_u8(), Ordering::Relaxed);
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.try_send(AudioCommand::SetMusic(mode));
        }
    }

    /// Returns the currently selected background music mode.
    pub fn music(&self) -> MusicMode {
        MusicMode::from_u8(self.music_mode.load(Ordering::Relaxed))
    }

    /// Sets the master output volume, clamped to `0.0..=1.0` (default `0.75`).
    pub fn set_volume(&self, volume: f32) {
        let clamped = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            DEFAULT_VOLUME
        };
        self.volume_bits.store(clamped.to_bits(), Ordering::Relaxed);
    }

    /// Sets whether master audio output is muted (smooth zipper-free ramp).
    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
    }

    /// Returns the current master output volume in `0.0..=1.0`.
    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed))
    }

    /// Returns `true` if master audio output is muted.
    pub fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }
}

/// Pure offline synthesis helper returning mono `f32` samples in `[-1.0, 1.0]` for any [`StudioSfx`].
///
/// Uses the exact same DSP synthesis path as the real-time engine so unit tests and tools
/// can validate every sound effect deterministically without requiring audio hardware.
pub fn render_sfx_preview(sfx: StudioSfx, sample_rate: u32) -> Vec<f32> {
    if sample_rate == 0 {
        return Vec::new();
    }
    let stereo = synthesize_sfx_stereo(sfx, sample_rate);
    stereo
        .into_iter()
        .map(|[l, r]| soft_clip((l + r) * 0.5))
        .collect()
}

/// Pure offline stereo synthesis returning `[L, R]` `f32` frames for any [`StudioSfx`] (used for
/// timeline waveform generation and pitch/trim-capable playback).
pub fn render_sfx_stereo(sfx: StudioSfx, sample_rate: u32) -> Vec<[f32; 2]> {
    if sample_rate == 0 {
        return Vec::new();
    }
    synthesize_sfx_stereo(sfx, sample_rate)
}

// ============================================================================
// Device Opening & Multi-Format / Multi-Channel cpal Stream Wiring
// ============================================================================

fn open_default_audio_stream(
    volume_bits: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
    music_mode: Arc<AtomicU8>,
) -> Result<(cpal::Stream, SyncSender<AudioCommand>, u32), String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "no default output device found".to_owned())?;
    let config = device
        .default_output_config()
        .map_err(|e| format!("failed to query default output config: {e}"))?;

    let sample_rate = config.sample_rate().0.max(8_000);
    let channels = config.channels() as usize;
    if channels == 0 {
        return Err("default output device reported 0 channels".to_owned());
    }

    let bank = Arc::new(SfxBank::generate(sample_rate));
    let (tx, rx) = mpsc::sync_channel::<AudioCommand>(COMMAND_QUEUE_CAPACITY);

    let initial_vol = f32::from_bits(volume_bits.load(Ordering::Relaxed));
    let initial_muted = muted.load(Ordering::Relaxed);
    let initial_music = MusicMode::from_u8(music_mode.load(Ordering::Relaxed));

    let mut mixer = AudioMixerState::new(sample_rate, bank);
    mixer.set_target_gain(initial_vol, initial_muted);
    mixer.set_music(initial_music);

    let stream =
        build_stream_for_format(&device, &config, channels, mixer, rx, volume_bits, muted)?;

    stream
        .play()
        .map_err(|e| format!("failed to start audio output stream: {e}"))?;

    Ok((stream, tx, sample_rate))
}

/// Builds an output stream matching the hardware's native sample format, preferring low-latency
/// fixed buffering on Linux ALSA while respecting native engine periods on Windows/macOS.
fn build_stream_for_format(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    channels: usize,
    mixer: AudioMixerState,
    rx: Receiver<AudioCommand>,
    volume_bits: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
) -> Result<cpal::Stream, String> {
    let stream_config = preferred_stream_config(config);
    let fallback_config = config.config();

    let result = dispatch_typed_stream(
        device,
        config.sample_format(),
        &stream_config,
        channels,
        mixer,
        rx,
        Arc::clone(&volume_bits),
        Arc::clone(&muted),
    );

    match result {
        Ok(stream) => Ok(stream),
        Err((first_err, Some((recovered_mixer, recovered_rx))))
            if stream_config != fallback_config =>
        {
            dispatch_typed_stream(
                device,
                config.sample_format(),
                &fallback_config,
                channels,
                recovered_mixer,
                recovered_rx,
                volume_bits,
                muted,
            )
            .map_err(|(second_err, _)| {
                format!("{first_err}; fallback default buffer also failed: {second_err}")
            })
        }
        Err((err, _)) => Err(err),
    }
}

#[cfg(target_os = "linux")]
fn preferred_stream_config(config: &cpal::SupportedStreamConfig) -> cpal::StreamConfig {
    let mut sc = config.config();
    let (min, max) = match config.buffer_size() {
        cpal::SupportedBufferSize::Range { min, max } => (*min, *max),
        cpal::SupportedBufferSize::Unknown => (256, 4096),
    };
    sc.buffer_size = cpal::BufferSize::Fixed(1024_u32.clamp(min, max));
    sc
}

#[cfg(not(target_os = "linux"))]
fn preferred_stream_config(config: &cpal::SupportedStreamConfig) -> cpal::StreamConfig {
    config.config()
}

#[allow(clippy::result_large_err)]
fn dispatch_typed_stream(
    device: &cpal::Device,
    format: cpal::SampleFormat,
    stream_config: &cpal::StreamConfig,
    channels: usize,
    mixer: AudioMixerState,
    rx: Receiver<AudioCommand>,
    volume_bits: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
) -> Result<cpal::Stream, (String, Option<(AudioMixerState, Receiver<AudioCommand>)>)> {
    use cpal::SampleFormat as F;
    match format {
        F::F32 => build_typed_stream::<f32>(
            device,
            stream_config,
            channels,
            mixer,
            rx,
            volume_bits,
            muted,
        ),
        F::I16 => build_typed_stream::<i16>(
            device,
            stream_config,
            channels,
            mixer,
            rx,
            volume_bits,
            muted,
        ),
        F::U16 => build_typed_stream::<u16>(
            device,
            stream_config,
            channels,
            mixer,
            rx,
            volume_bits,
            muted,
        ),
        F::F64 => build_typed_stream::<f64>(
            device,
            stream_config,
            channels,
            mixer,
            rx,
            volume_bits,
            muted,
        ),
        F::I32 => build_typed_stream::<i32>(
            device,
            stream_config,
            channels,
            mixer,
            rx,
            volume_bits,
            muted,
        ),
        F::U32 => build_typed_stream::<u32>(
            device,
            stream_config,
            channels,
            mixer,
            rx,
            volume_bits,
            muted,
        ),
        F::I8 => build_typed_stream::<i8>(
            device,
            stream_config,
            channels,
            mixer,
            rx,
            volume_bits,
            muted,
        ),
        F::U8 => build_typed_stream::<u8>(
            device,
            stream_config,
            channels,
            mixer,
            rx,
            volume_bits,
            muted,
        ),
        other => Err((
            format!("unsupported audio sample format: {other}"),
            Some((mixer, rx)),
        )),
    }
}

#[allow(clippy::result_large_err)]
fn build_typed_stream<T>(
    device: &cpal::Device,
    stream_config: &cpal::StreamConfig,
    channels: usize,
    mut mixer: AudioMixerState,
    rx: Receiver<AudioCommand>,
    volume_bits: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
) -> Result<cpal::Stream, (String, Option<(AudioMixerState, Receiver<AudioCommand>)>)>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let err_count = Arc::new(AtomicU32::new(0));
    let err_cb = move |err: cpal::StreamError| {
        let count = err_count.fetch_add(1, Ordering::Relaxed);
        if count < 5 {
            eprintln!("[studio-audio] Output stream error: {err}");
        } else if count == 5 {
            eprintln!("[studio-audio] Further audio stream errors suppressed.");
        }
    };

    device
        .build_output_stream(
            stream_config,
            move |data: &mut [T], _info: &cpal::OutputCallbackInfo| {
                // Non-blocking drain of pending SFX / music commands.
                for _ in 0..MAX_COMMANDS_PER_CALLBACK {
                    match rx.try_recv() {
                        Ok(cmd) => mixer.handle_command(cmd),
                        Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                    }
                }

                // Lock-free atomic read of master volume and mute state.
                let vol = f32::from_bits(volume_bits.load(Ordering::Relaxed));
                let is_muted = muted.load(Ordering::Relaxed);
                mixer.set_target_gain(vol, is_muted);

                mixer.mix_interleaved(data, channels);
            },
            err_cb,
            None,
        )
        .map_err(|e| (format!("failed to build output stream: {e}"), None))
}

// ============================================================================
// Pre-Synthesized Stereo SFX Bank & Real-Time Audio Mixer State
// ============================================================================

/// Pre-synthesized stereo sample bank for every [`StudioSfx`] at the active device sample rate.
struct SfxBank {
    clips: [Vec<[f32; 2]>; StudioSfx::COUNT],
}

impl SfxBank {
    fn generate(sample_rate: u32) -> Self {
        let clips = std::array::from_fn(|idx| {
            let sfx = StudioSfx::ALL[idx];
            synthesize_sfx_stereo(sfx, sample_rate)
        });
        Self { clips }
    }

    #[inline]
    fn clip(&self, sfx: StudioSfx) -> &[[f32; 2]] {
        &self.clips[sfx.index()]
    }
}

/// Single active one-shot playback voice inside [`AudioMixerState`].
#[derive(Clone, Copy, Debug)]
struct Voice {
    active: bool,
    sfx: StudioSfx,
    pos: f32,
    step: f32,
    gain_l: f32,
    gain_r: f32,
    age: u64,
}

impl Voice {
    const fn inactive() -> Self {
        Self {
            active: false,
            sfx: StudioSfx::UiClick,
            pos: 0.0,
            step: 1.0,
            gain_l: 0.0,
            gain_r: 0.0,
            age: 0,
        }
    }
}

/// Single active decoded stereo PCM voice (custom audio file, legal MC sound, or timeline clip).
#[derive(Clone, Debug)]
struct DecodedVoice {
    clip: Option<Arc<DecodedClip>>,
    tag: u64,
    pos: f64,
    step: f64,
    trim_start: f64,
    trim_end: f64,
    fade_in_frames: f64,
    fade_out_frames: f64,
    gain_l: f32,
    gain_r: f32,
    looping: bool,
    age: u64,
}

impl DecodedVoice {
    fn inactive() -> Self {
        Self {
            clip: None,
            tag: AUDIO_TAG_ONESHOT,
            pos: 0.0,
            step: 1.0,
            trim_start: 0.0,
            trim_end: 0.0,
            fade_in_frames: 0.0,
            fade_out_frames: 0.0,
            gain_l: 0.0,
            gain_r: 0.0,
            looping: false,
            age: 0,
        }
    }
}

/// Real-time stereo mixer state combining up to [`MAX_VOICES`] SFX voices, [`MAX_DECODED_VOICES`]
/// decoded PCM voices, and the live music bus.
pub(crate) struct AudioMixerState {
    sample_rate: f64,
    bank: Arc<SfxBank>,
    voices: [Voice; MAX_VOICES],
    decoded_voices: [DecodedVoice; MAX_DECODED_VOICES],
    voice_counter: u64,
    music: MusicSequencer,
    current_gain: f32,
    target_gain: f32,
    gain_smooth_coeff: f32,
    rng: XorShift64,
}

impl AudioMixerState {
    fn new(sample_rate: u32, bank: Arc<SfxBank>) -> Self {
        let sr = sample_rate.max(8_000) as f32;
        // ~8 ms single-pole zipper-free volume/mute smoother.
        let gain_smooth_coeff = 1.0 - (-1.0 / (0.008 * sr)).exp();
        Self {
            sample_rate: f64::from(sr),
            bank,
            voices: [Voice::inactive(); MAX_VOICES],
            decoded_voices: std::array::from_fn(|_| DecodedVoice::inactive()),
            voice_counter: 0,
            music: MusicSequencer::new(sr),
            current_gain: DEFAULT_VOLUME,
            target_gain: DEFAULT_VOLUME,
            gain_smooth_coeff,
            rng: XorShift64::new(0x57AD_10A0_D10E_CAFE),
        }
    }

    fn set_target_gain(&mut self, volume: f32, muted: bool) {
        let clamped = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            DEFAULT_VOLUME
        };
        self.target_gain = if muted { 0.0 } else { clamped };
    }

    fn set_music(&mut self, mode: MusicMode) {
        self.music.set_mode(mode);
    }

    fn handle_command(&mut self, cmd: AudioCommand) {
        match cmd {
            AudioCommand::Play { sfx, gain } => self.trigger_sfx(sfx, gain),
            AudioCommand::SetMusic(mode) => self.set_music(mode),
            AudioCommand::PlayDecoded(spec) => self.trigger_decoded(spec),
            AudioCommand::UpdateDecodedTag {
                tag,
                gain_l,
                gain_r,
                pitch,
            } => {
                let p = f64::from(if pitch.is_finite() {
                    pitch.clamp(0.1, 4.0)
                } else {
                    1.0
                });
                for v in &mut self.decoded_voices {
                    if v.tag == tag
                        && let Some(clip) = &v.clip
                    {
                        v.gain_l = gain_l.clamp(0.0, 2.5);
                        v.gain_r = gain_r.clamp(0.0, 2.5);
                        v.step = (f64::from(clip.sample_rate.max(8_000)) / self.sample_rate) * p;
                    }
                }
            }
            AudioCommand::StopTag(tag) => {
                for v in &mut self.decoded_voices {
                    if v.tag == tag {
                        v.clip = None;
                    }
                }
            }
            AudioCommand::StopAllTimeline => {
                for v in &mut self.decoded_voices {
                    if v.tag >= AUDIO_TAG_TIMELINE_BASE {
                        v.clip = None;
                    }
                }
            }
            AudioCommand::StopPreview => {
                for v in &mut self.decoded_voices {
                    if v.tag == AUDIO_TAG_PREVIEW {
                        v.clip = None;
                    }
                }
            }
        }
    }

    fn trigger_decoded(&mut self, spec: DecodedPlaySpec) {
        let total_frames = spec.clip.samples.len() as f64;
        if total_frames < 1.0 {
            return;
        }
        let clip_sr = f64::from(spec.clip.sample_rate.max(8_000));
        let trim_start = (spec.trim_in_s.max(0.0) * clip_sr).clamp(0.0, total_frames - 1.0);
        let trim_end = if spec.trim_end_s > 0.0 {
            (spec.trim_end_s * clip_sr).clamp(trim_start + 1.0, total_frames)
        } else {
            total_frames
        };
        let active_len = (trim_end - trim_start).max(1.0);
        let mut start_pos = trim_start + spec.start_offset_s.max(0.0) * clip_sr;
        if spec.looping {
            let rel = (start_pos - trim_start).rem_euclid(active_len);
            start_pos = trim_start + rel;
        } else if start_pos >= trim_end {
            return;
        }

        let pitch = f64::from(if spec.pitch.is_finite() {
            spec.pitch.clamp(0.1, 4.0)
        } else {
            1.0
        });
        let step = (clip_sr / self.sample_rate) * pitch;
        let fade_in_frames = (f64::from(spec.fade_in_s.max(0.0)) * clip_sr).min(active_len * 0.5);
        let fade_out_frames = (f64::from(spec.fade_out_s.max(0.0)) * clip_sr).min(active_len * 0.5);

        // Reuse matching non-zero tag slot, else pick free slot or oldest voice.
        let mut slot: Option<usize> = None;
        if spec.tag != AUDIO_TAG_ONESHOT {
            slot = self
                .decoded_voices
                .iter()
                .position(|v| v.clip.is_some() && v.tag == spec.tag);
        }
        if slot.is_none() {
            slot = self.decoded_voices.iter().position(|v| v.clip.is_none());
        }
        let slot = slot.unwrap_or_else(|| {
            self.decoded_voices
                .iter()
                .enumerate()
                .min_by_key(|(_, v)| v.age)
                .map_or(0, |(i, _)| i)
        });

        self.voice_counter = self.voice_counter.wrapping_add(1);
        self.decoded_voices[slot] = DecodedVoice {
            clip: Some(spec.clip),
            tag: spec.tag,
            pos: start_pos,
            step,
            trim_start,
            trim_end,
            fade_in_frames,
            fade_out_frames,
            gain_l: spec.gain_l.clamp(0.0, 2.5),
            gain_r: spec.gain_r.clamp(0.0, 2.5),
            looping: spec.looping,
            age: self.voice_counter,
        };
    }

    fn trigger_sfx(&mut self, sfx: StudioSfx, gain: f32) {
        if self.bank.clip(sfx).is_empty() {
            return;
        }
        let gain = if gain.is_finite() {
            gain.clamp(0.0, 2.0)
        } else {
            1.0
        };

        // Limit excessive stacking of identical SFX to prevent comb-filtering/clipping.
        let mut same_count = 0usize;
        let mut oldest_same_idx: Option<usize> = None;
        let mut oldest_same_age = u64::MAX;

        let mut free_idx: Option<usize> = None;
        let mut oldest_any_idx = 0usize;
        let mut oldest_any_age = u64::MAX;

        for (i, v) in self.voices.iter().enumerate() {
            if !v.active {
                if free_idx.is_none() {
                    free_idx = Some(i);
                }
                continue;
            }
            if v.age < oldest_any_age {
                oldest_any_age = v.age;
                oldest_any_idx = i;
            }
            if v.sfx == sfx {
                same_count += 1;
                if v.age < oldest_same_age {
                    oldest_same_age = v.age;
                    oldest_same_idx = Some(i);
                }
            }
        }

        let slot = if same_count >= 4 {
            oldest_same_idx.unwrap_or(oldest_any_idx)
        } else {
            free_idx.unwrap_or(oldest_any_idx)
        };

        let jitter = sfx.pitch_jitter();
        let step = if jitter > 0.0 {
            1.0 + self.rng.next_bipolar() * jitter
        } else {
            1.0
        };

        // Subtle organic stereo offset (±6%) on rapid organic SFX so layers breathe naturally.
        let pan = if jitter > 0.0 {
            self.rng.next_bipolar() * 0.06
        } else {
            0.0
        };
        let gain_l = gain * (1.0 - pan).clamp(0.0, 2.0);
        let gain_r = gain * (1.0 + pan).clamp(0.0, 2.0);

        self.voice_counter = self.voice_counter.wrapping_add(1);
        self.voices[slot] = Voice {
            active: true,
            sfx,
            pos: 0.0,
            step,
            gain_l,
            gain_r,
            age: self.voice_counter,
        };
    }

    /// Advances the mixer by exactly one stereo sample frame and returns soft-clipped `(L, R)`.
    #[inline]
    fn next_stereo_frame(&mut self) -> (f32, f32) {
        let mut mix_l = 0.0_f32;
        let mut mix_r = 0.0_f32;

        // Mix active SFX voices using linear interpolation for smooth micro-pitch variation.
        for voice in &mut self.voices {
            if !voice.active {
                continue;
            }
            let clip = self.bank.clip(voice.sfx);
            let idx = voice.pos as usize;
            if idx >= clip.len() {
                voice.active = false;
                continue;
            }
            let frac = voice.pos - (idx as f32);
            let s0 = clip[idx];
            let s1 = if idx + 1 < clip.len() {
                clip[idx + 1]
            } else {
                [0.0, 0.0]
            };
            let sample_l = s0[0] + (s1[0] - s0[0]) * frac;
            let sample_r = s0[1] + (s1[1] - s0[1]) * frac;

            mix_l += sample_l * voice.gain_l;
            mix_r += sample_r * voice.gain_r;

            voice.pos += voice.step;
            if (voice.pos as usize) >= clip.len() {
                voice.active = false;
            }
        }

        // Mix decoded PCM voices (custom audio files, legal local MC sounds, timeline clips).
        for dv in &mut self.decoded_voices {
            let Some(clip) = &dv.clip else {
                continue;
            };
            let samples = &clip.samples;
            if samples.is_empty() || dv.pos >= dv.trim_end {
                if dv.looping && dv.trim_end > dv.trim_start {
                    let span = dv.trim_end - dv.trim_start;
                    dv.pos = dv.trim_start + (dv.pos - dv.trim_start).rem_euclid(span);
                } else {
                    dv.clip = None;
                    continue;
                }
            }
            let idx = (dv.pos as usize).min(samples.len().saturating_sub(1));
            let frac = (dv.pos - idx as f64) as f32;
            let s0 = samples[idx];
            let s1 = if idx + 1 < samples.len() {
                samples[idx + 1]
            } else {
                s0
            };
            let sample_l = s0[0] + (s1[0] - s0[0]) * frac;
            let sample_r = s0[1] + (s1[1] - s0[1]) * frac;

            let mut env = 1.0_f32;
            if dv.fade_in_frames > 0.0 {
                let into = (dv.pos - dv.trim_start).max(0.0);
                if into < dv.fade_in_frames {
                    env *= (into / dv.fade_in_frames) as f32;
                }
            }
            if dv.fade_out_frames > 0.0 && !dv.looping {
                let rem = (dv.trim_end - dv.pos).max(0.0);
                if rem < dv.fade_out_frames {
                    env *= (rem / dv.fade_out_frames) as f32;
                }
            }

            mix_l += sample_l * dv.gain_l * env;
            mix_r += sample_r * dv.gain_r * env;

            dv.pos += dv.step;
            if dv.pos >= dv.trim_end {
                if dv.looping && dv.trim_end > dv.trim_start {
                    let span = dv.trim_end - dv.trim_start;
                    dv.pos = dv.trim_start + (dv.pos - dv.trim_start).rem_euclid(span);
                } else {
                    dv.clip = None;
                }
            }
        }

        // Mix real-time procedural music bus underneath SFX.
        let (music_l, music_r) = self.music.next_frame();
        mix_l += music_l;
        mix_r += music_r;

        // Smooth master volume / mute gain ramp.
        self.current_gain += (self.target_gain - self.current_gain) * self.gain_smooth_coeff;
        if self.current_gain < 1.0e-6 && self.target_gain == 0.0 {
            self.current_gain = 0.0;
        }

        let out_l = soft_clip(mix_l * self.current_gain);
        let out_r = soft_clip(mix_r * self.current_gain);
        (out_l, out_r)
    }

    /// Renders interleaved output frames for arbitrary channel counts (`1`, `2`, `4`, `6`, `8`, ...).
    ///
    /// - `channels == 1`: downmixes stereo cleanly to mono `(L + R) * 0.5`.
    /// - `channels >= 2`: writes stereo `L` to channel `0`, `R` to channel `1`, and exact
    ///   sample-format equilibrium silence (`T::from_sample(0.0)`) to channels `2..channels`.
    pub(crate) fn mix_interleaved<T>(&mut self, output: &mut [T], channels: usize)
    where
        T: cpal::SizedSample + cpal::FromSample<f32>,
    {
        if channels == 0 || output.is_empty() {
            return;
        }

        let silence = T::from_sample(0.0_f32);
        let mut chunks = output.chunks_exact_mut(channels);

        if channels == 1 {
            for frame in chunks.by_ref() {
                let (l, r) = self.next_stereo_frame();
                let mono = ((l + r) * 0.5).clamp(-1.0, 1.0);
                frame[0] = T::from_sample(mono);
            }
        } else {
            for frame in chunks.by_ref() {
                let (l, r) = self.next_stereo_frame();
                frame[0] = T::from_sample(l);
                frame[1] = T::from_sample(r);
                for ch in &mut frame[2..] {
                    *ch = silence;
                }
            }
        }

        for tail in chunks.into_remainder() {
            *tail = silence;
        }
    }
}

// ============================================================================
// Pure-Rust DSP Building Blocks
// ============================================================================

/// Deterministic XorShift64 PRNG for zero-dependency white noise and micro-variation.
#[derive(Clone, Copy, Debug)]
struct XorShift64 {
    state: u64,
}

impl XorShift64 {
    const fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }

    #[inline]
    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    /// Uniform float in `[-1.0, 1.0]`.
    #[inline]
    fn next_bipolar(&mut self) -> f32 {
        let bits = (self.next_u64() >> 40) as u32;
        let unit = (bits as f32) * (1.0 / 16_777_216.0);
        unit * 2.0 - 1.0
    }
}

/// Smooth C1-continuous soft-knee `tanh` master limiter guaranteeing output in `[-1.0, 1.0]`.
///
/// Signals with `|x| <= 0.68` pass with 100% linear transparency; peaks above `0.68` saturate
/// smoothly into `(-1.0, 1.0)` without hard-clipping artifacts.
#[inline]
fn soft_clip(x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    const KNEE: f32 = 0.68;
    const HEADROOM: f32 = 1.0 - KNEE;
    let ax = x.abs();
    if ax <= KNEE {
        x
    } else {
        let excess = (ax - KNEE) / HEADROOM;
        let limited = KNEE + HEADROOM * excess.tanh();
        limited.copysign(x).clamp(-1.0, 1.0)
    }
}

#[inline]
fn midi_to_hz(midi: f32) -> f32 {
    440.0 * 2.0_f32.powf((midi - 69.0) / 12.0)
}

#[inline]
fn poly_blep(t: f32, dt: f32) -> f32 {
    if dt <= 0.0 {
        return 0.0;
    }
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

/// Band-limited PolyBLEP sawtooth wave for phase `p` in `[0.0, 1.0)`.
#[inline]
fn blep_saw(p: f32, dt: f32) -> f32 {
    let naive = 2.0 * p - 1.0;
    naive - poly_blep(p, dt)
}

/// Band-limited PolyBLEP square/pulse wave for phase `p` in `[0.0, 1.0)`.
#[inline]
fn blep_pulse(p: f32, dt: f32, duty: f32) -> f32 {
    let naive = if p < duty { 1.0 } else { -1.0 };
    let shifted = (p + 1.0 - duty).fract();
    naive + poly_blep(p, dt) - poly_blep(shifted, dt)
}

/// Clean triangle wave for phase `p` in `[0.0, 1.0)`.
#[inline]
fn tri_wave(p: f32) -> f32 {
    1.0 - 4.0 * (p - 0.5).abs()
}

/// Smooth attack/decay envelope with linear attack and exponential decay.
#[inline]
fn ad_env(t: f32, attack: f32, decay: f32) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    let a = if attack > 1.0e-5 && t < attack {
        t / attack
    } else {
        1.0
    };
    let d = if t > attack && decay > 1.0e-5 {
        (-((t - attack) / decay)).exp()
    } else if t <= attack {
        1.0
    } else {
        0.0
    };
    a * d
}

/// Simple one-pole low-pass filter.
#[derive(Clone, Copy, Debug)]
struct OnePoleLp {
    y: f32,
}

impl OnePoleLp {
    const fn new() -> Self {
        Self { y: 0.0 }
    }

    #[inline]
    fn process(&mut self, x: f32, cutoff_hz: f32, sample_rate: f32) -> f32 {
        let fc = cutoff_hz.clamp(10.0, sample_rate * 0.44);
        let alpha = 1.0 - (-TAU * fc / sample_rate).exp();
        self.y += alpha * (x - self.y);
        self.y
    }
}

/// Simple one-pole high-pass filter.
#[derive(Clone, Copy, Debug)]
struct OnePoleHp {
    prev_x: f32,
    y: f32,
}

impl OnePoleHp {
    const fn new() -> Self {
        Self {
            prev_x: 0.0,
            y: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f32, cutoff_hz: f32, sample_rate: f32) -> f32 {
        let fc = cutoff_hz.clamp(10.0, sample_rate * 0.44);
        let rc = 1.0 / (TAU * fc);
        let dt = 1.0 / sample_rate;
        let alpha = rc / (rc + dt);
        self.y = alpha * (self.y + x - self.prev_x);
        self.prev_x = x;
        self.y
    }
}

/// Stable Chamberlin state-variable filter providing simultaneous LP / BP / HP outputs.
#[derive(Clone, Copy, Debug)]
struct SvfFilter {
    low: f32,
    band: f32,
}

impl SvfFilter {
    const fn new() -> Self {
        Self {
            low: 0.0,
            band: 0.0,
        }
    }

    /// Processes one sample and returns `(lowpass, bandpass, highpass)`.
    #[inline]
    fn process(&mut self, x: f32, cutoff_hz: f32, q: f32, sample_rate: f32) -> (f32, f32, f32) {
        let fc = cutoff_hz.clamp(20.0, sample_rate * 0.30);
        let f = (2.0 * (std::f32::consts::PI * fc / sample_rate).sin()).clamp(0.001, 1.55);
        let damp = (1.0 / q.clamp(0.5, 12.0)).clamp(0.08, 2.0);
        let high = x - self.low - damp * self.band;
        self.band = (self.band + f * high).clamp(-8.0, 8.0);
        self.low = (self.low + f * self.band).clamp(-8.0, 8.0);
        (self.low, self.band, high)
    }
}

/// Applies tiny click-free fade-in (first 1ms) and fade-out (last 6ms) to a synthesized clip.
fn polish_clip_edges(buf: &mut [[f32; 2]], sample_rate: f32) {
    let n = buf.len();
    if n == 0 {
        return;
    }
    let fade_in = ((sample_rate * 0.0012) as usize).min(n / 4);
    for (i, frame) in buf.iter_mut().take(fade_in).enumerate() {
        let g = (i as f32) / (fade_in.max(1) as f32);
        frame[0] *= g;
        frame[1] *= g;
    }
    let fade_out = ((sample_rate * 0.008) as usize).min(n / 3).max(1);
    for i in 0..fade_out {
        let idx = n - 1 - i;
        let g = (i as f32) / (fade_out as f32);
        buf[idx][0] *= g;
        buf[idx][1] *= g;
    }
    for frame in buf.iter_mut() {
        frame[0] = soft_clip(frame[0]);
        frame[1] = soft_clip(frame[1]);
    }
}

// ============================================================================
// Procedural Stereo SFX Synthesizer (All 37 StudioSfx Variants)
// ============================================================================

fn synthesize_sfx_stereo(sfx: StudioSfx, sample_rate: u32) -> Vec<[f32; 2]> {
    let sr = sample_rate.max(8_000) as f32;
    let mut buf = match sfx {
        // Editor / UI / Narrative
        StudioSfx::UiClick => synth_ui_click(sr),
        StudioSfx::BlockPlace => synth_block_place(sr),
        StudioSfx::BlockBreak => synth_block_break(sr),
        StudioSfx::TriggerChime => synth_trigger_chime(sr),
        StudioSfx::DialogueBlip => synth_dialogue_blip(sr),
        StudioSfx::DialogueConfirm => synth_dialogue_confirm(sr),

        // Minecraft Surfer
        StudioSfx::CoinPickup => synth_coin_pickup(sr),
        StudioSfx::LaneSwipe => synth_lane_swipe(sr),
        StudioSfx::Jump => synth_jump(sr),
        StudioSfx::DuckSlide => synth_duck_slide(sr),
        StudioSfx::WardenRoar => synth_warden_roar(sr),
        StudioSfx::StartleSting => synth_startle_sting(sr),
        StudioSfx::StumbleCrash => synth_stumble_crash(sr),
        StudioSfx::BustedAlarm => synth_busted_alarm(sr),

        // DOOMCRAFT: Deep Dark
        StudioSfx::DoomChainsaw => synth_doom_chainsaw(sr),
        StudioSfx::DoomShotgun => synth_doom_shotgun(sr),
        StudioSfx::DoomPlasma => synth_doom_plasma(sr),
        StudioSfx::DoomBfg => synth_doom_bfg(sr),
        StudioSfx::DoomEnemyHit => synth_doom_enemy_hit(sr),
        StudioSfx::DoomZombieDie => synth_doom_zombie_die(sr),
        StudioSfx::DoomSkeletonDie => synth_doom_skeleton_die(sr),
        StudioSfx::DoomCreeperHiss => synth_doom_creeper_hiss(sr),
        StudioSfx::DoomCreeperExplode => synth_doom_creeper_explode(sr),
        StudioSfx::DoomWardenRoar => synth_doom_warden_roar(sr),
        StudioSfx::DoomPickup => synth_doom_pickup(sr),
        StudioSfx::DoomPlayerHurt => synth_doom_player_hurt(sr),
        StudioSfx::DoomPlayerDie => synth_doom_player_die(sr),
        StudioSfx::DoomVictory => synth_doom_victory(sr),

        // Cozy Fishing, Typewriter & Physics
        StudioSfx::TypewriterTick => synth_typewriter_tick(sr),
        StudioSfx::FishCast => synth_fish_cast(sr),
        StudioSfx::WaterSplash => synth_water_splash(sr),
        StudioSfx::FishBite => synth_fish_bite(sr),
        StudioSfx::ReelClick => synth_reel_click(sr),
        StudioSfx::CatchFanfare => synth_catch_fanfare(sr),
        StudioSfx::FishEscaped => synth_fish_escaped(sr),
        StudioSfx::RowOar => synth_row_oar(sr),
        StudioSfx::PhysicsThud => synth_physics_thud(sr),
        StudioSfx::BoxPickup => synth_box_pickup(sr),
        StudioSfx::BoxPlace => synth_box_place(sr),
        StudioSfx::FlashlightClick => synth_flashlight_click(sr),
        StudioSfx::HorrorCreak => synth_horror_creak(sr),
        StudioSfx::HorrorThud => synth_horror_thud(sr),
        StudioSfx::HorrorHeartbeat => synth_horror_heartbeat(sr),
        StudioSfx::HorrorGlitch => synth_horror_glitch(sr),
        StudioSfx::HorrorJumpscare => synth_horror_jumpscare(sr),
    };
    polish_clip_edges(&mut buf, sr);
    buf
}

fn alloc_frames(sr: f32, duration_sec: f32) -> Vec<[f32; 2]> {
    let frames = ((sr * duration_sec).round() as usize).max(64);
    vec![[0.0, 0.0]; frames]
}

// --- Editor / UI / Narrative ------------------------------------------------

fn synth_ui_click(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.032);
    let mut rng = XorShift64::new(0x1001);
    let mut hp = OnePoleHp::new();
    let mut phase = 0.0_f32;
    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let freq = 2300.0 * (-t * 140.0).exp() + 860.0;
        phase += TAU * freq / sr;
        let pop = phase.sin() * (-t * 160.0).exp() * 0.55;
        let tick = hp.process(rng.next_bipolar(), 2600.0, sr) * (-t * 420.0).exp() * 0.40;
        let s = (pop + tick) * 0.72;
        *frame = [s, s];
    }
    out
}

fn synth_block_place(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.12);
    let mut rng = XorShift64::new(0x1002);
    let mut svf = SvfFilter::new();
    let mut body_ph = 0.0_f32;
    let mut knock_ph = 0.0_f32;
    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let body_hz = 250.0 * (-t * 36.0).exp() + 95.0;
        body_ph += TAU * body_hz / sr;
        knock_ph += TAU * 470.0 / sr;

        let body = body_ph.sin() * ad_env(t, 0.002, 0.036) * 0.78;
        let wood = knock_ph.sin() * ad_env(t, 0.001, 0.018) * 0.34;
        let (_, grit, _) = svf.process(rng.next_bipolar(), 1450.0, 1.8, sr);
        let transient = grit * ad_env(t, 0.001, 0.015) * 0.45;
        let s = (body + wood + transient) * 0.80;
        *frame = [s * 0.98, s * 1.02];
    }
    out
}

fn synth_block_break(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.18);
    let mut rng = XorShift64::new(0x1003);
    let mut svf1 = SvfFilter::new();
    let mut svf2 = SvfFilter::new();
    let mut thump_ph = 0.0_f32;
    let grains: [(f32, f32, f32, f32); 4] = [
        (0.000, 2100.0, 0.85, -0.20),
        (0.028, 1550.0, 0.70, 0.25),
        (0.062, 2900.0, 0.55, -0.15),
        (0.102, 1850.0, 0.38, 0.18),
    ];

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let thump_hz = 195.0 * (-t * 28.0).exp() + 68.0;
        thump_ph += TAU * thump_hz / sr;
        let thump = thump_ph.sin() * ad_env(t, 0.002, 0.045) * 0.55;

        let n = rng.next_bipolar();
        let (_, bp_hi, _) = svf1.process(n, 2350.0, 2.2, sr);
        let (_, bp_mid, _) = svf2.process(rng.next_bipolar(), 1300.0, 1.8, sr);

        let mut l = thump;
        let mut r = thump;
        for &(onset, hz, amp, pan) in &grains {
            let dt = t - onset;
            if dt >= 0.0 {
                let env = ad_env(dt, 0.0015, 0.022) * amp;
                let crack = if hz > 2000.0 { bp_hi } else { bp_mid } * env;
                let stone_ping =
                    (TAU * (hz * 0.45) * dt).sin() * ad_env(dt, 0.001, 0.012) * amp * 0.25;
                let g = crack + stone_ping;
                l += g * (1.0 - pan);
                r += g * (1.0 + pan);
            }
        }
        *frame = [l * 0.78, r * 0.78];
    }
    out
}

fn synth_trigger_chime(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.62);
    // Ethereal C-major9 pentatonic bell sparkle: C6, E6, G6, B6, D7
    let notes: [(f32, f32, f32); 5] = [
        (0.000, midi_to_hz(84.0), -0.35),
        (0.055, midi_to_hz(88.0), 0.30),
        (0.110, midi_to_hz(91.0), -0.25),
        (0.165, midi_to_hz(95.0), 0.35),
        (0.220, midi_to_hz(98.0), 0.00),
    ];

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let mut l = 0.0_f32;
        let mut r = 0.0_f32;
        for &(onset, hz, pan) in &notes {
            let dt = t - onset;
            if dt >= 0.0 {
                let env = ad_env(dt, 0.004, 0.16);
                let mod_env = (-dt * 14.0).exp();
                let fm = (TAU * hz * 2.0 * dt).sin() * 1.15 * mod_env;
                let bell = (TAU * hz * dt + fm).sin() * 0.65
                    + (TAU * hz * 2.756 * dt).sin() * 0.18 * mod_env;
                let s = bell * env * 0.30;
                l += s * (1.0 - pan);
                r += s * (1.0 + pan);
            }
        }
        *frame = [l, r];
    }
    out
}

fn synth_dialogue_blip(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.046);
    let mut lp = OnePoleLp::new();
    let mut phase = 0.0_f32;
    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let hz = 530.0 + 95.0 * (t / 0.046).min(1.0);
        let dt = hz / sr;
        phase = (phase + dt).fract();
        let raw = tri_wave(phase) * 0.65 + blep_pulse(phase, dt, 0.35) * 0.35;
        let filtered = lp.process(raw, 1950.0, sr);
        let env = ad_env(t, 0.004, 0.018);
        let s = filtered * env * 0.50;
        *frame = [s, s];
    }
    out
}

fn synth_dialogue_confirm(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.25);
    // Warm rising perfect fifth: G5 -> D6
    let notes: [(f32, f32, f32); 2] = [
        (0.000, midi_to_hz(79.0), -0.15),
        (0.068, midi_to_hz(86.0), 0.15),
    ];
    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let mut l = 0.0_f32;
        let mut r = 0.0_f32;
        for &(onset, hz, pan) in &notes {
            let dt = t - onset;
            if dt >= 0.0 {
                let env = ad_env(dt, 0.003, 0.075);
                let tone = (TAU * hz * dt).sin() * 0.72
                    + (TAU * hz * 2.0 * dt).sin() * 0.22 * (-dt * 18.0).exp()
                    + (TAU * hz * 3.0 * dt).sin() * 0.08 * (-dt * 28.0).exp();
                let s = tone * env * 0.48;
                l += s * (1.0 - pan);
                r += s * (1.0 + pan);
            }
        }
        *frame = [l, r];
    }
    out
}

// --- Minecraft Surfer -------------------------------------------------------

fn synth_coin_pickup(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.30);
    // Iconic bright arcade ascending gold arpeggio: B5 -> E6!
    let b5 = midi_to_hz(83.0); // 987.77 Hz
    let e6 = midi_to_hz(88.0); // 1318.51 Hz
    let mut ph1 = 0.0_f32;
    let mut ph2 = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let mut l = 0.0_f32;
        let mut r = 0.0_f32;

        // Note 1: B5 crisp arcade chime (0.00s..0.095s)
        if t < 0.11 {
            let dt1 = b5 / sr;
            ph1 = (ph1 + dt1).fract();
            let env1 = ad_env(t, 0.002, 0.048)
                * if t > 0.072 {
                    (-((t - 0.072) * 55.0)).exp()
                } else {
                    1.0
                };
            let tone1 = blep_pulse(ph1, dt1, 0.5) * 0.42
                + (TAU * ph1).sin() * 0.45
                + (TAU * b5 * 2.0 * t).sin() * 0.18 * (-t * 24.0).exp();
            l += tone1 * env1 * 0.56;
            r += tone1 * env1 * 0.50;
        }

        // Note 2: E6 gleaming sustained gold sparkle (0.068s..0.30s)
        let t2 = t - 0.068;
        if t2 >= 0.0 {
            let dt2 = e6 / sr;
            ph2 = (ph2 + dt2).fract();
            let env2 = ad_env(t2, 0.002, 0.095);
            let shimmer = 1.0 + 0.08 * (TAU * 18.0 * t2).sin();
            let tone2 = blep_pulse(ph2, dt2, 0.5) * 0.38
                + (TAU * ph2).sin() * 0.48
                + (TAU * e6 * 2.0 * t2).sin() * 0.24 * (-t2 * 15.0).exp()
                + (TAU * e6 * 3.0 * t2).sin() * 0.10 * (-t2 * 24.0).exp();
            l += tone2 * env2 * shimmer * 0.56;
            r += tone2 * env2 * shimmer * 0.62;
        }

        *frame = [l, r];
    }
    out
}

fn synth_lane_swipe(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.14);
    let mut rng = XorShift64::new(0x2002);
    let mut svf = SvfFilter::new();
    let mut tone_ph = 0.0_f32;
    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let u = (t / 0.14).clamp(0.0, 1.0);
        let bell = (std::f32::consts::PI * u).sin();
        let cutoff = 520.0 + 2400.0 * bell;
        let (_, bp, _) = svf.process(rng.next_bipolar(), cutoff, 2.6, sr);
        tone_ph += TAU * (280.0 + 460.0 * bell) / sr;
        let body = tone_ph.sin() * 0.18 * bell;
        let s = (bp * 0.72 + body) * bell;
        let pan = -0.35 + 0.70 * u;
        *frame = [s * (1.0 - pan) * 0.65, s * (1.0 + pan) * 0.65];
    }
    out
}

fn synth_jump(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.21);
    let mut rng = XorShift64::new(0x2003);
    let mut svf = SvfFilter::new();
    let mut ph = 0.0_f32;
    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let u = (t / 0.21).clamp(0.0, 1.0);
        let hz = 200.0 + 490.0 * (1.0 - (-u * 4.5).exp());
        let dt = hz / sr;
        ph = (ph + dt).fract();
        let spring = tri_wave(ph) * 0.62 + (TAU * ph).sin() * 0.42;
        let (_, air, _) = svf.process(rng.next_bipolar(), 900.0 + 1600.0 * u, 1.5, sr);
        let env = ad_env(t, 0.004, 0.085);
        let s = (spring * 0.72 + air * 0.22 * (-t * 18.0).exp()) * env;
        *frame = [s, s];
    }
    out
}

fn synth_duck_slide(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.23);
    let mut rng = XorShift64::new(0x2004);
    let mut svf = SvfFilter::new();
    let mut ph = 0.0_f32;
    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let u = (t / 0.23).clamp(0.0, 1.0);
        let hz = 240.0 * (-u * 2.2).exp() + 85.0;
        ph += TAU * hz / sr;
        let cutoff = 1650.0 * (-u * 2.5).exp() + 260.0;
        let (_, scrape, _) = svf.process(rng.next_bipolar(), cutoff, 1.9, sr);
        let env = ad_env(t, 0.006, 0.095);
        let s = (ph.sin() * 0.40 + scrape * 0.65) * env * 0.82;
        *frame = [s * 0.96, s * 1.04];
    }
    out
}

fn synth_warden_roar(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.78);
    let mut rng = XorShift64::new(0x2005);
    let mut svf_l = SvfFilter::new();
    let mut svf_r = SvfFilter::new();
    let mut car_ph = 0.0_f32;
    let mut mod_ph = 0.0_f32;
    let mut sculk_l_ph = 0.0_f32;
    let mut sculk_r_ph = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let u = (t / 0.78).clamp(0.0, 1.0);
        let env = ad_env(t, 0.045, 0.34) * (1.0 - 0.12 * (TAU * 9.0 * t).sin());

        // Massive dark sub-bass FM growl
        let car_hz = 84.0 * (-u * 1.35).exp() + 40.0;
        let mod_hz = 31.0 * (-u * 0.9).exp() + 17.0;
        car_ph += TAU * car_hz / sr;
        mod_ph += TAU * mod_hz / sr;
        let fm_idx = 2.6 * (1.0 - 0.45 * u);
        let growl = (car_ph + fm_idx * mod_ph.sin()).sin();
        let sub = (car_ph * 0.5).sin() * 0.55;

        // Eerie sculk resonant overtones (detuned stereo choir shimmer)
        let vib = 1.0 + 0.03 * (TAU * 6.5 * t).sin();
        sculk_l_ph += TAU * (308.0 * vib) / sr;
        sculk_r_ph += TAU * (314.0 / vib) / sr;
        let sculk_l =
            (sculk_l_ph.sin() + 0.45 * (sculk_l_ph * 2.02).sin()) * 0.24 * (-u * 1.2).exp();
        let sculk_r =
            (sculk_r_ph.sin() + 0.45 * (sculk_r_ph * 1.98).sin()) * 0.24 * (-u * 1.2).exp();

        // Dark breath roar
        let (nl, bpl, _) = svf_l.process(rng.next_bipolar(), 460.0 - 220.0 * u, 2.2, sr);
        let (nr, bpr, _) = svf_r.process(rng.next_bipolar(), 500.0 - 240.0 * u, 2.2, sr);

        let l = (growl * 0.62 + sub + sculk_l + (nl * 0.35 + bpl * 0.25)) * env;
        let r = (growl * 0.62 + sub + sculk_r + (nr * 0.35 + bpr * 0.25)) * env;
        *frame = [l * 0.85, r * 0.85];
    }
    out
}

fn synth_startle_sting(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.36);
    // Dramatic sharp "!" alert chord sting: piercing diminished-tension stab (E5 + Bb5 + E6 + F6)
    let base_freqs = [
        midi_to_hz(76.0),
        midi_to_hz(82.0),
        midi_to_hz(88.0),
        midi_to_hz(89.0),
    ];
    let mut phases = [0.0_f32; 4];
    let mut lp = OnePoleLp::new();

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        // Dramatic fast upward pitch scoop into the "!" sting
        let scoop = 1.0 - 0.14 * (-t * 95.0).exp();
        let vib = 1.0 + 0.012 * (TAU * 26.0 * t).sin();
        let mut chord_l = 0.0_f32;
        let mut chord_r = 0.0_f32;

        for (k, &hz) in base_freqs.iter().enumerate() {
            let f = hz * scoop * vib;
            let dt = f / sr;
            phases[k] = (phases[k] + dt).fract();
            let s = blep_saw(phases[k], dt) * 0.55 + blep_pulse(phases[k], dt, 0.3) * 0.45;
            let pan = if k.is_multiple_of(2) { -0.28 } else { 0.28 };
            chord_l += s * (1.0 - pan);
            chord_r += s * (1.0 + pan);
        }

        let env = ad_env(t, 0.002, 0.115);
        let impact =
            (TAU * (240.0 * (-t * 40.0).exp() + 90.0) * t).sin() * ad_env(t, 0.001, 0.03) * 0.50;
        let bright_l = lp.process(chord_l * 0.30, 5200.0 * (-t * 4.5).exp() + 1400.0, sr);
        let bright_r = chord_r * 0.28;
        *frame = [(bright_l + impact) * env, (bright_r + impact) * env];
    }
    out
}

fn synth_stumble_crash(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.34);
    let mut rng = XorShift64::new(0x2007);
    let mut svf = SvfFilter::new();
    let mut thud_ph = 0.0_f32;
    let rattles: [(f32, f32, f32); 4] = [
        (0.000, 540.0, -0.20),
        (0.048, 890.0, 0.28),
        (0.102, 1380.0, -0.30),
        (0.165, 760.0, 0.22),
    ];

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let thud_hz = 150.0 * (-t * 24.0).exp() + 42.0;
        thud_ph += TAU * thud_hz / sr;
        let thud = (thud_ph.sin() * 1.4).tanh() * ad_env(t, 0.002, 0.085) * 0.78;
        let (_, crunch, _) = svf.process(
            rng.next_bipolar(),
            1100.0 * (-t * 6.0).exp() + 350.0,
            1.4,
            sr,
        );
        let base_crunch = crunch * ad_env(t, 0.002, 0.065) * 0.52;

        let mut l = thud + base_crunch;
        let mut r = thud + base_crunch;

        for &(onset, hz, pan) in &rattles {
            let dt = t - onset;
            if dt >= 0.0 {
                let e = ad_env(dt, 0.001, 0.032) * 0.30;
                let metal = (TAU * hz * dt).sin() * 0.6 + (TAU * hz * 1.63 * dt).sin() * 0.4;
                l += metal * e * (1.0 - pan);
                r += metal * e * (1.0 + pan);
            }
        }
        *frame = [l * 0.80, r * 0.80];
    }
    out
}

fn synth_busted_alarm(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.76);
    let mut lp = OnePoleLp::new();
    let mut boom_ph = 0.0_f32;
    let mut siren_ph = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        // Deep impact boom at t = 0
        let boom_hz = 125.0 * (-t * 16.0).exp() + 34.0;
        boom_ph += TAU * boom_hz / sr;
        let boom = (boom_ph.sin() * 1.6).tanh() * ad_env(t, 0.002, 0.16) * 0.72;

        // Ominous alternating two-tone siren (G4 <-> Eb4)
        let cycle = ((t * 5.2) as usize) % 2;
        let target_hz = if cycle == 0 {
            midi_to_hz(67.0) // G4 = 392 Hz
        } else {
            midi_to_hz(63.0) // Eb4 = 311.13 Hz
        };
        let dt = target_hz / sr;
        siren_ph = (siren_ph + dt).fract();
        let raw_siren = blep_saw(siren_ph, dt) * 0.55 + blep_pulse(siren_ph, dt, 0.45) * 0.45;
        let siren = lp.process(raw_siren, 1850.0, sr);
        let siren_env = ad_env(t, 0.015, 0.34);
        let pan = if cycle == 0 { -0.22 } else { 0.22 };

        let l = boom + siren * siren_env * 0.44 * (1.0 - pan);
        let r = boom + siren * siren_env * 0.44 * (1.0 + pan);
        *frame = [l * 0.85, r * 0.85];
    }
    out
}

// --- DOOMCRAFT: Deep Dark (Classic DOOM FPS) --------------------------------

fn synth_doom_chainsaw(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.40);
    let mut rng = XorShift64::new(0x3001);
    let mut svf = SvfFilter::new();
    let mut ph1 = 0.0_f32;
    let mut ph2 = 0.0_f32;
    let mut bite_ph = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let u = (t / 0.40).clamp(0.0, 1.0);
        // Gritty chainsaw rev curve: quick rev up, peak snarl, settle down
        let rev = 68.0 + 48.0 * (std::f32::consts::PI * u.powf(0.65)).sin();
        let dt1 = rev / sr;
        let dt2 = (rev * 1.018) / sr;
        ph1 = (ph1 + dt1).fract();
        ph2 = (ph2 + dt2).fract();
        bite_ph += TAU * (rev * 0.5) / sr;

        let saw = blep_saw(ph1, dt1) + 0.85 * blep_saw(ph2, dt2);
        let chop = 0.65 + 0.35 * (TAU * 34.0 * t).sin();
        let driven = (saw * 2.4 * chop).tanh();

        let (_, metal, _) = svf.process(
            rng.next_bipolar(),
            2400.0 + 900.0 * (TAU * 22.0 * t).sin(),
            3.2,
            sr,
        );
        let ring = metal * (0.5 + 0.5 * bite_ph.sin()) * 0.48;

        let env = ad_env(t, 0.012, 0.24) * (1.0 - (u * u * u) * 0.65);
        let l = (driven * 0.68 + ring * 0.92) * env;
        let r = (driven * 0.68 - ring * 0.72) * env;
        *frame = [l * 0.82, r * 0.82];
    }
    out
}

fn synth_doom_shotgun(sr: f32) -> Vec<[f32; 2]> {
    // Iconic chunky DOOM shotgun:
    //  0.00s: Massive sub-bass thump + layered bandpass blast + barrel ring
    // +0.26s: Crisp pump-action CHICK (slide back)
    // +0.40s: Crisp pump-action CHACK (slide forward/lock)
    let mut out = alloc_frames(sr, 0.58);
    let mut rng = XorShift64::new(0x3002);
    let mut svf_chest = SvfFilter::new();
    let mut svf_crack = SvfFilter::new();
    let mut svf_pump1 = SvfFilter::new();
    let mut svf_pump2 = SvfFilter::new();
    let mut sub_ph = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;

        // 1. Massive low sub-bass thump (160 Hz -> 36 Hz)
        let sub_hz = 124.0 * (-t * 36.0).exp() + 36.0;
        sub_ph += TAU * sub_hz / sr;
        let sub = (sub_ph.sin() * 2.1).tanh() * ad_env(t, 0.001, 0.072) * 0.88;

        // 2. Layered dual-bandpass shotgun blast
        let n1 = rng.next_bipolar();
        let n2 = rng.next_bipolar();
        let (_, chest, _) = svf_chest.process(n1, 680.0 * (-t * 5.0).exp() + 220.0, 1.1, sr);
        let (_, crack, _) = svf_crack.process(n2, 2400.0 * (-t * 6.5).exp() + 650.0, 1.3, sr);
        let blast_l =
            chest * ad_env(t, 0.001, 0.115) * 0.85 + crack * ad_env(t, 0.0008, 0.075) * 0.72;
        let blast_r =
            chest * ad_env(t, 0.001, 0.115) * 0.80 + crack * ad_env(t, 0.0008, 0.078) * 0.78;

        // Short metallic barrel ping
        let barrel = (TAU * 1120.0 * t).sin() * ad_env(t, 0.001, 0.025) * 0.18;

        // 3. Pump-action clack #1 at +0.26s ("CHICK" — pull back)
        let mut pump_l = 0.0_f32;
        let mut pump_r = 0.0_f32;
        let t_p1 = t - 0.260;
        if (0.0..0.095).contains(&t_p1) {
            let (_, click1, _) = svf_pump1.process(rng.next_bipolar(), 2650.0, 3.6, sr);
            let tube1 = (TAU * 940.0 * t_p1).sin() * 0.35 + (TAU * 2180.0 * t_p1).sin() * 0.25;
            let e1 = ad_env(t_p1, 0.0015, 0.017);
            let s1 = (click1 * 0.85 + tube1 * 0.55) * e1 * 0.72;
            pump_l += s1 * 1.08;
            pump_r += s1 * 0.92;
        }

        // 4. Pump-action clack #2 at +0.40s ("CHACK" — lock forward)
        let t_p2 = t - 0.400;
        if (0.0..0.11).contains(&t_p2) {
            let (_, click2, _) = svf_pump2.process(rng.next_bipolar(), 3300.0, 4.0, sr);
            let bolt2 = (TAU * 1280.0 * t_p2).sin() * 0.38 + (TAU * 2760.0 * t_p2).sin() * 0.28;
            let e2 = ad_env(t_p2, 0.001, 0.019);
            let s2 = (click2 * 0.90 + bolt2 * 0.62) * e2 * 0.78;
            pump_l += s2 * 0.92;
            pump_r += s2 * 1.08;
        }

        let l = sub + blast_l + barrel + pump_l;
        let r = sub + blast_r + barrel + pump_r;
        *frame = [l * 0.84, r * 0.84];
    }
    out
}

fn synth_doom_plasma(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.20);
    let mut rng = XorShift64::new(0x3003);
    let mut hp = OnePoleHp::new();
    let mut car_ph = 0.0_f32;
    let mut mod_ph = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let car_hz = 1750.0 * (-t * 20.0).exp() + 210.0;
        let mod_hz = 460.0 * (-t * 14.0).exp() + 140.0;
        car_ph += TAU * car_hz / sr;
        mod_ph += TAU * mod_hz / sr;

        let fm_idx = 3.2 * (-t * 9.0).exp() + 0.5;
        let pew = (car_ph + fm_idx * mod_ph.sin()).sin();
        let sizzle = hp.process(rng.next_bipolar(), 3600.0, sr) * ad_env(t, 0.001, 0.04) * 0.32;
        let env = ad_env(t, 0.0015, 0.068);
        let l = (pew * 0.76 + sizzle) * env;
        let r = (pew * 0.76 - sizzle * 0.85) * env;
        *frame = [l * 0.85, r * 0.85];
    }
    out
}

fn synth_doom_bfg(sr: f32) -> Vec<[f32; 2]> {
    // 0.00s..0.34s: Rising deep resonant energy charge
    // 0.34s..0.96s: Monumental plasma shockwave eruption!
    let mut out = alloc_frames(sr, 0.96);
    let mut rng = XorShift64::new(0x3004);
    let mut svf_l = SvfFilter::new();
    let mut svf_r = SvfFilter::new();
    let mut chg_ph1 = 0.0_f32;
    let mut chg_ph2 = 0.0_f32;
    let mut sub_ph = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let mut l = 0.0_f32;
        let mut r = 0.0_f32;

        // Phase 1: Rising energy charge
        if t < 0.38 {
            let u = (t / 0.34).clamp(0.0, 1.0);
            let hz = 135.0 + 680.0 * (u * u);
            chg_ph1 += TAU * hz / sr;
            chg_ph2 += TAU * (hz * 1.015) / sr;
            let fm = (TAU * 95.0 * t).sin() * (1.2 + 2.5 * u);
            let c_l = (chg_ph1 + fm).sin();
            let c_r = (chg_ph2 - fm * 0.9).sin();
            let charge_env = if t <= 0.34 {
                0.15 + 0.85 * u
            } else {
                1.0 - ((t - 0.34) / 0.04).clamp(0.0, 1.0)
            };
            l += c_l * charge_env * 0.45;
            r += c_r * charge_env * 0.45;
        }

        // Phase 2: Monumental plasma shockwave eruption
        let tb = t - 0.34;
        if tb >= 0.0 {
            let sub_hz = 115.0 * (-tb * 9.5).exp() + 27.0;
            sub_ph += TAU * sub_hz / sr;
            let sub = (sub_ph.sin() * 2.2).tanh() * ad_env(tb, 0.004, 0.28) * 0.85;

            let sweep = 2600.0 * (-tb * 4.2).exp() + 260.0;
            let (lpl, bpl, _) = svf_l.process(rng.next_bipolar(), sweep, 2.4, sr);
            let (lpr, bpr, _) = svf_r.process(rng.next_bipolar(), sweep * 1.07, 2.4, sr);

            let ion_env = ad_env(tb, 0.003, 0.25);
            let plasma_hum = (TAU * (92.0 + 35.0 * (-tb * 6.0).exp()) * tb
                + 2.2 * (TAU * 185.0 * tb).sin())
            .sin();

            l += sub + (lpl * 0.55 + bpl * 0.65 + plasma_hum * 0.35) * ion_env;
            r += sub + (lpr * 0.55 + bpr * 0.65 - plasma_hum * 0.30) * ion_env;
        }

        *frame = [l * 0.82, r * 0.82];
    }
    out
}

fn synth_doom_enemy_hit(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.14);
    let mut rng = XorShift64::new(0x3005);
    let mut svf = SvfFilter::new();
    let mut ph = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let hz = 235.0 * (-t * 32.0).exp() + 78.0;
        ph += TAU * hz / sr;
        let slap = (ph.sin() * 1.7).tanh() * ad_env(t, 0.001, 0.036) * 0.72;
        let (_, grit, _) = svf.process(rng.next_bipolar(), 1180.0, 1.5, sr);
        let impact = grit * ad_env(t, 0.001, 0.028) * 0.62;
        let s = (slap + impact) * 0.84;
        *frame = [s, s];
    }
    out
}

fn synth_doom_zombie_die(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.54);
    let mut rng = XorShift64::new(0x3006);
    let mut form1 = SvfFilter::new();
    let mut form2 = SvfFilter::new();
    let mut ph = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let u = (t / 0.54).clamp(0.0, 1.0);
        // Descending guttural groan (175 Hz -> 60 Hz) with vocal rattle
        let wobble = 1.0 + 0.06 * (TAU * 19.0 * t).sin();
        let hz = (115.0 * (-u * 2.2).exp() + 60.0) * wobble;
        let dt = hz / sr;
        ph = (ph + dt).fract();
        let glottal = blep_saw(ph, dt) * 0.75 + rng.next_bipolar() * 0.25;

        let (_, f1, _) = form1.process(glottal, 540.0 - 240.0 * u, 3.8, sr);
        let (_, f2, _) = form2.process(glottal, 1180.0 - 480.0 * u, 4.2, sr);

        let env = ad_env(t, 0.025, 0.22);
        let s = (f1 * 0.78 + f2 * 0.42) * env;
        *frame = [s * 0.95, s * 1.05];
    }
    out
}

fn synth_doom_skeleton_die(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.40);
    let mut rng = XorShift64::new(0x3007);
    let mut svf = SvfFilter::new();
    // 7 rapid dry bone-clatter impacts scattering left & right
    let bones: [(f32, f32, f32, f32); 7] = [
        (0.000, 1680.0, 0.95, -0.35),
        (0.032, 2420.0, 0.85, 0.40),
        (0.064, 1950.0, 0.78, -0.22),
        (0.106, 3120.0, 0.68, 0.30),
        (0.152, 1540.0, 0.58, -0.42),
        (0.208, 2680.0, 0.45, 0.25),
        (0.272, 2150.0, 0.34, -0.15),
    ];

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let (_, click_noise, _) = svf.process(rng.next_bipolar(), 2600.0, 2.5, sr);
        let mut l = 0.0_f32;
        let mut r = 0.0_f32;

        for &(onset, hz, amp, pan) in &bones {
            let dt = t - onset;
            if dt >= 0.0 {
                let env = ad_env(dt, 0.0008, 0.015) * amp;
                let dry_wood = (TAU * hz * dt).sin() * 0.55
                    + (TAU * hz * 1.47 * dt).sin() * 0.35
                    + click_noise * 0.45;
                let s = dry_wood * env * 0.62;
                l += s * (1.0 - pan);
                r += s * (1.0 + pan);
            }
        }
        *frame = [l, r];
    }
    out
}

fn synth_doom_creeper_hiss(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.64);
    let mut rng = XorShift64::new(0x3008);
    let mut hp = OnePoleHp::new();
    let mut svf1 = SvfFilter::new();
    let mut svf2 = SvfFilter::new();

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let u = (t / 0.64).clamp(0.0, 1.0);
        // Rising pressurized white-noise "tssssss!" fuse hiss
        let n = hp.process(rng.next_bipolar(), 1900.0, sr);
        let center1 = 2500.0 + 3600.0 * u;
        let center2 = 3800.0 + 2800.0 * u;
        let (_, bp1, _) = svf1.process(n, center1, 2.0, sr);
        let (_, bp2, _) = svf2.process(rng.next_bipolar(), center2, 2.6, sr);

        let flutter = 0.86 + 0.14 * (TAU * (38.0 + 24.0 * u) * t).sin();
        let build = (0.28 + 0.72 * u.powf(0.85)) * ad_env(t, 0.020, 2.0);
        let tail = if u > 0.90 {
            1.0 - ((u - 0.90) / 0.10)
        } else {
            1.0
        };
        let env = build * tail * flutter;

        let l = (bp1 * 0.62 + bp2 * 0.40) * env;
        let r = (bp1 * 0.56 + bp2 * 0.46) * env;
        *frame = [l * 0.85, r * 0.85];
    }
    out
}

fn synth_doom_creeper_explode(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.74);
    let mut rng = XorShift64::new(0x3009);
    let mut lp_l = SvfFilter::new();
    let mut lp_r = SvfFilter::new();
    let mut sub_ph = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let u = (t / 0.74).clamp(0.0, 1.0);

        // Concussive sub-bass shockwave boom
        let sub_hz = 105.0 * (-t * 14.0).exp() + 26.0;
        sub_ph += TAU * sub_hz / sr;
        let sub = (sub_ph.sin() * 2.4).tanh() * ad_env(t, 0.002, 0.21) * 0.92;

        // Sweeping low-passed explosion roar
        let cutoff = 3200.0 * (-u * 4.5).exp() + 170.0;
        let (nl, _, _) = lp_l.process(rng.next_bipolar(), cutoff, 0.9, sr);
        let (nr, _, _) = lp_r.process(rng.next_bipolar(), cutoff * 1.06, 0.9, sr);
        let roar_env = ad_env(t, 0.002, 0.24);
        let crack = rng.next_bipolar() * ad_env(t, 0.0005, 0.012) * 0.55;

        let l = sub + nl * roar_env * 0.95 + crack;
        let r = sub + nr * roar_env * 0.95 + crack;
        *frame = [l * 0.85, r * 0.85];
    }
    out
}

fn synth_doom_warden_roar(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.90);
    let mut rng = XorShift64::new(0x300A);
    let mut svf_l = SvfFilter::new();
    let mut svf_r = SvfFilter::new();
    let mut sonic_ph = 0.0_f32;
    let mut growl_ph = 0.0_f32;
    let mut mod_ph = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let u = (t / 0.90).clamp(0.0, 1.0);

        // Thunderous Deep-Dark sonic boom blast
        let sonic_hz = 460.0 * (-t * 11.0).exp() + 48.0;
        sonic_ph += TAU * sonic_hz / sr;
        let sonic_boom = (sonic_ph.sin() * 2.2).tanh() * ad_env(t, 0.012, 0.22) * 0.68;

        // Snarling sub-bass FM growl
        let growl_hz = 70.0 * (-u * 1.1).exp() + 33.0;
        growl_ph += TAU * growl_hz / sr;
        mod_ph += TAU * (24.0 + 8.0 * (-u * 2.0).exp()) / sr;
        let growl = (growl_ph + 3.1 * mod_ph.sin()).sin() * ad_env(t, 0.035, 0.42) * 0.62;

        // Wide stereo sculk shockwave roar + haunting resonant shimmer
        let (lpl, bpl, _) = svf_l.process(
            rng.next_bipolar(),
            1400.0 * (-u * 3.0).exp() + 240.0,
            2.2,
            sr,
        );
        let (lpr, bpr, _) = svf_r.process(
            rng.next_bipolar(),
            1550.0 * (-u * 3.0).exp() + 260.0,
            2.2,
            sr,
        );
        let shimmer_l = (TAU * 587.33 * t).sin() * (-t * 3.2).exp() * 0.14;
        let shimmer_r = (TAU * 594.0 * t).sin() * (-t * 3.2).exp() * 0.14;

        let roar_env = ad_env(t, 0.018, 0.36);
        let l = sonic_boom + growl + (lpl * 0.45 + bpl * 0.45) * roar_env + shimmer_l;
        let r = sonic_boom + growl + (lpr * 0.45 + bpr * 0.45) * roar_env + shimmer_r;
        *frame = [l * 0.80, r * 0.80];
    }
    out
}

fn synth_doom_pickup(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.25);
    // Classic bright retro ammo/armor/health pickup arpeggio: E5 -> G#5 -> B5 -> E6
    let steps: [(f32, f32, f32); 4] = [
        (0.000, midi_to_hz(76.0), -0.20),
        (0.042, midi_to_hz(80.0), 0.20),
        (0.084, midi_to_hz(83.0), -0.15),
        (0.126, midi_to_hz(88.0), 0.15),
    ];
    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let mut l = 0.0_f32;
        let mut r = 0.0_f32;
        for &(onset, hz, pan) in &steps {
            let dt = t - onset;
            if dt >= 0.0 {
                let env = ad_env(dt, 0.002, 0.055);
                let ph = (hz * dt).fract();
                let s = (blep_pulse(ph, hz / sr, 0.35) * 0.42 + (TAU * hz * dt).sin() * 0.58)
                    * env
                    * 0.42;
                l += s * (1.0 - pan);
                r += s * (1.0 + pan);
            }
        }
        *frame = [l, r];
    }
    out
}

fn synth_doom_player_hurt(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.23);
    let mut rng = XorShift64::new(0x300C);
    let mut vocal = SvfFilter::new();
    let mut thud_ph = 0.0_f32;
    let mut grunt_ph = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let u = (t / 0.23).clamp(0.0, 1.0);
        // Blunt body impact thud
        let thud_hz = 165.0 * (-t * 26.0).exp() + 55.0;
        thud_ph += TAU * thud_hz / sr;
        let thud = (thud_ph.sin() * 1.8).tanh() * ad_env(t, 0.001, 0.055) * 0.68;

        // Sharp strained impact grunt
        let grunt_hz = 148.0 - 52.0 * u;
        let dt = grunt_hz / sr;
        grunt_ph = (grunt_ph + dt).fract();
        let raw_grunt = blep_saw(grunt_ph, dt) * 0.72 + rng.next_bipolar() * 0.28;
        let (_, formant, _) = vocal.process(raw_grunt, 680.0 - 200.0 * u, 3.2, sr);
        let grunt = formant * ad_env(t, 0.006, 0.085) * 0.72;

        let s = (thud + grunt) * 0.84;
        *frame = [s, s];
    }
    out
}

fn synth_doom_player_die(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.86);
    let mut lp_l = OnePoleLp::new();
    let mut lp_r = OnePoleLp::new();
    // Grim descending doom chord (E3 + Bb3 + E4 + G4) drooping -4 semitones
    let chord = [
        midi_to_hz(52.0),
        midi_to_hz(58.0),
        midi_to_hz(64.0),
        midi_to_hz(67.0),
    ];
    let mut ph_l = [0.0_f32; 4];
    let mut ph_r = [0.0_f32; 4];
    let mut thud_ph = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let u = (t / 0.86).clamp(0.0, 1.0);
        let droop = 2.0_f32.powf((-4.0 * u * u) / 12.0);
        let env = ad_env(t, 0.015, 0.36);

        let mut sl = 0.0_f32;
        let mut sr_sig = 0.0_f32;
        for (k, &hz) in chord.iter().enumerate() {
            let fl = hz * droop * 0.996;
            let fr = hz * droop * 1.004;
            let dtl = fl / sr;
            let dtr = fr / sr;
            ph_l[k] = (ph_l[k] + dtl).fract();
            ph_r[k] = (ph_r[k] + dtr).fract();
            sl += blep_saw(ph_l[k], dtl) * 0.25;
            sr_sig += blep_saw(ph_r[k], dtr) * 0.25;
        }

        let cutoff = 2100.0 * (-u * 2.8).exp() + 260.0;
        let flt_l = lp_l.process(sl, cutoff, sr);
        let flt_r = lp_r.process(sr_sig, cutoff, sr);

        let thud_hz = 110.0 * (-t * 14.0).exp() + 36.0;
        thud_ph += TAU * thud_hz / sr;
        let thud = thud_ph.sin() * ad_env(t, 0.003, 0.14) * 0.45;

        *frame = [(flt_l * env + thud) * 0.85, (flt_r * env + thud) * 0.85];
    }
    out
}

fn synth_doom_victory(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 1.18);
    let mut rng = XorShift64::new(0x300E);
    let mut hp = OnePoleHp::new();
    let mut lp_l = OnePoleLp::new();
    let mut lp_r = OnePoleLp::new();

    // Triumphant heroic E-major brass fanfare progression!
    struct ChordHit {
        start: f32,
        decay: f32,
        gain: f32,
        midis: &'static [f32],
    }
    const HITS: &[ChordHit] = &[
        ChordHit {
            start: 0.00,
            decay: 0.14,
            gain: 0.42,
            midis: &[64.0, 71.0, 76.0], // E4 - B4 - E5
        },
        ChordHit {
            start: 0.16,
            decay: 0.13,
            gain: 0.42,
            midis: &[66.0, 73.0, 78.0], // F#4 - C#5 - F#5
        },
        ChordHit {
            start: 0.30,
            decay: 0.15,
            gain: 0.46,
            midis: &[68.0, 71.0, 76.0], // G#4 - B4 - E5
        },
        ChordHit {
            start: 0.46,
            decay: 0.46,
            gain: 0.56,
            midis: &[52.0, 59.0, 64.0, 68.0, 71.0, 76.0], // Full heroic E major!
        },
    ];

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let mut raw_l = 0.0_f32;
        let mut raw_r = 0.0_f32;

        for hit in HITS {
            let dt = t - hit.start;
            if dt >= 0.0 {
                let env = ad_env(dt, 0.008, hit.decay);
                let norm = hit.gain / (hit.midis.len() as f32).sqrt();
                for (n_idx, &midi) in hit.midis.iter().enumerate() {
                    let hz = midi_to_hz(midi);
                    let ph_l = (hz * 0.997 * dt).fract();
                    let ph_r = (hz * 1.003 * dt).fract();
                    let brass_l = blep_saw(ph_l, hz / sr) * 0.65 + (TAU * hz * dt).sin() * 0.35;
                    let brass_r = blep_saw(ph_r, hz / sr) * 0.65 + (TAU * hz * dt).sin() * 0.35;
                    let spread = if n_idx.is_multiple_of(2) { 0.15 } else { -0.15 };
                    raw_l += brass_l * env * norm * (1.0 + spread);
                    raw_r += brass_r * env * norm * (1.0 - spread);
                }
            }
        }

        // Celebratory cymbal shimmer on final triumphant chord (t >= 0.46s)
        let t_cym = t - 0.46;
        let cym = if t_cym >= 0.0 {
            hp.process(rng.next_bipolar(), 5200.0, sr) * ad_env(t_cym, 0.004, 0.26) * 0.18
        } else {
            0.0
        };

        let flt_l = lp_l.process(raw_l, 3400.0, sr) + cym;
        let flt_r = lp_r.process(raw_r, 3400.0, sr) + cym * 0.9;
        *frame = [flt_l * 0.85, flt_r * 0.85];
    }
    out
}

// --- Cozy Fishing, Typewriter & Physics -------------------------------------

fn synth_typewriter_tick(sr: f32) -> Vec<[f32; 2]> {
    // Ultra-short (~22 ms) warm felt-damped mechanical/pixel dialogue character blip.
    // Softly low-passed so rapid 34 chars/s typing stays cozy and never harsh.
    let mut out = alloc_frames(sr, 0.022);
    let mut rng = XorShift64::new(0x4001);
    let mut svf = SvfFilter::new();
    let mut lp = OnePoleLp::new();
    let mut ph = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let hz = 430.0 + 340.0 * (-t * 220.0).exp();
        let dt = hz / sr;
        ph = (ph + dt).fract();

        let body =
            ((TAU * ph).sin() * 0.72 + tri_wave(ph) * 0.28) * ad_env(t, 0.0014, 0.0068) * 0.44;
        let (_, click, _) = svf.process(rng.next_bipolar(), 1750.0, 2.0, sr);
        let keycap = click * ad_env(t, 0.0007, 0.0032) * 0.22;
        let warm = lp.process(body + keycap, 2150.0, sr) * 0.92;
        *frame = [warm * 0.99, warm * 1.01];
    }
    out
}

fn synth_fish_cast(sr: f32) -> Vec<[f32; 2]> {
    // Airy fishing-line whip swoosh (~220 ms) panning smoothly across the water.
    let mut out = alloc_frames(sr, 0.22);
    let mut rng = XorShift64::new(0x4002);
    let mut svf_air = SvfFilter::new();
    let mut svf_line = SvfFilter::new();
    let mut rod_ph = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let u = (t / 0.22).clamp(0.0, 1.0);
        let u_arc = u.powf(0.68);
        let arc = (std::f32::consts::PI * u_arc).sin();

        let air_hz = 460.0 + 2850.0 * arc;
        let line_hz = 1750.0 + 2600.0 * (arc * arc);
        let (_, air, _) = svf_air.process(rng.next_bipolar(), air_hz, 2.2, sr);
        let (_, line, _) = svf_line.process(rng.next_bipolar(), line_hz, 3.4, sr);

        let rod_hz = 195.0 + 360.0 * arc;
        rod_ph += TAU * rod_hz / sr;
        let rod = rod_ph.sin() * 0.20 * arc;

        let tail = (1.0 - u * 0.35).max(0.0);
        let s = (air * 0.68 + line * 0.34 + rod) * arc * tail * 0.64;
        let pan = -0.32 + 0.64 * u;
        *frame = [s * (1.0 - pan), s * (1.0 + pan)];
    }
    out
}

fn synth_water_splash(sr: f32) -> Vec<[f32; 2]> {
    // Sparkling bubbly water plop + filtered noise splash (~260 ms).
    let mut out = alloc_frames(sr, 0.26);
    let mut rng = XorShift64::new(0x4003);
    let mut svf_l = SvfFilter::new();
    let mut svf_r = SvfFilter::new();
    let mut svf_sparkle = SvfFilter::new();
    let mut plop_ph = 0.0_f32;

    // Secondary sparkling Minnaert micro-bubbles: (onset, base_hz, rise_hz, amp, pan)
    const BUBBLES: [(f32, f32, f32, f32, f32); 3] = [
        (0.040, 520.0, 640.0, 0.34, -0.32),
        (0.086, 710.0, 760.0, 0.28, 0.36),
        (0.136, 590.0, 680.0, 0.22, -0.24),
    ];

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let u = (t / 0.26).clamp(0.0, 1.0);

        // Primary rising Minnaert water-cavity plop (260 Hz -> 680 Hz)
        let plop_hz = 260.0 + 420.0 * (1.0 - (-t * 34.0).exp());
        plop_ph += TAU * plop_hz / sr;
        let plop = (plop_ph.sin() * 0.80 + (plop_ph * 2.0).sin() * 0.16 * (-t * 28.0).exp())
            * ad_env(t, 0.002, 0.046)
            * 0.56;

        // Stereo filtered splash spray + crisp droplet sparkle
        let spray_cut = 1950.0 * (-u * 2.4).exp() + 580.0;
        let (_, spl, _) = svf_l.process(rng.next_bipolar(), spray_cut, 1.4, sr);
        let (_, spr, _) = svf_r.process(rng.next_bipolar(), spray_cut * 1.08, 1.4, sr);
        let (_, spk, _) = svf_sparkle.process(rng.next_bipolar(), 3500.0, 2.0, sr);

        let spray_env = ad_env(t, 0.005, 0.075);
        let sparkle_env = ad_env(t - 0.012, 0.006, 0.055);
        let mut l = plop + spl * spray_env * 0.52 + spk * sparkle_env * 0.22;
        let mut r = plop + spr * spray_env * 0.52 + spk * sparkle_env * 0.20;

        // Sparkling stereo bubble cascade (exact integrated rising-chirp phase)
        for &(onset, base_hz, rise_hz, amp, pan) in &BUBBLES {
            let dt = t - onset;
            if dt >= 0.0 {
                let k = 44.0_f32;
                let phase =
                    TAU * ((base_hz + rise_hz) * dt + (rise_hz / k) * ((-k * dt).exp() - 1.0));
                let b = phase.sin() * ad_env(dt, 0.0015, 0.026) * amp;
                l += b * (1.0 - pan);
                r += b * (1.0 + pan);
            }
        }

        *frame = [l * 0.82, r * 0.82];
    }
    out
}

fn synth_fish_bite(sr: f32) -> Vec<[f32; 2]> {
    // Urgent bright wooden-bell + water-gulp "!" alert chime (~200 ms).
    let mut out = alloc_frames(sr, 0.20);
    let mut rng = XorShift64::new(0x4004);
    let mut svf = SvfFilter::new();
    let mut gulp_ph = 0.0_f32;

    // Alerting ascending perfect-fifth wooden-bell hits: E6 -> B6
    let bells: [(f32, f32, f32, f32); 2] = [
        (0.004, midi_to_hz(88.0), 0.052, -0.18),
        (0.056, midi_to_hz(95.0), 0.068, 0.18),
    ];

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;

        // Bobber yank / water-gulp transient
        let gulp_hz = 250.0 + 380.0 * (1.0 - (-t * 42.0).exp()) - 140.0 * (-t * 95.0).exp();
        gulp_ph += TAU * gulp_hz / sr;
        let (_, splash, _) = svf.process(rng.next_bipolar(), 1500.0, 1.8, sr);
        let gulp = (gulp_ph.sin() * 0.52 + splash * 0.28) * ad_env(t, 0.0015, 0.032) * 0.72;

        let mut l = gulp;
        let mut r = gulp;

        for &(onset, hz, decay, pan) in &bells {
            let dt = t - onset;
            if dt >= 0.0 {
                let env = ad_env(dt, 0.0015, decay);
                let mallet = (TAU * hz * 3.1 * dt).sin() * ad_env(dt, 0.0006, 0.006) * 0.22;
                let bell = (TAU * hz * dt).sin() * 0.66
                    + (TAU * hz * 2.0 * dt).sin() * 0.20 * (-dt * 24.0).exp()
                    + (TAU * hz * 2.756 * dt).sin() * 0.18 * (-dt * 38.0).exp()
                    + mallet;
                let s = bell * env * 0.54;
                l += s * (1.0 - pan);
                r += s * (1.0 + pan);
            }
        }

        *frame = [l * 0.86, r * 0.86];
    }
    out
}

fn synth_reel_click(sr: f32) -> Vec<[f32; 2]> {
    // Crisp mechanical fishing-reel ratchet tick (~35 ms).
    let mut out = alloc_frames(sr, 0.035);
    let mut rng = XorShift64::new(0x4005);
    let mut svf = SvfFilter::new();
    let mut spool_ph = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let (_, pawl, _) = svf.process(rng.next_bipolar(), 3550.0, 3.6, sr);
        let click = pawl * ad_env(t, 0.0005, 0.0048) * 0.72;
        let gear = (TAU * 2420.0 * t).sin() * (-t * 220.0).exp() * 0.42
            + (TAU * 4180.0 * t).sin() * (-t * 320.0).exp() * 0.28;

        let spool_hz = 740.0 * (-t * 140.0).exp() + 420.0;
        spool_ph += TAU * spool_hz / sr;
        let housing = spool_ph.sin() * ad_env(t, 0.0008, 0.0085) * 0.38;

        let s = (click + gear + housing) * 0.56;
        *frame = [s * 0.98, s * 1.02];
    }
    out
}

fn synth_catch_fanfare(sr: f32) -> Vec<[f32; 2]> {
    // Joyful Stardew-inspired ascending G-major9 marimba/kalimba victory fanfare (~780 ms).
    let mut out = alloc_frames(sr, 0.78);
    // (onset, hz, decay, amp, pan)
    let notes: [(f32, f32, f32, f32, f32); 10] = [
        // Sunny ascending major-9th arpeggio: G5 -> B5 -> D6 -> F#6 -> A6
        (0.000, midi_to_hz(79.0), 0.11, 0.42, -0.30),
        (0.072, midi_to_hz(83.0), 0.11, 0.44, 0.26),
        (0.144, midi_to_hz(86.0), 0.12, 0.46, -0.22),
        (0.216, midi_to_hz(90.0), 0.13, 0.48, 0.26),
        (0.292, midi_to_hz(93.0), 0.16, 0.50, -0.14),
        // Blooming Gmaj9 victory chord chime: G4 + G5 + B5 + D6 + A6
        (0.380, midi_to_hz(67.0), 0.24, 0.34, 0.00),
        (0.380, midi_to_hz(79.0), 0.24, 0.34, -0.24),
        (0.380, midi_to_hz(83.0), 0.24, 0.30, 0.24),
        (0.380, midi_to_hz(86.0), 0.25, 0.30, -0.14),
        (0.380, midi_to_hz(93.0), 0.26, 0.32, 0.14),
    ];

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let mut l = 0.0_f32;
        let mut r = 0.0_f32;

        for &(onset, hz, decay, amp, pan) in &notes {
            let dt = t - onset;
            if dt >= 0.0 {
                let env = ad_env(dt, 0.0025, decay);
                let shimmer = if onset >= 0.35 {
                    1.0 + 0.05 * (TAU * 11.0 * dt).sin()
                } else {
                    1.0
                };
                let tine = (TAU * hz * dt).sin() * 0.68
                    + (TAU * hz * 2.0 * dt).sin() * 0.20 * (-dt * 16.0).exp()
                    + (TAU * hz * 4.0 * dt).sin() * 0.12 * (-dt * 28.0).exp()
                    + (TAU * hz * 2.95 * dt).sin() * 0.14 * ad_env(dt, 0.0008, 0.008);
                let s = tine * env * shimmer * amp;
                l += s * (1.0 - pan);
                r += s * (1.0 + pan);
            }
        }

        *frame = [l * 0.62, r * 0.62];
    }
    out
}

fn synth_fish_escaped(sr: f32) -> Vec<[f32; 2]> {
    // Gentle descending sad-plop two-note sigh (~340 ms).
    let mut out = alloc_frames(sr, 0.34);
    let mut rng = XorShift64::new(0x4007);
    let mut svf = SvfFilter::new();
    let mut lp_l = OnePoleLp::new();
    let mut lp_r = OnePoleLp::new();
    let mut n1_ph = 0.0_f32;
    let mut n2_ph = 0.0_f32;
    let mut plop_ph = 0.0_f32;

    let d5 = midi_to_hz(74.0);
    let b4 = midi_to_hz(71.0);
    let a4 = midi_to_hz(69.0);

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let mut l = 0.0_f32;
        let mut r = 0.0_f32;

        // Note 1: warm D5 with slight downward droop
        if t < 0.18 {
            let hz1 = d5 * (1.0 - 0.03 * (t / 0.14).min(1.0));
            n1_ph += TAU * hz1 / sr;
            let tone1 = (n1_ph.sin() * 0.78 + (n1_ph * 2.0).sin() * 0.16 * (-t * 20.0).exp())
                * ad_env(t, 0.005, 0.068)
                * 0.44;
            l += tone1 * 1.16;
            r += tone1 * 0.84;
        }

        // Note 2: gentle sigh gliding B4 -> A4
        let dt2 = t - 0.120;
        if dt2 >= 0.0 {
            let u2 = (dt2 / 0.22).clamp(0.0, 1.0);
            let hz2 = b4 + (a4 - b4) * (1.0 - (-u2 * 3.8).exp());
            n2_ph += TAU * hz2 / sr;
            let tone2 = (n2_ph.sin() * 0.80 + (n2_ph * 2.0).sin() * 0.14 * (-dt2 * 16.0).exp())
                * ad_env(dt2, 0.007, 0.110)
                * 0.48;
            l += tone2 * 0.84;
            r += tone2 * 1.16;
        }

        // Soft descending water-slip plop
        let tp = t - 0.010;
        if tp >= 0.0 {
            let plop_hz = 155.0 + 235.0 * (-tp * 26.0).exp();
            plop_ph += TAU * plop_hz / sr;
            let (_, hush, _) = svf.process(rng.next_bipolar(), 880.0, 1.5, sr);
            let plop = (plop_ph.sin() * 0.42 + hush * 0.24) * ad_env(tp, 0.004, 0.044) * 0.65;
            l += plop;
            r += plop;
        }

        let warm_l = lp_l.process(l, 2400.0, sr) * 0.85;
        let warm_r = lp_r.process(r, 2400.0, sr) * 0.85;
        *frame = [warm_l, warm_r];
    }
    out
}

fn synth_row_oar(sr: f32) -> Vec<[f32; 2]> {
    // Soft warm wooden oar dip & water swirl (~280 ms).
    let mut out = alloc_frames(sr, 0.28);
    let mut rng = XorShift64::new(0x4008);
    let mut svf_l = SvfFilter::new();
    let mut svf_r = SvfFilter::new();
    let mut wood_ph = 0.0_f32;
    let mut eddy_ph = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;

        // Warm hollow wooden oar dip knock
        let wood_hz = 112.0 + 78.0 * (-t * 42.0).exp();
        wood_ph += TAU * wood_hz / sr;
        let wood = (wood_ph.sin() * 0.65 + (wood_ph * 2.15).sin() * 0.22 * (-t * 55.0).exp())
            * ad_env(t, 0.005, 0.036)
            * 0.52;

        // Lush low-passed water swirl pulling smoothly past the boat
        let u = ((t - 0.012) / 0.268).clamp(0.0, 1.0);
        let pull = (std::f32::consts::PI * u).sin().powf(1.25);
        let swirl_hz = 290.0 + 680.0 * pull;
        let (lpl, bpl, _) = svf_l.process(rng.next_bipolar(), swirl_hz, 1.5, sr);
        let (lpr, bpr, _) = svf_r.process(rng.next_bipolar(), swirl_hz * 1.07, 1.5, sr);
        let pan = 0.24 - 0.48 * u;
        let water_l = (lpl * 0.42 + bpl * 0.58) * pull * (1.0 - pan) * 0.62;
        let water_r = (lpr * 0.42 + bpr * 0.58) * pull * (1.0 + pan) * 0.62;

        // Subtle low water-displacement bubble eddy
        let te = t - 0.055;
        let eddy = if te >= 0.0 {
            let eddy_hz = 195.0 + 135.0 * (1.0 - (-te * 22.0).exp());
            eddy_ph += TAU * eddy_hz / sr;
            eddy_ph.sin() * ad_env(te, 0.008, 0.055) * 0.20
        } else {
            0.0
        };

        *frame = [
            (wood + water_l + eddy) * 1.08,
            (wood + water_r + eddy) * 1.08,
        ];
    }
    out
}

fn synth_physics_thud(sr: f32) -> Vec<[f32; 2]> {
    // Realistic dull wooden/stone rigid-body collision thud (~110 ms).
    let mut out = alloc_frames(sr, 0.11);
    let mut rng = XorShift64::new(0x4009);
    let mut svf = SvfFilter::new();
    let mut lp = OnePoleLp::new();
    let mut thud_ph = 0.0_f32;

    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let thud_hz = 52.0 + 118.0 * (-t * 48.0).exp();
        thud_ph += TAU * thud_hz / sr;
        let thump = (thud_ph.sin() * 1.35).tanh() * ad_env(t, 0.0015, 0.032) * 0.78;

        // Solid wood/stone body modes
        let body_modes = (TAU * 238.0 * t).sin() * ad_env(t, 0.001, 0.017) * 0.34
            + (TAU * 388.0 * t).sin() * ad_env(t, 0.001, 0.011) * 0.22;

        // Dull contact scuff
        let (n_lp, n_bp, _) = svf.process(rng.next_bipolar(), 760.0, 1.1, sr);
        let contact = (n_lp * 0.45 + n_bp * 0.55) * ad_env(t, 0.0008, 0.013) * 0.48;

        let dull = lp.process(thump + body_modes + contact, 1450.0, sr) * 0.78;
        *frame = [dull * 0.99, dull * 1.01];
    }
    out
}

fn synth_box_pickup(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.20);
    let mut rng = XorShift64::new(0x5101);
    let mut svf = SvfFilter::new();
    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let (_, bp, _) = svf.process(rng.next_bipolar(), 520.0 + t * 900.0, 1.4, sr);
        let thump = (TAU * (78.0 + t * 40.0) * t).sin() * ad_env(t, 0.008, 0.065) * 0.35;
        let rustle = bp * ad_env(t, 0.015, 0.11) * 0.55;
        let s = (thump + rustle) * 0.85;
        *frame = [s * 0.96, s * 1.04];
    }
    out
}

fn synth_box_place(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.18);
    let mut rng = XorShift64::new(0x5102);
    let mut svf = SvfFilter::new();
    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let thump = (TAU * (92.0 - t * 240.0).max(38.0) * t).sin() * ad_env(t, 0.002, 0.055) * 0.78;
        let (lp, bp, _) = svf.process(rng.next_bipolar(), 380.0, 1.1, sr);
        let cardboard = (lp * 0.5 + bp * 0.5) * ad_env(t, 0.004, 0.075) * 0.52;
        let s = ((thump + cardboard) * 1.2).tanh() * 0.78;
        *frame = [s, s * 0.98];
    }
    out
}

fn synth_flashlight_click(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.06);
    let mut rng = XorShift64::new(0x5103);
    let mut svf = SvfFilter::new();
    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let (_, bp, hp) = svf.process(rng.next_bipolar(), 2600.0, 2.2, sr);
        let snap1 = (bp * 0.6 + hp * 0.4) * ad_env(t, 0.0005, 0.009) * 0.9;
        let snap2 = if t > 0.022 {
            (TAU * 1850.0 * t).sin() * ad_env(t - 0.022, 0.0005, 0.012) * 0.45
        } else {
            0.0
        };
        let s = (snap1 + snap2) * 0.72;
        *frame = [s, s];
    }
    out
}

fn synth_horror_creak(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.62);
    let mut ph = 0.0_f32;
    let mut rng = XorShift64::new(0x5104);
    let mut svf = SvfFilter::new();
    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let env = ad_env(t, 0.06, 0.42);
        let hz = 148.0 + (t * 9.5).sin() * 28.0 - t * 44.0;
        ph += TAU * hz.max(60.0) / sr;
        let groan = (ph.sin() * 0.55 + (ph * 2.03).sin() * 0.35 + (ph * 3.11).sin() * 0.22).tanh();
        let (_, grit, _) = svf.process(rng.next_bipolar(), 680.0, 3.0, sr);
        let s = (groan * 0.45 + grit * 0.22) * env * 0.72;
        *frame = [s * 0.94, s * 1.06];
    }
    out
}

fn synth_horror_thud(sr: f32) -> Vec<[f32; 2]> {
    // Heavy booming attic overhead thud + eerie wooden drag scrape!
    let mut out = alloc_frames(sr, 1.05);
    let mut ph = 0.0_f32;
    let mut rng = XorShift64::new(0x5105);
    let mut svf = SvfFilter::new();
    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let hz = 34.0 + 78.0 * (-t * 14.0).exp();
        ph += TAU * hz / sr;
        let boom = (ph.sin() * 1.7).tanh() * ad_env(t, 0.004, 0.24) * 0.95;
        let (lp, bp, _) = svf.process(rng.next_bipolar(), 220.0 + (t * 4.0).sin() * 60.0, 1.8, sr);
        let drag = if t > 0.22 {
            (lp * 0.45 + bp * 0.55) * ad_env(t - 0.22, 0.08, 0.58) * 0.55
        } else {
            0.0
        };
        let l = (boom + drag * 0.85).clamp(-0.95, 0.95);
        let r = (boom + drag * 1.12).clamp(-0.95, 0.95);
        *frame = [l * 0.86, r * 0.86];
    }
    out
}

fn synth_horror_heartbeat(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.42);
    let mut ph1 = 0.0_f32;
    let mut ph2 = 0.0_f32;
    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        ph1 += TAU * (48.0 + 26.0 * (-t * 22.0).exp()) / sr;
        let lub = ph1.sin() * ad_env(t, 0.006, 0.085) * 0.88;
        let dub = if t >= 0.16 {
            let td = t - 0.16;
            ph2 += TAU * (42.0 + 22.0 * (-td * 24.0).exp()) / sr;
            ph2.sin() * ad_env(td, 0.006, 0.095) * 0.68
        } else {
            0.0
        };
        let s = ((lub + dub) * 1.25).tanh() * 0.80;
        *frame = [s, s];
    }
    out
}

fn synth_horror_glitch(sr: f32) -> Vec<[f32; 2]> {
    let mut out = alloc_frames(sr, 0.48);
    let mut rng = XorShift64::new(0x5107);
    let mut held = 0.0_f32;
    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let env = ad_env(t, 0.004, 0.34);
        // Quantized sample-and-hold digital reality tear
        let step_n = 7 + (((t * 19.0) as usize) % 23);
        if i % step_n == 0 {
            held = rng.next_bipolar();
        }
        let screech = (TAU * (410.0 + (t * 63.0).sin() * 290.0) * t).sin();
        let l = (held * 0.58 + screech * 0.34) * env * 0.72;
        let r = (-held * 0.52 + (screech * 1.3).tanh() * 0.36) * env * 0.72;
        *frame = [l, r];
    }
    out
}

fn synth_horror_jumpscare(sr: f32) -> Vec<[f32; 2]> {
    // Piercing layered horror sting: dissonant tritone metallic shriek + sub-bass slam + digital static tear!
    let mut out = alloc_frames(sr, 1.55);
    let mut rng = XorShift64::new(0x5108);
    let mut svf = SvfFilter::new();
    let mut ph_sub = 0.0_f32;
    let mut held = 0.0_f32;
    for (i, frame) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let env = ad_env(t, 0.004, 1.28);
        ph_sub += TAU * (44.0 + 95.0 * (-t * 11.0).exp()) / sr;
        let slam = (ph_sub.sin() * 2.1).tanh() * ad_env(t, 0.003, 0.42) * 0.85;

        // Dissonant horror chord cluster (F#5 + G5 + C6 + harsh FM shriek)
        let fm = (TAU * 31.0 * t).sin() * 52.0;
        let shriek = ((TAU * (740.0 + fm) * t).sin() * 0.45
            + (TAU * (784.0 - fm * 0.7) * t).sin() * 0.42
            + (TAU * (1108.0 + fm * 1.3) * t).sin() * 0.38
            + (TAU * (1568.0 - fm) * t).sin() * 0.30)
            .tanh();

        if i % 11 == 0 {
            held = rng.next_bipolar();
        }
        let (_, bp, hp) = svf.process(rng.next_bipolar(), 1900.0, 1.6, sr);
        let static_tear = (held * 0.45 + bp * 0.35 + hp * 0.35) * 0.55;

        let raw_l = (slam + shriek * 0.68 + static_tear * 0.52) * env;
        let raw_r = (slam + shriek * 0.62 - static_tear * 0.48) * env;
        *frame = [(raw_l * 1.45).tanh() * 0.90, (raw_r * 1.45).tanh() * 0.90];
    }
    out
}

// ============================================================================
// Real-Time Procedural Music Sequencer (Surfer, Doom, Narrative, RiverFishing)
// ============================================================================

/// Fixed-size plucked acoustic/kalimba voice for [`MusicMode::RiverFishing`].
#[derive(Clone, Copy, Debug)]
struct RiverPluckVoice {
    phase: f32,
    hz: f32,
    env: f32,
    overtone_env: f32,
    decay: f32,
    pan: f32,
    is_bass: bool,
}

impl RiverPluckVoice {
    const fn silent() -> Self {
        Self {
            phase: 0.0,
            hz: 220.0,
            env: 0.0,
            overtone_env: 0.0,
            decay: 0.55,
            pan: 0.0,
            is_bass: false,
        }
    }
}

struct MusicSequencer {
    sample_rate: f32,
    mode: MusicMode,
    pending_mode: MusicMode,
    crossfade_gain: f32,
    step_timer: f32,
    step_index: usize,

    // Bass / riff voice
    bass_ph1: f32,
    bass_ph2: f32,
    bass_hz: f32,
    bass_env: f32,
    bass_decay: f32,
    bass_fifth: bool,
    bass_lp: OnePoleLp,

    // Lead / arpeggio voice
    lead_ph: f32,
    lead_hz: f32,
    lead_env: f32,
    lead_pan: f32,

    // Percussive drum voices
    kick_ph: f32,
    kick_env: f32,
    kick_pitch_env: f32,
    snare_env: f32,
    snare_tone_ph: f32,
    hat_env: f32,
    hat_decay: f32,
    hat_hp: OnePoleHp,
    snare_svf: SvfFilter,

    // Ambient pad state
    pad_time: f32,
    pad_phases_l: [f32; 4],
    pad_phases_r: [f32; 4],
    pad_freqs: [f32; 4],
    pad_lp_l: OnePoleLp,
    pad_lp_r: OnePoleLp,
    shimmer_ph: f32,
    shimmer_hz: f32,
    shimmer_env: f32,
    shimmer_pan: f32,

    // RiverFishing acoustic/kalimba + flowing-water breeze state
    river_time: f32,
    river_voices: [RiverPluckVoice; 4],
    river_voice_cursor: usize,
    river_water_l: SvfFilter,
    river_water_r: SvfFilter,
    river_breeze_l: OnePoleLp,
    river_breeze_r: OnePoleLp,
    river_tone_lp_l: OnePoleLp,
    river_tone_lp_r: OnePoleLp,

    rng: XorShift64,
}

impl MusicSequencer {
    fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        Self {
            sample_rate: sr,
            mode: MusicMode::Off,
            pending_mode: MusicMode::Off,
            crossfade_gain: 0.0,
            step_timer: 0.0,
            step_index: 0,
            bass_ph1: 0.0,
            bass_ph2: 0.0,
            bass_hz: midi_to_hz(40.0),
            bass_env: 0.0,
            bass_decay: 0.12,
            bass_fifth: false,
            bass_lp: OnePoleLp::new(),
            lead_ph: 0.0,
            lead_hz: midi_to_hz(69.0),
            lead_env: 0.0,
            lead_pan: 0.0,
            kick_ph: 0.0,
            kick_env: 0.0,
            kick_pitch_env: 0.0,
            snare_env: 0.0,
            snare_tone_ph: 0.0,
            hat_env: 0.0,
            hat_decay: 0.035,
            hat_hp: OnePoleHp::new(),
            snare_svf: SvfFilter::new(),
            pad_time: 0.0,
            pad_phases_l: [0.0; 4],
            pad_phases_r: [0.0; 4],
            pad_freqs: [
                midi_to_hz(50.0),
                midi_to_hz(57.0),
                midi_to_hz(64.0),
                midi_to_hz(66.0),
            ],
            pad_lp_l: OnePoleLp::new(),
            pad_lp_r: OnePoleLp::new(),
            shimmer_ph: 0.0,
            shimmer_hz: midi_to_hz(81.0),
            shimmer_env: 0.0,
            shimmer_pan: 0.0,
            river_time: 0.0,
            river_voices: [RiverPluckVoice::silent(); 4],
            river_voice_cursor: 0,
            river_water_l: SvfFilter::new(),
            river_water_r: SvfFilter::new(),
            river_breeze_l: OnePoleLp::new(),
            river_breeze_r: OnePoleLp::new(),
            river_tone_lp_l: OnePoleLp::new(),
            river_tone_lp_r: OnePoleLp::new(),
            rng: XorShift64::new(0xA11C_E501_B00B_1E55),
        }
    }

    fn set_mode(&mut self, mode: MusicMode) {
        self.pending_mode = mode;
        if self.mode == MusicMode::Off && mode != MusicMode::Off {
            self.activate_mode(mode);
        }
    }

    fn activate_mode(&mut self, mode: MusicMode) {
        self.mode = mode;
        self.step_timer = 0.0;
        self.step_index = 0;
        self.bass_env = 0.0;
        self.lead_env = 0.0;
        self.kick_env = 0.0;
        self.snare_env = 0.0;
        self.hat_env = 0.0;
        self.shimmer_env = 0.0;
        self.river_time = 0.0;
        self.river_voice_cursor = 0;
        for v in &mut self.river_voices {
            v.env = 0.0;
            v.overtone_env = 0.0;
        }
        if mode != MusicMode::Off {
            self.trigger_current_step();
        }
    }

    #[inline]
    fn next_frame(&mut self) -> (f32, f32) {
        let fade_rate = 1.0 / (0.045 * self.sample_rate);
        if self.pending_mode != self.mode {
            self.crossfade_gain = (self.crossfade_gain - fade_rate).max(0.0);
            if self.crossfade_gain <= 0.0 {
                self.activate_mode(self.pending_mode);
            }
        } else if self.mode != MusicMode::Off {
            self.crossfade_gain = (self.crossfade_gain + fade_rate).min(1.0);
        } else {
            self.crossfade_gain = (self.crossfade_gain - fade_rate).max(0.0);
        }

        if self.mode == MusicMode::Off || self.crossfade_gain <= 0.0 {
            return (0.0, 0.0);
        }

        let (l, r) = match self.mode {
            MusicMode::Off => (0.0, 0.0),
            MusicMode::SurferArcade => self.render_surfer_arcade_frame(),
            MusicMode::DoomMetal => self.render_doom_metal_frame(),
            MusicMode::NarrativeAmbient => self.render_narrative_ambient_frame(),
            MusicMode::RiverFishing => self.render_river_fishing_frame(),
            MusicMode::HorrorAmbient => self.render_horror_ambient_frame(),
        };

        (l * self.crossfade_gain, r * self.crossfade_gain)
    }

    fn trigger_current_step(&mut self) {
        match self.mode {
            MusicMode::Off => {}
            MusicMode::SurferArcade => self.trigger_surfer_step(self.step_index),
            MusicMode::DoomMetal => self.trigger_doom_step(self.step_index),
            MusicMode::NarrativeAmbient => {}
            MusicMode::RiverFishing => self.trigger_river_step(self.step_index),
            MusicMode::HorrorAmbient => {}
        }
    }

    // --- SurferArcade (~132 BPM upbeat retro synth groove) ------------------

    fn trigger_surfer_step(&mut self, step: usize) {
        // 32-step original upbeat synthwave progression (Am -> F -> C -> G)
        const BASS_MIDI: [u8; 32] = [
            45, 57, 45, 57, 45, 57, 43, 55, // Am
            41, 53, 41, 53, 43, 55, 43, 55, // F -> G
            48, 60, 48, 60, 48, 60, 47, 59, // C
            43, 55, 43, 55, 40, 52, 43, 55, // G -> E/G
        ];
        // Bright sparkling arcade arpeggio melody (0 = rest)
        const LEAD_MIDI: [u8; 32] = [
            69, 0, 72, 0, 76, 0, 72, 74, // A4 C5 E5 C5 D5
            72, 0, 69, 0, 71, 0, 74, 0, // C5 A4 B4 D5
            76, 0, 79, 0, 81, 0, 79, 76, // E5 G5 A5 G5 E5
            74, 0, 71, 0, 74, 76, 72, 0, // D5 B4 D5 E5 C5
        ];

        let idx = step % 32;
        self.bass_hz = midi_to_hz(BASS_MIDI[idx] as f32);
        self.bass_env = 1.0;
        self.bass_decay = 0.085;
        self.bass_fifth = false;

        if LEAD_MIDI[idx] != 0 {
            self.lead_hz = midi_to_hz(LEAD_MIDI[idx] as f32);
            self.lead_env = 0.95;
            self.lead_pan = if (idx % 4) < 2 { -0.28 } else { 0.28 };
        }

        // 4-on-the-floor kick
        if idx.is_multiple_of(4) {
            self.kick_env = 1.0;
            self.kick_pitch_env = 1.0;
            self.kick_ph = 0.0;
        }
        // Crisp backbeat snare/clap on beats 2 & 4
        if idx % 8 == 4 {
            self.snare_env = 0.85;
        }
        // Energetic 16th-note hi-hat pulse with offbeat accents
        self.hat_env = if idx % 4 == 2 { 0.85 } else { 0.35 };
        self.hat_decay = if idx % 4 == 2 { 0.055 } else { 0.022 };
    }

    fn render_surfer_arcade_frame(&mut self) -> (f32, f32) {
        let dt = 1.0 / self.sample_rate;
        let step_sec = 60.0 / 132.0 / 4.0;
        self.step_timer += dt;
        if self.step_timer >= step_sec {
            self.step_timer -= step_sec;
            self.step_index = (self.step_index + 1) % 32;
            self.trigger_surfer_step(self.step_index);
        }

        // Pumping synth bass
        let b_dt = self.bass_hz / self.sample_rate;
        self.bass_ph1 = (self.bass_ph1 + b_dt).fract();
        let bass_raw = blep_saw(self.bass_ph1, b_dt) * 0.72 + (TAU * self.bass_ph1).sin() * 0.45;
        let bass_cut = 320.0 + 1600.0 * self.bass_env;
        let bass =
            self.bass_lp.process(bass_raw, bass_cut, self.sample_rate) * self.bass_env * 0.44;
        self.bass_env *= (-dt / self.bass_decay).exp();

        // Sparkly arcade lead
        let l_dt = self.lead_hz / self.sample_rate;
        self.lead_ph = (self.lead_ph + l_dt).fract();
        let lead = (blep_pulse(self.lead_ph, l_dt, 0.32) * 0.55 + tri_wave(self.lead_ph) * 0.45)
            * self.lead_env
            * 0.24;
        self.lead_env *= (-dt / 0.12).exp();

        // Kick + snare + hi-hat
        let (drums_l, drums_r) = self.render_drums(dt, 0.50, 0.28, 0.16);

        let mix_l = (bass + lead * (1.0 - self.lead_pan) + drums_l) * 0.23;
        let mix_r = (bass + lead * (1.0 + self.lead_pan) + drums_r) * 0.23;
        (mix_l, mix_r)
    }

    // --- DoomMetal (~142 BPM E-Phrygian original chugging riff) -------------

    fn trigger_doom_step(&mut self, step: usize) {
        // 32-step original E-Phrygian driving metal bass/guitar riff (E2=40, F2=41, G2=43, A2=45, Bb2=46, B2=47, C3=48)
        const RIFF_MIDI: [u8; 32] = [
            40, 40, 43, 40, 41, 40, 45, 40, // Bar 1a: E-E-G-E | F-E-A-E
            40, 40, 46, 45, 43, 41, 40, 40, // Bar 1b: E-E-Bb-A | G-F-E-E
            40, 40, 48, 47, 40, 40, 45, 43, // Bar 2a: E-E-C-B | E-E-A-G
            41, 41, 43, 41, 40, 38, 40, 35, // Bar 2b: F-F-G-F | E-D-E-B1
        ];
        // Accented power-chord fifth hits (longer sustain + fifth harmonic)
        const ACCENT: [bool; 32] = [
            true, false, true, false, true, false, true, false, true, false, true, true, true,
            false, false, false, true, false, true, true, true, false, true, false, true, false,
            true, false, true, false, true, true,
        ];

        let idx = step % 32;
        self.bass_hz = midi_to_hz(RIFF_MIDI[idx] as f32);
        self.bass_env = if ACCENT[idx] { 1.0 } else { 0.72 };
        self.bass_decay = if ACCENT[idx] { 0.13 } else { 0.052 }; // Palm-mute vs power chord!
        self.bass_fifth = ACCENT[idx];

        // Double-kick gallop metal drum pattern
        let kick_hit = matches!(
            idx,
            0 | 2 | 6 | 8 | 10 | 14 | 16 | 18 | 22 | 24 | 26 | 28 | 30
        );
        if kick_hit {
            self.kick_env = 1.0;
            self.kick_pitch_env = 1.0;
            self.kick_ph = 0.0;
        }

        // Punchy snare on 2 & 4 + brief aggressive fill on step 31
        if idx % 8 == 4 || idx == 31 {
            self.snare_env = 1.0;
        }

        // Driving 8th-note metallic hi-hat / ride
        if idx.is_multiple_of(2) {
            self.hat_env = if idx.is_multiple_of(4) { 0.72 } else { 0.45 };
            self.hat_decay = 0.036;
        }
    }

    fn render_doom_metal_frame(&mut self) -> (f32, f32) {
        let dt = 1.0 / self.sample_rate;
        let step_sec = 60.0 / 142.0 / 4.0;
        self.step_timer += dt;
        if self.step_timer >= step_sec {
            self.step_timer -= step_sec;
            self.step_index = (self.step_index + 1) % 32;
            self.trigger_doom_step(self.step_index);
        }

        // Chugging overdriven E-Phrygian guitar/bass stack
        let dt1 = self.bass_hz / self.sample_rate;
        let dt2 = (self.bass_hz * if self.bass_fifth { 1.4983 } else { 1.005 }) / self.sample_rate;
        self.bass_ph1 = (self.bass_ph1 + dt1).fract();
        self.bass_ph2 = (self.bass_ph2 + dt2).fract();

        let raw_l =
            blep_saw(self.bass_ph1, dt1) * 0.75 + blep_pulse(self.bass_ph2, dt2, 0.42) * 0.55;
        let raw_r = blep_saw(self.bass_ph1, dt1) * 0.70 + blep_saw(self.bass_ph2, dt2) * 0.55;
        let drive = 2.6;
        let dist_l = (raw_l * drive).tanh();
        let dist_r = (raw_r * drive).tanh();

        let cab_cutoff = 650.0 + 1350.0 * self.bass_env;
        let chug_l =
            self.bass_lp.process(dist_l, cab_cutoff, self.sample_rate) * self.bass_env * 0.46;
        let chug_r = (dist_r * 0.40 + chug_l * 0.60) * self.bass_env * 0.46;
        self.bass_env *= (-dt / self.bass_decay).exp();

        let (drums_l, drums_r) = self.render_drums(dt, 0.56, 0.36, 0.14);

        // Kept subtly mixed so DOOM shotguns, explosions, and warden roars always punch clearly!
        let mix_l = (chug_l + drums_l) * 0.21;
        let mix_r = (chug_r + drums_r) * 0.21;
        (mix_l, mix_r)
    }

    // --- NarrativeAmbient (warm fifths/ninths pad shimmer) ------------------

    fn render_narrative_ambient_frame(&mut self) -> (f32, f32) {
        let dt = 1.0 / self.sample_rate;
        self.pad_time += dt;

        // 4-chord luminous fifths/ninths pad cycle (~8 seconds per chord)
        const CHORDS: [[f32; 4]; 4] = [
            [50.0, 57.0, 64.0, 66.0], // Dadd9 (D3 A3 E4 F#4)
            [47.0, 54.0, 61.0, 62.0], // Bm9   (B2 F#3 C#4 D4)
            [43.0, 50.0, 57.0, 59.0], // Gmaj9 (G2 D3 A3 B3)
            [45.0, 52.0, 59.0, 61.0], // Aadd9 (A2 E3 B3 C#4)
        ];
        const SHIMMER_NOTES: [f32; 6] = [74.0, 76.0, 78.0, 81.0, 83.0, 86.0];

        let chord_idx = ((self.pad_time / 8.0) as usize) % CHORDS.len();
        let target = CHORDS[chord_idx];
        let glide = 1.0 - (-dt / 0.85).exp();

        let lfo = (TAU * 0.14 * self.pad_time).sin();
        let mut pad_l = 0.0_f32;
        let mut pad_r = 0.0_f32;

        for k in 0..4 {
            let target_hz = midi_to_hz(target[k]);
            self.pad_freqs[k] += (target_hz - self.pad_freqs[k]) * glide;
            let detune = 1.0 + 0.0025 * ((k as f32) - 1.5) + 0.0012 * lfo;
            self.pad_phases_l[k] =
                (self.pad_phases_l[k] + (self.pad_freqs[k] * detune) * dt).fract();
            self.pad_phases_r[k] =
                (self.pad_phases_r[k] + (self.pad_freqs[k] / detune) * dt).fract();

            let wl =
                (TAU * self.pad_phases_l[k]).sin() * 0.65 + tri_wave(self.pad_phases_l[k]) * 0.35;
            let wr =
                (TAU * self.pad_phases_r[k]).sin() * 0.65 + tri_wave(self.pad_phases_r[k]) * 0.35;
            pad_l += wl * 0.25;
            pad_r += wr * 0.25;
        }

        // Periodic gentle pentatonic sparkle shimmer every ~2.6s
        self.step_timer += dt;
        if self.step_timer >= 2.6 {
            self.step_timer -= 2.6;
            self.step_index = (self.step_index + 1) % SHIMMER_NOTES.len();
            self.shimmer_hz = midi_to_hz(SHIMMER_NOTES[self.step_index]);
            self.shimmer_env = 0.45;
            self.shimmer_pan = if self.step_index.is_multiple_of(2) {
                -0.45
            } else {
                0.45
            };
        }
        self.shimmer_ph = (self.shimmer_ph + self.shimmer_hz * dt).fract();
        let shim = ((TAU * self.shimmer_ph).sin() * 0.75
            + (TAU * self.shimmer_ph * 2.0).sin() * 0.25)
            * self.shimmer_env
            * 0.22;
        self.shimmer_env *= (-dt / 0.85).exp();

        let filter_hz = 620.0 + 340.0 * (TAU * 0.09 * self.pad_time).sin();
        let warm_l = self.pad_lp_l.process(pad_l, filter_hz, self.sample_rate)
            + shim * (1.0 - self.shimmer_pan);
        let warm_r = self.pad_lp_r.process(pad_r, filter_hz, self.sample_rate)
            + shim * (1.0 + self.shimmer_pan);

        (warm_l * 0.22, warm_r * 0.22)
    }

    // --- RiverFishing (riverside acoustic/kalimba + flowing-water bed) ------

    fn render_horror_ambient_frame(&mut self) -> (f32, f32) {
        self.river_time += 1.0 / self.sample_rate;
        let t = self.river_time;
        // Deep unsettling C1/C#1 beating sub-drone + hollow cold forest wind + faint distant metallic shimmer
        let sub_a = (TAU * 36.71 * t).sin();
        let sub_b = (TAU * 38.89 * t + 0.7).sin();
        let drone = (sub_a * 0.52 + sub_b * 0.48) * (0.65 + 0.35 * (t * 0.19).sin());

        let eerie_pad = ((TAU * 155.56 * t).sin() * 0.5 + (TAU * 220.0 * t).sin() * 0.5)
            * (0.25 + 0.75 * ((t * 0.11).sin() * 0.5 + 0.5))
            * 0.18;

        let n_l = self.rng.next_bipolar();
        let n_r = self.rng.next_bipolar();
        let wind_hz = 220.0 + (t * 0.27).sin() * 90.0;
        let (_, wind_l, _) = self.river_water_l.process(n_l, wind_hz, 2.4, self.sample_rate);
        let (_, wind_r, _) = self.river_water_r.process(n_r, wind_hz * 1.07, 2.4, self.sample_rate);

        let l = (drone * 0.22 + eerie_pad + wind_l * 0.18) * 0.72;
        let r = (drone * 0.22 - eerie_pad * 0.8 + wind_r * 0.18) * 0.72;
        (l, r)
    }

    fn trigger_river_step(&mut self, step: usize) {
        // 32-step peaceful G-major riverside progression (Gmaj -> Em7 -> Cadd9 -> D6/9)
        const BASS_MIDI: [u8; 32] = [
            55, 0, 0, 0, 62, 0, 0, 0, // G3 -> D4
            52, 0, 0, 0, 59, 0, 0, 0, // E3 -> B3
            48, 0, 0, 0, 55, 0, 0, 0, // C3 -> G3
            50, 0, 0, 0, 57, 0, 0, 0, // D3 -> A3
        ];
        // Cozy G-major pentatonic kalimba arpeggio (0 = breathing rest)
        const KALIMBA_MIDI: [u8; 32] = [
            67, 71, 74, 0, 76, 74, 71, 0, // G4 B4 D5 . E5 D5 B4 .
            64, 67, 71, 0, 74, 71, 69, 0, // E4 G4 B4 . D5 B4 A4 .
            64, 67, 74, 0, 76, 74, 71, 0, // E4 G4 D5 . E5 D5 B4 .
            69, 74, 76, 0, 79, 76, 74, 71, // A4 D5 E5 . G5 E5 D5 B4
        ];
        const PANS: [f32; 4] = [-0.34, 0.14, 0.34, -0.16];

        let idx = step % 32;
        if BASS_MIDI[idx] != 0 {
            self.river_voices[0] = RiverPluckVoice {
                phase: 0.0,
                hz: midi_to_hz(BASS_MIDI[idx] as f32),
                env: 0.85,
                overtone_env: 1.0,
                decay: 0.95,
                pan: if idx.is_multiple_of(8) { -0.10 } else { 0.10 },
                is_bass: true,
            };
        }

        if KALIMBA_MIDI[idx] != 0 {
            let slot = 1 + self.river_voice_cursor;
            self.river_voice_cursor = (self.river_voice_cursor + 1) % 3;
            self.river_voices[slot] = RiverPluckVoice {
                phase: 0.0,
                hz: midi_to_hz(KALIMBA_MIDI[idx] as f32),
                env: if idx.is_multiple_of(4) { 0.92 } else { 0.74 },
                overtone_env: 1.0,
                decay: 0.56,
                pan: PANS[idx % PANS.len()],
                is_bass: false,
            };
        }
    }

    fn render_river_fishing_frame(&mut self) -> (f32, f32) {
        let dt = 1.0 / self.sample_rate;
        self.river_time += dt;

        // Relaxed ~84 BPM eighth-note riverside fingerpicking groove
        let step_sec = 60.0 / 84.0 / 2.0;
        self.step_timer += dt;
        if self.step_timer >= step_sec {
            self.step_timer -= step_sec;
            self.step_index = (self.step_index + 1) % 32;
            self.trigger_river_step(self.step_index);
        }

        let mut pluck_l = 0.0_f32;
        let mut pluck_r = 0.0_f32;
        for voice in &mut self.river_voices {
            if voice.env <= 1.0e-5 {
                continue;
            }
            voice.phase = (voice.phase + voice.hz * dt).fract();
            let s = if voice.is_bass {
                let body = (TAU * voice.phase).sin() * 0.68
                    + tri_wave(voice.phase) * 0.22
                    + (TAU * voice.phase * 2.0).sin() * 0.16 * voice.overtone_env
                    + (TAU * voice.phase * 3.0).sin() * 0.05 * voice.overtone_env;
                body * voice.env * 0.44
            } else {
                let ot = voice.overtone_env;
                let tine = (TAU * voice.phase).sin() * 0.72
                    + (TAU * voice.phase * 2.0).sin() * 0.18 * ot
                    + (TAU * voice.phase * 2.92).sin() * 0.09 * ot * ot;
                tine * voice.env * 0.38
            };
            pluck_l += s * (1.0 - voice.pan);
            pluck_r += s * (1.0 + voice.pan);

            voice.env *= (-dt / voice.decay).exp();
            voice.overtone_env *= (-dt / 0.095).exp();
        }

        let warm_l = self
            .river_tone_lp_l
            .process(pluck_l, 2950.0, self.sample_rate);
        let warm_r = self
            .river_tone_lp_r
            .process(pluck_r, 2950.0, self.sample_rate);

        // Gentle soft flowing-water & riverside breeze bed
        let lfo_l = (TAU * 0.17 * self.river_time).sin();
        let lfo_r = (TAU * 0.23 * self.river_time + 1.4).sin();
        let (w_lpl, w_bpl, _) = self.river_water_l.process(
            self.rng.next_bipolar(),
            460.0 + 150.0 * lfo_l,
            1.15,
            self.sample_rate,
        );
        let (w_lpr, w_bpr, _) = self.river_water_r.process(
            self.rng.next_bipolar(),
            510.0 + 165.0 * lfo_r,
            1.15,
            self.sample_rate,
        );
        let breeze_l = self.river_breeze_l.process(
            w_lpl * 0.45 + w_bpl * 0.55,
            1150.0 + 260.0 * lfo_r,
            self.sample_rate,
        );
        let breeze_r = self.river_breeze_r.process(
            w_lpr * 0.45 + w_bpr * 0.55,
            1220.0 + 260.0 * lfo_l,
            self.sample_rate,
        );
        let bed_swell = 0.85 + 0.15 * (TAU * 0.09 * self.river_time).sin();
        let water_l = breeze_l * 0.22 * bed_swell;
        let water_r = breeze_r * 0.22 * bed_swell;

        // Subtle ~18% mix so water splashes, fish bites, and catch fanfare sparkle clearly!
        ((warm_l + water_l) * 0.18, (warm_r + water_r) * 0.18)
    }

    // --- Shared Real-Time Drum Synth ----------------------------------------

    #[inline]
    fn render_drums(
        &mut self,
        dt: f32,
        kick_gain: f32,
        snare_gain: f32,
        hat_gain: f32,
    ) -> (f32, f32) {
        // Punchy analog-style kick
        let kick_hz = 46.0 + 135.0 * self.kick_pitch_env;
        self.kick_ph += TAU * kick_hz * dt;
        let kick = (self.kick_ph.sin() * 1.45).tanh() * self.kick_env * kick_gain;
        self.kick_env *= (-dt / 0.085).exp();
        self.kick_pitch_env *= (-dt / 0.022).exp();

        // Crisp snare (snappy bandpass noise + mid-body tone)
        let n = self.rng.next_bipolar();
        let (_, snare_noise, _) = self.snare_svf.process(n, 1750.0, 1.3, self.sample_rate);
        self.snare_tone_ph += TAU * 195.0 * dt;
        let snare =
            (snare_noise * 0.75 + self.snare_tone_ph.sin() * 0.35) * self.snare_env * snare_gain;
        self.snare_env *= (-dt / 0.068).exp();

        // Crisp high-passed hi-hat
        let hat_raw = self
            .hat_hp
            .process(self.rng.next_bipolar(), 6400.0, self.sample_rate);
        let hat = hat_raw * self.hat_env * hat_gain;
        self.hat_env *= (-dt / self.hat_decay).exp();

        (
            kick + snare * 0.96 + hat * 1.12,
            kick + snare * 1.04 + hat * 0.88,
        )
    }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sfx_renders_finite_bounded_non_silent_audio() {
        for &rate in &[44_100_u32, 48_000_u32] {
            for sfx in StudioSfx::ALL {
                let samples = render_sfx_preview(sfx, rate);
                assert!(
                    !samples.is_empty(),
                    "{sfx:?} produced empty buffer at {rate} Hz"
                );
                let mut peak = 0.0_f32;
                let mut sum_sq = 0.0_f64;
                for &s in &samples {
                    assert!(
                        s.is_finite(),
                        "{sfx:?} produced non-finite sample {s} at {rate} Hz"
                    );
                    assert!(
                        (-1.0..=1.0).contains(&s),
                        "{sfx:?} sample {s} out of [-1.0, 1.0] at {rate} Hz"
                    );
                    peak = peak.max(s.abs());
                    sum_sq += (s as f64) * (s as f64);
                }
                let rms = (sum_sq / samples.len() as f64).sqrt();
                assert!(peak >= 0.08, "{sfx:?} too quiet (peak={peak}) at {rate} Hz");
                assert!(rms >= 0.01, "{sfx:?} RMS too low (rms={rms}) at {rate} Hz");
                // Edge polish guarantees click-free ending near zero.
                let last = samples[samples.len() - 1].abs();
                assert!(
                    last < 0.02,
                    "{sfx:?} tail sample {last} should fade cleanly to zero"
                );
            }
        }
    }

    #[test]
    fn render_sfx_preview_handles_zero_sample_rate_safely() {
        assert!(render_sfx_preview(StudioSfx::CoinPickup, 0).is_empty());
    }

    #[test]
    fn doom_shotgun_contains_blast_and_double_pump_action_clacks() {
        let sr = 48_000_u32;
        let samples = render_sfx_preview(StudioSfx::DoomShotgun, sr);
        let peak_in = |start_s: f32, end_s: f32| -> f32 {
            let a = (start_s * sr as f32) as usize;
            let b = ((end_s * sr as f32) as usize).min(samples.len());
            samples[a..b]
                .iter()
                .fold(0.0_f32, |acc, &x| acc.max(x.abs()))
        };
        let blast_peak = peak_in(0.00, 0.08);
        let pump1_peak = peak_in(0.255, 0.31);
        let pump2_peak = peak_in(0.395, 0.45);
        assert!(blast_peak > 0.45, "shotgun blast too weak: {blast_peak}");
        assert!(
            pump1_peak > 0.12,
            "pump clack #1 (+0.26s) missing: {pump1_peak}"
        );
        assert!(
            pump2_peak > 0.12,
            "pump clack #2 (+0.40s) missing: {pump2_peak}"
        );
    }

    #[test]
    fn multichannel_8ch_yeti_classic_writes_stereo_and_zeroes_extra_channels() {
        let sr = 48_000_u32;
        let bank = Arc::new(SfxBank::generate(sr));
        let mut mixer = AudioMixerState::new(sr, bank);
        mixer.trigger_sfx(StudioSfx::CoinPickup, 1.0);
        mixer.set_music(MusicMode::SurferArcade);

        let frames = 2048;
        let channels = 8;
        let mut buf = vec![0.99_f32; frames * channels];
        mixer.mix_interleaved(&mut buf, channels);

        let mut ch0_peak = 0.0_f32;
        let mut ch1_peak = 0.0_f32;
        for f in 0..frames {
            let base = f * channels;
            let l = buf[base];
            let r = buf[base + 1];
            assert!(l.is_finite() && (-1.0..=1.0).contains(&l));
            assert!(r.is_finite() && (-1.0..=1.0).contains(&r));
            ch0_peak = ch0_peak.max(l.abs());
            ch1_peak = ch1_peak.max(r.abs());
            for ch in 2..channels {
                assert_eq!(
                    buf[base + ch],
                    0.0_f32,
                    "channel {ch} must be pure silence on 8ch output (frame {f})"
                );
            }
        }
        assert!(ch0_peak > 0.1, "ch0 left should carry active stereo audio");
        assert!(ch1_peak > 0.1, "ch1 right should carry active stereo audio");
    }

    #[test]
    fn sample_formats_f32_i16_u16_and_mono_downmix_work_cleanly() {
        let sr = 48_000_u32;
        let bank = Arc::new(SfxBank::generate(sr));

        // 1-channel mono f32
        let mut mixer_mono = AudioMixerState::new(sr, Arc::clone(&bank));
        mixer_mono.trigger_sfx(StudioSfx::DoomShotgun, 1.0);
        let mut mono = vec![0.0_f32; 1024];
        mixer_mono.mix_interleaved(&mut mono, 1);
        assert!(mono.iter().any(|&s| s.abs() > 0.1));
        assert!(
            mono.iter()
                .all(|&s| s.is_finite() && (-1.0..=1.0).contains(&s))
        );

        // 4-channel i16
        let mut mixer_i16 = AudioMixerState::new(sr, Arc::clone(&bank));
        mixer_i16.trigger_sfx(StudioSfx::DoomPlasma, 1.0);
        let mut buf_i16 = vec![1234_i16; 512 * 4];
        mixer_i16.mix_interleaved(&mut buf_i16, 4);
        assert!(buf_i16.chunks_exact(4).any(|f| f[0].abs() > 1000));
        assert!(buf_i16.chunks_exact(4).all(|f| f[2] == 0 && f[3] == 0));

        // 6-channel u16 (equilibrium silence must be 32768, never 0!)
        let mut mixer_u16 = AudioMixerState::new(sr, Arc::clone(&bank));
        mixer_u16.trigger_sfx(StudioSfx::TriggerChime, 1.0);
        let mut buf_u16 = vec![0_u16; 512 * 6];
        mixer_u16.mix_interleaved(&mut buf_u16, 6);
        let u16_eq = <u16 as cpal::Sample>::from_sample(0.0_f32);
        assert_eq!(u16_eq, 32_768);
        assert!(
            buf_u16
                .chunks_exact(6)
                .any(|f| (f[0] as i32 - u16_eq as i32).abs() > 500)
        );
        assert!(
            buf_u16
                .chunks_exact(6)
                .all(|f| f[2..6].iter().all(|&s| s == u16_eq))
        );
    }

    #[test]
    fn all_music_modes_render_cleanly_and_off_is_silent() {
        let sr = 48_000_u32;
        let bank = Arc::new(SfxBank::generate(sr));

        assert_eq!(MusicMode::ALL.len(), MusicMode::COUNT);
        for mode in MusicMode::ALL {
            assert_eq!(MusicMode::from_u8(mode.to_u8()), mode);
        }

        for mode in [
            MusicMode::SurferArcade,
            MusicMode::DoomMetal,
            MusicMode::NarrativeAmbient,
            MusicMode::RiverFishing,
            MusicMode::HorrorAmbient,
        ] {
            let mut mixer = AudioMixerState::new(sr, Arc::clone(&bank));
            mixer.set_music(mode);
            let seconds = if mode == MusicMode::RiverFishing {
                12
            } else {
                1
            };
            let mut buf = vec![0.0_f32; sr as usize * seconds * 2];
            mixer.mix_interleaved(&mut buf, 2);
            let peak = buf.iter().fold(0.0_f32, |acc, &x| acc.max(x.abs()));
            let rms = (buf.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>()
                / buf.len() as f64)
                .sqrt();
            assert!(
                buf.iter()
                    .all(|&x| x.is_finite() && (-1.0..=1.0).contains(&x)),
                "{mode:?} emitted invalid sample"
            );
            assert!(
                peak > 0.02 && peak < 0.85,
                "{mode:?} music level out of expected subtle range: peak={peak}"
            );
            assert!(rms > 0.005, "{mode:?} RMS unexpectedly silent: rms={rms}");
            if mode == MusicMode::RiverFishing {
                assert!(
                    peak < 0.30,
                    "RiverFishing bed should remain subtle (~18% mix) so SFX sparkle: peak={peak}"
                );
            }
        }

        let mut silent_mixer = AudioMixerState::new(sr, bank);
        silent_mixer.set_music(MusicMode::Off);
        let mut buf = vec![1.0_f32; 1024 * 2];
        silent_mixer.mix_interleaved(&mut buf, 2);
        assert!(buf.iter().all(|&x| x == 0.0));
    }

    #[test]
    fn cozy_fishing_typewriter_and_physics_sfx_have_expected_durations_and_character() {
        let sr = 48_000_u32;
        assert_eq!(StudioSfx::COUNT, 45);
        for (expected_idx, sfx) in StudioSfx::ALL.iter().enumerate() {
            assert_eq!(sfx.index(), expected_idx);
        }

        let expected_ms: [(StudioSfx, f32); 9] = [
            (StudioSfx::TypewriterTick, 22.0),
            (StudioSfx::FishCast, 220.0),
            (StudioSfx::WaterSplash, 260.0),
            (StudioSfx::FishBite, 200.0),
            (StudioSfx::ReelClick, 35.0),
            (StudioSfx::CatchFanfare, 780.0),
            (StudioSfx::FishEscaped, 340.0),
            (StudioSfx::RowOar, 280.0),
            (StudioSfx::PhysicsThud, 110.0),
        ];

        for (sfx, target_ms) in expected_ms {
            let samples = render_sfx_preview(sfx, sr);
            let actual_ms = samples.len() as f32 * 1000.0 / sr as f32;
            assert!(
                (actual_ms - target_ms).abs() < 4.0,
                "{sfx:?} duration {actual_ms:.1} ms deviates from target {target_ms:.1} ms"
            );
        }

        // TypewriterTick must stay cozy/gentle rather than harsh/clipping at rapid 34 chars/s.
        let tick = render_sfx_preview(StudioSfx::TypewriterTick, sr);
        let tick_peak = tick.iter().fold(0.0_f32, |acc, &x| acc.max(x.abs()));
        assert!(
            (0.10..=0.60).contains(&tick_peak),
            "TypewriterTick peak should be warm & gentle, got {tick_peak}"
        );

        // CatchFanfare should carry energy across ascending arpeggio and blooming final chord.
        let fanfare = render_sfx_preview(StudioSfx::CatchFanfare, sr);
        let peak_in = |buf: &[f32], start_s: f32, end_s: f32| -> f32 {
            let a = (start_s * sr as f32) as usize;
            let b = ((end_s * sr as f32) as usize).min(buf.len());
            buf[a..b].iter().fold(0.0_f32, |acc, &x| acc.max(x.abs()))
        };
        assert!(peak_in(&fanfare, 0.00, 0.14) > 0.15);
        assert!(peak_in(&fanfare, 0.21, 0.36) > 0.15);
        assert!(peak_in(&fanfare, 0.38, 0.68) > 0.20);

        // FishEscaped should have both notes of its descending two-note sigh.
        let escaped = render_sfx_preview(StudioSfx::FishEscaped, sr);
        assert!(peak_in(&escaped, 0.00, 0.10) > 0.12);
        assert!(peak_in(&escaped, 0.13, 0.28) > 0.12);

        // RiverFishing on 8-channel Yeti Classic output must keep ch2..8 exact silence.
        let bank = Arc::new(SfxBank::generate(sr));
        let mut mixer = AudioMixerState::new(sr, bank);
        mixer.set_music(MusicMode::RiverFishing);
        mixer.trigger_sfx(StudioSfx::WaterSplash, 1.0);
        let mut buf_8ch = vec![0.5_f32; 2048 * 8];
        mixer.mix_interleaved(&mut buf_8ch, 8);
        assert!(buf_8ch.chunks_exact(8).all(|f| f[0].is_finite()
            && f[1].is_finite()
            && (-1.0..=1.0).contains(&f[0])
            && (-1.0..=1.0).contains(&f[1])
            && f[2..8].iter().all(|&c| c == 0.0_f32)));
    }

    #[test]
    fn soft_clipper_and_voice_stealing_never_clip_under_heavy_polyphony() {
        let sr = 48_000_u32;
        let bank = Arc::new(SfxBank::generate(sr));
        let mut mixer = AudioMixerState::new(sr, bank);
        mixer.set_target_gain(1.0, false);

        // Fire 40 loud voices (exceeding MAX_VOICES = 24)
        for i in 0..40 {
            let sfx = StudioSfx::ALL[i % StudioSfx::COUNT];
            mixer.trigger_sfx(sfx, 2.0);
        }
        let active_count = mixer.voices.iter().filter(|v| v.active).count();
        assert!(active_count <= MAX_VOICES);

        let mut buf = vec![0.0_f32; 8192 * 2];
        mixer.mix_interleaved(&mut buf, 2);
        for &s in &buf {
            assert!(s.is_finite() && (-1.0..=1.0).contains(&s));
        }
    }

    #[test]
    fn volume_clamping_and_mute_ramp_work() {
        let sr = 48_000_u32;
        let bank = Arc::new(SfxBank::generate(sr));
        let mut mixer = AudioMixerState::new(sr, bank);
        mixer.set_music(MusicMode::DoomMetal);
        mixer.set_target_gain(f32::NAN, false);
        assert!((mixer.target_gain - DEFAULT_VOLUME).abs() < 1.0e-6);

        mixer.set_target_gain(5.0, false);
        assert_eq!(mixer.target_gain, 1.0);

        mixer.set_target_gain(1.0, true);
        let mut buf = vec![0.0_f32; 8192 * 2];
        mixer.mix_interleaved(&mut buf, 2);
        // After ~170ms ramp, muted output settles to exact silence.
        let tail_peak = buf[buf.len() - 512..]
            .iter()
            .fold(0.0_f32, |acc, &x| acc.max(x.abs()));
        assert!(
            tail_peak < 1.0e-5,
            "muted output did not silence: {tail_peak}"
        );
    }
}
