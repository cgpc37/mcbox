//! Pure-Rust WAV audio waveform reader & demo beat generator for the Studio Timeline.
//!
//! Zero external crate dependencies: parses standard PCM (8/16/24/32-bit) and IEEE float WAV files
//! into a normalized peak envelope (`0.0..=1.0`) for crisp waveform drawing and scrubbing.

use std::path::Path;

/// Decoded audio waveform envelope cached for instant UI rendering.
#[derive(Clone, Debug)]
pub struct AudioWaveform {
    pub path: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub duration_secs: f64,
    /// Peak amplitude bins in `0.0..=1.0` across the clip duration.
    pub peaks: Vec<f32>,
}

impl AudioWaveform {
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
            } else if chunk_id == b"data" {
                data_slice = Some(body);
                break;
            }

            offset = body_start + chunk_len + (chunk_len & 1);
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
                let f1 = (((bin_idx + 1) * total_frames) / bins).max(f0 + 1).min(total_frames);
                let step = ((f1 - f0) / 64).max(1);
                let mut max_amp = 0.0f32;
                let mut f = f0;
                while f < f1 {
                    let base = f * frame_stride;
                    let amp = read_sample_abs(data, base, audio_format, bits_per_sample);
                    if amp > max_amp {
                        max_amp = amp;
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
                let sign = if data[base + 2] & 0x80 != 0 { 0xFF } else { 0x00 };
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
        (3, 32) => {
            if base + 4 <= data.len() {
                f32::from_le_bytes([
                    data[base],
                    data[base + 1],
                    data[base + 2],
                    data[base + 3],
                ])
                .abs()
            } else {
                0.0
            }
        }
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
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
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
}
