//! Pure-Rust audio waveform envelope, multi-channel peak builder, and shared audio catalog types.
//!
//! `studio-editor` stays decoupled from Horizon and `symphonia`: `studio-engine` decodes WAV,
//! OGG Vorbis (including legal local Minecraft sounds), MP3, and FLAC asynchronously off the UI
//! thread and feeds [`AudioDecodeState`] envelopes and [`McSoundCatalogEntry`] metadata here.

use std::path::Path;

/// Decoded audio waveform envelope cached for crisp UI rendering and clip width calculation.
#[derive(Clone, Debug)]
pub struct AudioWaveform {
    pub path: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub duration_secs: f64,
    /// Peak amplitude bins in `0.0..=1.0` across the full clip duration (max across all channels).
    pub peaks: Vec<f32>,
}

/// Asynchronous decode status for a cached audio clip key (prevents per-frame disk retry storms).
#[derive(Clone, Debug)]
pub enum AudioDecodeState {
    Loading,
    Ready(AudioWaveform),
    Failed(String),
}

/// Metadata for a registered Minecraft sound event resolved at runtime from the user's
/// locally prepared legal Minecraft resources / active resource packs (never redistributed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McSoundCatalogEntry {
    pub id: String,
    pub category: String,
    pub subtitle: Option<String>,
    pub variants: Vec<String>,
    pub stream: bool,
    pub attenuation_distance: i32,
}

/// Describes a built-in / showcase logical cue that creators can override modularly with
/// a custom audio file or a legal runtime Minecraft sound event.
#[derive(Clone, Copy, Debug)]
pub struct BuiltinAudioCue {
    pub key: &'static str,
    pub label: &'static str,
    pub category: &'static str,
    pub default_sfx: &'static str,
    pub suggested_mc_sound: &'static str,
}

/// Curated list of replaceable engine & showcase sound cues shown in the Overrides panel.
pub const BUILTIN_AUDIO_CUES: &[BuiltinAudioCue] = &[
    BuiltinAudioCue {
        key: "cave_fall.floor_break",
        label: "Cave Fall — Floor Shatter",
        category: "Animation",
        default_sfx: "doom_shotgun",
        suggested_mc_sound: "minecraft:block.deepslate.break",
    },
    BuiltinAudioCue {
        key: "cave_fall.whoosh",
        label: "Cave Fall — Drop Whoosh",
        category: "Animation",
        default_sfx: "lane_swipe",
        suggested_mc_sound: "minecraft:item.elytra.flying",
    },
    BuiltinAudioCue {
        key: "cave_fall.impact",
        label: "Cave Fall — Landing Impact",
        category: "Animation",
        default_sfx: "physics_thud",
        suggested_mc_sound: "minecraft:entity.player.big_fall",
    },
    BuiltinAudioCue {
        key: "voxel.place",
        label: "Voxel Editor — Block Place",
        category: "Editor",
        default_sfx: "block_place",
        suggested_mc_sound: "minecraft:block.stone.place",
    },
    BuiltinAudioCue {
        key: "voxel.break",
        label: "Voxel Editor — Block Break",
        category: "Editor",
        default_sfx: "block_break",
        suggested_mc_sound: "minecraft:block.stone.break",
    },
    BuiltinAudioCue {
        key: "ui.click",
        label: "UI — Button Click",
        category: "Editor",
        default_sfx: "ui_click",
        suggested_mc_sound: "minecraft:ui.button.click",
    },
    BuiltinAudioCue {
        key: "dialogue.typewriter",
        label: "Dialogue — Typewriter Tick",
        category: "Narrative",
        default_sfx: "typewriter_tick",
        suggested_mc_sound: "minecraft:block.wooden_button.click_on",
    },
    BuiltinAudioCue {
        key: "dialogue.confirm",
        label: "Dialogue — Confirm Choice",
        category: "Narrative",
        default_sfx: "dialogue_confirm",
        suggested_mc_sound: "minecraft:entity.experience_orb.pickup",
    },
    BuiltinAudioCue {
        key: "trigger.chime",
        label: "Trigger Zone — Chime",
        category: "Gameplay",
        default_sfx: "trigger_chime",
        suggested_mc_sound: "minecraft:block.note_block.chime",
    },
    BuiltinAudioCue {
        key: "gameplay.coin",
        label: "Gameplay — Coin / Pickup",
        category: "Gameplay",
        default_sfx: "coin_pickup",
        suggested_mc_sound: "minecraft:entity.experience_orb.pickup",
    },
    BuiltinAudioCue {
        key: "gameplay.jump",
        label: "Gameplay — Jump",
        category: "Gameplay",
        default_sfx: "jump",
        suggested_mc_sound: "minecraft:entity.slime.jump",
    },
    BuiltinAudioCue {
        key: "gameplay.explosion",
        label: "Gameplay — Explosion / Shatter",
        category: "Gameplay",
        default_sfx: "doom_creeper_explode",
        suggested_mc_sound: "minecraft:entity.generic.explode",
    },
    BuiltinAudioCue {
        key: "gameplay.warden_roar",
        label: "Gameplay — Boss / Warden Roar",
        category: "Gameplay",
        default_sfx: "warden_roar",
        suggested_mc_sound: "minecraft:entity.warden.roar",
    },
    BuiltinAudioCue {
        key: "gameplay.fanfare",
        label: "Gameplay — Victory Fanfare",
        category: "Gameplay",
        default_sfx: "catch_fanfare",
        suggested_mc_sound: "minecraft:ui.toast.challenge_complete",
    },
];

