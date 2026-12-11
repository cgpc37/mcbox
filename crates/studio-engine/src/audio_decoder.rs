//! Asynchronous multi-codec audio decoder and PCM/waveform cache for MC Rust Studio.
//!
//! Decodes creator-owned `.wav`, `.ogg`, `.mp3`, and `.flac` files plus locally resolved
//! legal Minecraft `.ogg` sound resources via `symphonia` on a background worker thread so
//! the 120 FPS render/UI thread never stalls on disk I/O or Vorbis/MP3 decoding.

#![forbid(unsafe_code)]

use crate::audio_engine::{DecodedClip, StudioSfx, render_sfx_stereo};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::SystemTime;
use studio_editor::audio_waveform::{AudioDecodeState, AudioWaveform};

/// Default waveform peak bin count used in the Timeline Dope Sheet.
pub const WAVEFORM_BINS: usize = 256;

/// Decodes arbitrary audio bytes (`.wav`, `.ogg`, `.mp3`, `.flac`) into normalized stereo `f32` PCM.
pub fn decode_audio_bytes(
    bytes: Vec<u8>,
    ext_hint: Option<&str>,
    label: String,
) -> Result<DecodedClip, String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::errors::Error as SymphoniaError;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let cursor = std::io::Cursor::new(bytes);
    let mss = MediaSourceStream::new(Box::new(cursor), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = ext_hint.filter(|e| !e.trim().is_empty()) {
        hint.with_extension(ext.trim().trim_start_matches('.'));
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("Unsupported or invalid audio format ({label}): {e}"))?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != symphonia::core::codecs::CODEC_TYPE_NULL)
        .ok_or_else(|| format!("Audio file has no playable track: {label}"))?;
    let track_id = track.id;
    let sample_rate = track
        .codec_params
        .sample_rate
        .unwrap_or(44_100)
        .max(8_000);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("No audio codec available for {label}: {e}"))?;

    let mut stereo: Vec<[f32; 2]> = Vec::new();
    let mut source_channels: u16 = 0;

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(_) => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(buf) => buf,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(_) => break,
        };
        let spec = *decoded.spec();
        let ch = spec.channels.count().max(1);
        if source_channels == 0 {
            source_channels = ch.min(2) as u16;
        }
        let mut sample_buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        sample_buf.copy_interleaved_ref(decoded);
        let interleaved = sample_buf.samples();
        match ch {
            1 => {
                stereo.reserve(interleaved.len());
                for &s in interleaved {
                    let s = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
                    stereo.push([s, s]);
                }
            }
            2 => {
                stereo.reserve(interleaved.len() / 2);
                for pair in interleaved.chunks_exact(2) {
                    let l = if pair[0].is_finite() {
                        pair[0].clamp(-1.0, 1.0)
                    } else {
                        0.0
                    };
                    let r = if pair[1].is_finite() {
                        pair[1].clamp(-1.0, 1.0)
                    } else {
                        0.0
                    };
                    stereo.push([l, r]);
                }
            }
            _ => {
                stereo.reserve(interleaved.len() / ch);
                for frame in interleaved.chunks_exact(ch) {
                    let (mut l, mut r) = (0.0f32, 0.0f32);
                    let (mut lc, mut rc) = (0.0f32, 0.0f32);
                    for (i, &s) in frame.iter().enumerate() {
                        let s = if s.is_finite() { s } else { 0.0 };
                        if i % 2 == 0 {
                            l += s;
                            lc += 1.0;
                        } else {
                            r += s;
                            rc += 1.0;
                        }
                    }
                    stereo.push([
                        (l / lc.max(1.0)).clamp(-1.0, 1.0),
                        (r / rc.max(1.0)).clamp(-1.0, 1.0),
                    ]);
                }
            }
        }
    }

    if stereo.is_empty() {
        return Err(format!("Decoded zero audio samples from {label}"));
    }

    let channels = source_channels.max(1);
    let wf = AudioWaveform::from_stereo_f32(label, sample_rate, channels, &stereo, WAVEFORM_BINS);
    Ok(DecodedClip {
        samples: stereo,
        sample_rate,
        channels,
        duration_s: wf.duration_secs,
        peaks: wf.peaks,
    })
}