/// Available built-in procedural synth keys shown in Inspector dropdowns.
pub const STUDIO_SFX_KEYS: &[(&str, &str)] = &[
    ("ui_click", "UI Click"),
    ("block_place", "Block Place"),
    ("block_break", "Block Break"),
    ("trigger_chime", "Trigger Chime"),
    ("dialogue_blip", "Dialogue Blip"),
    ("dialogue_confirm", "Dialogue Confirm"),
    ("typewriter_tick", "Typewriter Tick"),
    ("coin_pickup", "Coin Pickup"),
    ("lane_swipe", "Whoosh / Swipe"),
    ("jump", "Jump"),
    ("duck_slide", "Slide"),
    ("warden_roar", "Warden Roar"),
    ("startle_sting", "Startle Sting"),
    ("stumble_crash", "Stumble Crash"),
    ("busted_alarm", "Alarm"),
    ("doom_shotgun", "Heavy Impact / Shatter"),
    ("doom_creeper_explode", "Explosion"),
    ("doom_creeper_hiss", "Hiss"),
    ("doom_enemy_hit", "Hit Impact"),
    ("doom_pickup", "Item Pickup"),
    ("doom_victory", "Victory Fanfare"),
    ("fish_cast", "Bow / Cast"),
    ("water_splash", "Water Splash"),
    ("catch_fanfare", "Catch Fanfare"),
    ("physics_thud", "Physics Thud"),
];

impl AudioWaveform {
    /// Builds a normalized peak envelope from stereo `f32` frames (`[L, R]`) across all channels.
    pub fn from_stereo_f32(
        label: String,
        sample_rate: u32,
        channels: u16,
        samples: &[[f32; 2]],
        num_bins: usize,
    ) -> Self {
        let sr = sample_rate.max(1);
        let total_frames = samples.len();
        let duration_secs = total_frames as f64 / sr as f64;
        let bins = num_bins.clamp(16, 1024);
        let mut peaks = vec![0.0f32; bins];
        if total_frames > 0 {
            for (bin_idx, peak_slot) in peaks.iter_mut().enumerate() {
                let f0 = (bin_idx * total_frames) / bins;
                let f1 = (((bin_idx + 1) * total_frames) / bins)
                    .max(f0 + 1)
                    .min(total_frames);
                let step = ((f1 - f0) / 128).max(1);
                let mut max_amp = 0.0f32;
                let mut f = f0;
                while f < f1 {
                    let [l, r] = samples[f];
                    let amp = l.abs().max(r.abs());
                    if amp > max_amp {
                        max_amp = amp;
                    }
                    f += step;
                }
                *peak_slot = max_amp.clamp(0.0, 1.0);
            }
        }
        Self {
            path: label,
            sample_rate: sr,
            channels: channels.max(1),
            duration_secs,
            peaks,
        }
    }

    /// Parses a `.wav` file from disk into a normalized peak envelope with `num_bins` columns.
    pub fn load_wav(path: &Path, num_bins: usize) -> Result<Self, String> {
        let bytes = std::fs::read(path)
            .map_err(|e| format!("Failed to read WAV {}: {e}", path.display()))?;
        Self::parse_wav_bytes(&bytes, path.display().to_string(), num_bins)
    }

    pub fn parse_wav_bytes(
        bytes: &[u8],
        path_label: String,
        num_bins: usize,
    ) -> Result<Self, String> {
        if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err("Not a valid RIFF/WAVE file".to_string());
        }

        let mut audio_format = 1u16;
        let mut channels = 1u16;
        let mut sample_rate = 44100u32;
        let mut bits_per_sample = 16u16;
        let mut data_slice: Option<&[u8]> = None;

        let mut offset = 12usize;
        while offset + 8 <= bytes.len() {
            let chunk_id = &bytes[offset..offset + 4];
            let chunk_len = u32::from_le_bytes([
                bytes[offset + 4],
                bytes[offset + 5],
                bytes[offset + 6],
                bytes[offset + 7],
            ]) as usize;
            let body_start = offset + 8;
            let body_end = (body_start + chunk_len).min(bytes.len());
            let body = &bytes[body_start..body_end];

            if chunk_id == b"fmt " && body.len() >= 16 {
                audio_format = u16::from_le_bytes([body[0], body[1]]);
                channels = u16::from_le_bytes([body[2], body[3]]).max(1);
                sample_rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]).max(1);
                bits_per_sample = u16::from_le_bytes([body[14], body[15]]);
                if audio_format == 0xFFFE && body.len() >= 26 {
                    // WAVE_FORMAT_EXTENSIBLE: subformat GUID starts at offset 24 (first 2 bytes = PCM/IEEE).
                    audio_format = u16::from_le_bytes([body[24], body[25]]);
                }
            } else if chunk_id == b"data" {
                data_slice = Some(body);
            }

            let next = body_start.saturating_add(chunk_len).saturating_add(chunk_len & 1);
            if next <= offset {
                break;
            }
            offset = next;
        }

        let data = data_slice.ok_or_else(|| "WAV file missing 'data' chunk".to_string())?;
        let bytes_per_sample = (bits_per_sample as usize / 8).max(1);
        let frame_stride = bytes_per_sample * channels as usize;
        if frame_stride == 0 {
            return Err("Invalid WAV sample stride".to_string());
        }
        let total_frames = data.len() / frame_stride;
        let duration_secs = total_frames as f64 / sample_rate as f64;

        let bins = num_bins.clamp(16, 1024);
        let mut peaks = vec![0.0f32; bins];
        if total_frames > 0 {
            for (bin_idx, peak_slot) in peaks.iter_mut().enumerate() {
                let f0 = (bin_idx * total_frames) / bins;
                let f1 = (((bin_idx + 1) * total_frames) / bins)
                    .max(f0 + 1)
                    .min(total_frames);
                let step = ((f1 - f0) / 128).max(1);
                let mut max_amp = 0.0f32;
                let mut f = f0;
                while f < f1 {
                    let frame_base = f * frame_stride;
                    for ch in 0..channels as usize {
                        let base = frame_base + ch * bytes_per_sample;
                        let amp = read_sample_abs(data, base, audio_format, bits_per_sample);
                        if amp > max_amp {
                            max_amp = amp;
                        }
                    }
                    f += step;
                }
                *peak_slot = max_amp.clamp(0.0, 1.0);
            }
        }

        Ok(Self {
            path: path_label,
            sample_rate,
            channels,
            duration_secs,
            peaks,
        })
    }
}