enum DecodeJob {
    File {
        cache_key: String,
        path: PathBuf,
        mtime: Option<SystemTime>,
    },
    Memory {
        cache_key: String,
        bytes: Vec<u8>,
        ext_hint: String,
        label: String,
    },
}

struct DecodeOutput {
    cache_key: String,
    label: String,
    mtime: Option<SystemTime>,
    result: Result<Arc<DecodedClip>, String>,
}

/// Cached entry state inside [`AudioAssetCache`].
pub enum CachedAudioEntry {
    Loading {
        mtime: Option<SystemTime>,
    },
    Ready {
        clip: Arc<DecodedClip>,
        waveform: AudioWaveform,
        mtime: Option<SystemTime>,
    },
    Failed {
        reason: String,
        mtime: Option<SystemTime>,
    },
}

/// Non-blocking audio decoder & cache owned by `McRustStudioHost`.
pub struct AudioAssetCache {
    job_tx: Sender<DecodeJob>,
    result_rx: Receiver<DecodeOutput>,
    entries: HashMap<String, CachedAudioEntry>,
    /// Generation bumped whenever an entry finishes decoding or is invalidated so the UI syncs cleanly.
    generation: u64,
}

impl AudioAssetCache {
    pub fn new() -> Self {
        let (job_tx, job_rx) = mpsc::channel::<DecodeJob>();
        let (result_tx, result_rx) = mpsc::channel::<DecodeOutput>();

        let _ = std::thread::Builder::new()
            .name("studio-audio-decoder".into())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    let output = match job {
                        DecodeJob::File {
                            cache_key,
                            path,
                            mtime,
                        } => {
                            let label = path.display().to_string();
                            let ext = path
                                .extension()
                                .and_then(|e| e.to_str())
                                .map(str::to_ascii_lowercase);
                            let res = std::fs::read(&path)
                                .map_err(|e| format!("Failed to read {label}: {e}"))
                                .and_then(|bytes| {
                                    decode_audio_bytes(bytes, ext.as_deref(), label.clone())
                                })
                                .map(Arc::new);
                            DecodeOutput {
                                cache_key,
                                label,
                                mtime,
                                result: res,
                            }
                        }
                        DecodeJob::Memory {
                            cache_key,
                            bytes,
                            ext_hint,
                            label,
                        } => {
                            let res =
                                decode_audio_bytes(bytes, Some(&ext_hint), label.clone()).map(Arc::new);
                            DecodeOutput {
                                cache_key,
                                label,
                                mtime: None,
                                result: res,
                            }
                        }
                    };
                    if result_tx.send(output).is_err() {
                        break;
                    }
                }
            });

        Self {
            job_tx,
            result_rx,
            entries: HashMap::new(),
            generation: 0,
        }
    }

    /// Clears cached Minecraft event entries (called after `bridge.reload_audio()`).
    pub fn invalidate_minecraft_entries(&mut self) {
        let before = self.entries.len();
        self.entries.retain(|k, _| !k.starts_with("mc:"));
        if self.entries.len() != before {
            self.generation = self.generation.wrapping_add(1);
        }
    }

    /// Drains finished background decodes and returns `true` if any cache state changed.
    pub fn poll_completed(&mut self) -> bool {
        let mut changed = false;
        while let Ok(done) = self.result_rx.try_recv() {
            changed = true;
            match done.result {
                Ok(clip) => {
                    let waveform = AudioWaveform {
                        path: done.label,
                        sample_rate: clip.sample_rate,
                        channels: clip.channels,
                        duration_secs: clip.duration_s,
                        peaks: clip.peaks.clone(),
                    };
                    self.entries.insert(
                        done.cache_key,
                        CachedAudioEntry::Ready {
                            clip,
                            waveform,
                            mtime: done.mtime,
                        },
                    );
                }
                Err(reason) => {
                    self.entries.insert(
                        done.cache_key,
                        CachedAudioEntry::Failed {
                            reason,
                            mtime: done.mtime,
                        },
                    );
                }
            }
        }
        if changed {
            self.generation = self.generation.wrapping_add(1);
        }
        changed
    }

    /// Ensures a disk audio file is queued for background decoding (auto-invalidating on mtime change).
    pub fn ensure_file(&mut self, cache_key: &str, path: &Path) {
        let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if let Some(existing) = self.entries.get(cache_key) {
            let same_mtime = match existing {
                CachedAudioEntry::Loading { mtime: m }
                | CachedAudioEntry::Ready { mtime: m, .. }
                | CachedAudioEntry::Failed { mtime: m, .. } => *m == mtime,
            };
            if same_mtime {
                return;
            }
        }
        self.entries
            .insert(cache_key.to_owned(), CachedAudioEntry::Loading { mtime });
        let _ = self.job_tx.send(DecodeJob::File {
            cache_key: cache_key.to_owned(),
            path: path.to_path_buf(),
            mtime,
        });
        self.generation = self.generation.wrapping_add(1);
    }

    /// Queues raw in-memory audio bytes (e.g. a legal Minecraft `.ogg` read from Horizon's local pack).
    pub fn ensure_memory_ogg(&mut self, cache_key: &str, bytes: Vec<u8>, label: String) {
        if self.entries.contains_key(cache_key) {
            return;
        }
        self.entries
            .insert(cache_key.to_owned(), CachedAudioEntry::Loading { mtime: None });
        let _ = self.job_tx.send(DecodeJob::Memory {
            cache_key: cache_key.to_owned(),
            bytes,
            ext_hint: "ogg".to_owned(),
            label,
        });
        self.generation = self.generation.wrapping_add(1);
    }

    /// Records a negative cache entry (for example when a Minecraft sound isn't imported yet).
    pub fn mark_failed_if_absent(&mut self, cache_key: &str, reason: String) {
        if !self.entries.contains_key(cache_key) {
            self.entries.insert(
                cache_key.to_owned(),
                CachedAudioEntry::Failed {
                    reason,
                    mtime: None,
                },
            );
            self.generation = self.generation.wrapping_add(1);
        }
    }

    /// Ensures a procedural `StudioSfx` clip is synthesized and cached with waveform peaks.
    pub fn ensure_studio_sfx(&mut self, cache_key: &str, sfx_key: &str, sample_rate: u32) -> Option<Arc<DecodedClip>> {
        if let Some(CachedAudioEntry::Ready { clip, .. }) = self.entries.get(cache_key) {
            return Some(Arc::clone(clip));
        }
        let sfx = StudioSfx::by_key(sfx_key)?;
        let sr = sample_rate.max(22_050);
        let stereo = render_sfx_stereo(sfx, sr);
        let wf = AudioWaveform::from_stereo_f32(
            format!("Synth: {}", sfx.label()),
            sr,
            2,
            &stereo,
            WAVEFORM_BINS,
        );
        let clip = Arc::new(DecodedClip {
            samples: stereo,
            sample_rate: sr,
            channels: 2,
            duration_s: wf.duration_secs,
            peaks: wf.peaks.clone(),
        });
        self.entries.insert(
            cache_key.to_owned(),
            CachedAudioEntry::Ready {
                clip: Arc::clone(&clip),
                waveform: wf,
                mtime: None,
            },
        );
        self.generation = self.generation.wrapping_add(1);
        Some(clip)
    }

    pub fn get_ready(&self, cache_key: &str) -> Option<Arc<DecodedClip>> {
        match self.entries.get(cache_key) {
            Some(CachedAudioEntry::Ready { clip, .. }) => Some(Arc::clone(clip)),
            _ => None,
        }
    }

    pub fn ui_state_for(&self, cache_key: &str) -> Option<AudioDecodeState> {
        match self.entries.get(cache_key)? {
            CachedAudioEntry::Loading { .. } => Some(AudioDecodeState::Loading),
            CachedAudioEntry::Ready { waveform, .. } => {
                Some(AudioDecodeState::Ready(waveform.clone()))
            }
            CachedAudioEntry::Failed { reason, .. } => {
                Some(AudioDecodeState::Failed(reason.clone()))
            }
        }
    }
}

impl Default for AudioAssetCache {
    fn default() -> Self {
        Self::new()
    }
}