fn read_sample_abs(data: &[u8], base: usize, fmt: u16, bits: u16) -> f32 {
    match (fmt, bits) {
        (1, 8) => data
            .get(base)
            .map(|&b| ((b as f32 - 128.0) / 128.0).abs())
            .unwrap_or(0.0),
        (1, 16) => {
            if base + 2 <= data.len() {
                let s = i16::from_le_bytes([data[base], data[base + 1]]);
                (s as f32 / 32768.0).abs()
            } else {
                0.0
            }
        }
        (1, 24) => {
            if base + 3 <= data.len() {
                let sign = if data[base + 2] & 0x80 != 0 {
                    0xFF
                } else {
                    0x00
                };
                let s = i32::from_le_bytes([data[base], data[base + 1], data[base + 2], sign]);
                (s as f32 / 8_388_608.0).abs()
            } else {
                0.0
            }
        }
        (1, 32) => {
            if base + 4 <= data.len() {
                let s = i32::from_le_bytes([
                    data[base],
                    data[base + 1],
                    data[base + 2],
                    data[base + 3],
                ]);
                (s as f32 / i32::MAX as f32).abs()
            } else {
                0.0
            }
        }
        (3, 32) if base + 4 <= data.len() => f32::from_le_bytes([
            data[base],
            data[base + 1],
            data[base + 2],
            data[base + 3],
        ])
        .abs(),
        _ => 0.0,
    }
}

/// Generates a pleasant 120 BPM cinematic pulse/chime demo WAV file so users can immediately
/// test Timeline audio waveform sync and FFmpeg MP4 audio muxing.
pub fn generate_demo_wav(path: &Path, duration_secs: f32) -> Result<(), String> {
    let sample_rate = 22050u32;
    let total_samples = (duration_secs.clamp(0.5, 30.0) * sample_rate as f32) as usize;
    let mut pcm = Vec::with_capacity(total_samples * 2);

    let notes = [261.63f32, 329.63, 392.00, 523.25]; // C major arpeggio
    for i in 0..total_samples {
        let t = i as f32 / sample_rate as f32;
        let beat_phase = (t * 2.0).fract(); // 120 BPM (2 beats/sec)
        let beat_idx = (t * 2.0).floor() as usize;
        let env = (-beat_phase * 5.5).exp();
        let kick = (2.0 * std::f32::consts::PI * (90.0 - 55.0 * beat_phase) * beat_phase).sin()
            * (-beat_phase * 14.0).exp()
            * 0.55;
        let freq = notes[beat_idx % notes.len()];
        let chime = (2.0 * std::f32::consts::PI * freq * t).sin() * env * 0.35;
        let sample = (kick + chime).clamp(-0.98, 0.98);
        let s16 = (sample * 32767.0) as i16;
        pcm.extend_from_slice(&s16.to_le_bytes());
    }

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create dir for WAV: {e}"))?;
    }

    let data_len = pcm.len() as u32;
    let riff_len = 36 + data_len;
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_len.to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(&pcm);

    std::fs::write(path, wav).map_err(|e| format!("Failed to write WAV {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_and_parses_demo_wav_envelope() {
        let tmp = std::env::temp_dir().join("mc_rust_studio_demo_test.wav");
        generate_demo_wav(&tmp, 2.0).expect("generate demo wav");
        let wf = AudioWaveform::load_wav(&tmp, 64).expect("parse wav");
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(wf.sample_rate, 22050);
        assert_eq!(wf.channels, 1);
        assert!((wf.duration_secs - 2.0).abs() < 0.05);
        assert_eq!(wf.peaks.len(), 64);
        assert!(wf.peaks.iter().any(|&p| p > 0.35), "expected audible beat peaks");
    }

    #[test]
    fn stereo_waveform_captures_right_channel_only_signal() {
        let samples = vec![[0.0f32, 0.85f32]; 1024];
        let wf = AudioWaveform::from_stereo_f32("stereo.ogg".into(), 48_000, 2, &samples, 32);
        assert_eq!(wf.channels, 2);
        assert!(wf.peaks.iter().all(|&p| p > 0.8));
    }
}
