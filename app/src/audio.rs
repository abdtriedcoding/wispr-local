use std::{
    io::Read,
    path::Path,
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use anyhow::{bail, Context, Result};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    SampleFormat,
};

pub const TARGET_RATE: u32 = 16000;

/// List human-readable names of all available microphone input devices.
pub fn input_device_names() -> Vec<String> {
    let host = cpal::default_host();
    match host.input_devices() {
        Ok(devices) => devices.map(|d| d.to_string()).collect(),
        Err(_) => Vec::new(),
    }
}

fn find_input_device(preferred_name: Option<&str>) -> Result<cpal::Device> {
    let host = cpal::default_host();
    if let Some(name) = preferred_name.filter(|s| !s.trim().is_empty()) {
        if let Ok(devices) = host.input_devices() {
            if let Some(found) = devices.into_iter().find(|d| d.to_string() == name) {
                return Ok(found);
            }
        }
        eprintln!("[wispr] preferred mic '{name}' not found; falling back to default");
    }
    host.default_input_device()
        .context("No microphone input device found. Connect a mic and check Windows privacy settings.")
}

/// Shared staging buffer between the real-time audio callback and the consumer.
/// Consumer calls `drain_into` (an O(1) Vec swap — never clones the full take!).
#[derive(Clone)]
pub struct AudioPipe {
    pending: Arc<Mutex<Vec<f32>>>,
    level_bits: Arc<AtomicU32>,
    pub sample_rate: u32,
    pub channels: u16,
}

impl AudioPipe {
    fn new(sample_rate: u32, channels: u16) -> Self {
        Self {
            pending: Arc::new(Mutex::new(Vec::with_capacity(4096))),
            level_bits: Arc::new(AtomicU32::new(0.0f32.to_bits())),
            sample_rate,
            channels,
        }
    }

    /// Lock-free RMS level (0.0..=1.0 scaled for UI bars).
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level_bits.load(Ordering::Relaxed))
    }

    /// Swap out all newly captured raw interleaved samples in O(1).
    pub fn drain_raw(&self, out: &mut Vec<f32>) {
        out.clear();
        if let Ok(mut guard) = self.pending.lock() {
            if !guard.is_empty() {
                std::mem::swap(&mut *guard, out);
            }
        }
    }
}

/// Incremental downmixer + linear resampler to 16 kHz mono.
/// Processes only new chunks in O(chunk_len), eliminating the old O(N^2)
/// full-buffer clone+resample on every live preview tick.
pub struct IncrementalResampler {
    from_rate: u32,
    channels: usize,
    /// Fractional sample position into the current mono stream.
    pos: f64,
    /// Last mono sample from previous chunk for seamless interpolation across chunk boundaries.
    prev_sample: Option<f32>,
    /// Leftover interleaved channels if a chunk splits a frame.
    carry: Vec<f32>,
}

impl IncrementalResampler {
    pub fn new(from_rate: u32, channels: u16) -> Self {
        Self {
            from_rate: from_rate.max(1),
            channels: channels.max(1) as usize,
            pos: 0.0,
            prev_sample: None,
            carry: Vec::new(),
        }
    }

    pub fn push_raw(&mut self, raw: &[f32], out_16k: &mut Vec<f32>) {
        if raw.is_empty() {
            return;
        }
        // Build complete mono frames from leftover + new raw samples.
        let mut mono = Vec::with_capacity((self.carry.len() + raw.len()) / self.channels + 1);
        let mut combined_buf;
        let source = if self.carry.is_empty() {
            raw
        } else {
            combined_buf = std::mem::take(&mut self.carry);
            combined_buf.extend_from_slice(raw);
            &combined_buf
        };
        let frames = source.len() / self.channels;
        let used = frames * self.channels;
        if used < source.len() {
            self.carry.extend_from_slice(&source[used..]);
        }
        if frames == 0 {
            return;
        }
        if self.channels == 1 {
            mono.extend_from_slice(&source[..used]);
        } else {
            let inv = 1.0 / self.channels as f32;
            for chunk in source[..used].chunks_exact(self.channels) {
                let sum: f32 = chunk.iter().sum();
                mono.push(sum * inv);
            }
        }

        if self.from_rate == TARGET_RATE {
            out_16k.extend_from_slice(&mono);
            return;
        }

        // Prepend previous tail sample so interpolation stays continuous.
        let step = self.from_rate as f64 / TARGET_RATE as f64;
        let mut virtual_slice_start = 0usize;
        let prev = self.prev_sample;
        let len = mono.len() + usize::from(prev.is_some());
        if prev.is_some() {
            virtual_slice_start = 1;
        }
        let get = |i: usize| -> f32 {
            if i < virtual_slice_start {
                prev.unwrap()
            } else {
                mono[i - virtual_slice_start]
            }
        };

        while self.pos + 1.0 < len as f64 {
            let idx = self.pos.floor() as usize;
            let frac = (self.pos - idx as f64) as f32;
            let a = get(idx);
            let b = get(idx + 1);
            out_16k.push(a + (b - a) * frac);
            self.pos += step;
        }

        // Keep the last sample as prev_sample for the next chunk.
        let consumed = (len.saturating_sub(1)) as f64;
        self.pos = (self.pos - consumed).max(0.0);
        self.prev_sample = mono.last().copied();
    }
}

pub struct Recorder {
    stream: cpal::Stream,
    pipe: AudioPipe,
}

impl Recorder {
    pub fn start() -> Result<Self> {
        Self::start_with_device(None)
    }

    pub fn start_with_device(preferred_mic: Option<&str>) -> Result<Self> {
        let device = find_input_device(preferred_mic)?;
        let supported = device
            .default_input_config()
            .context("Failed to read microphone input configuration")?;
        let sample_rate = supported.sample_rate();
        let channels = supported.channels();
        let config: cpal::StreamConfig = supported.clone().into();
        let format = supported.sample_format();

        let pipe = AudioPipe::new(sample_rate, channels);
        let sink = Arc::clone(&pipe.pending);
        let level_bits = Arc::clone(&pipe.level_bits);
        let error_cb = |err| eprintln!("[wispr] audio stream error: {err}");

        macro_rules! build {
            ($t:ty, $convert:expr) => {{
                let sink = Arc::clone(&sink);
                let level_bits = Arc::clone(&level_bits);
                device.build_input_stream(
                    config.clone(),
                    move |data: &[$t], _: &cpal::InputCallbackInfo| {
                        // Compute RMS for VU meter lock-free right here.
                        if !data.is_empty() {
                            let mut sum = 0.0f32;
                            for v in data {
                                let s = $convert(v);
                                sum += s * s;
                            }
                            let rms = (sum / data.len() as f32).sqrt();
                            let prev = f32::from_bits(level_bits.load(Ordering::Relaxed));
                            let scaled = (rms * 11.0).clamp(0.0, 1.0);
                            let smoothed = if scaled > prev {
                                prev * 0.35 + scaled * 0.65
                            } else {
                                prev * 0.72 + scaled * 0.28
                            };
                            level_bits.store(smoothed.to_bits(), Ordering::Relaxed);
                        }
                        if let Ok(mut buf) = sink.try_lock() {
                            buf.extend(data.iter().map($convert));
                        } else if let Ok(mut buf) = sink.lock() {
                            buf.extend(data.iter().map($convert));
                        }
                    },
                    error_cb,
                    None,
                )?
            }};
        }

        let stream = match format {
            SampleFormat::F32 => build!(f32, |v: &f32| *v),
            SampleFormat::I16 => build!(i16, |v: &i16| *v as f32 / 32768.0),
            SampleFormat::U16 => build!(u16, |v: &u16| (*v as f32 - 32768.0) / 32768.0),
            SampleFormat::I32 => build!(i32, |v: &i32| *v as f32 / 2147483648.0),
            other => bail!("unsupported microphone sample format: {other:?}"),
        };

        stream.play().context("Failed to start microphone capture stream")?;
        Ok(Self { stream, pipe })
    }

    pub fn pipe(&self) -> AudioPipe {
        self.pipe.clone()
    }

    pub fn level(&self) -> f32 {
        self.pipe.level()
    }

    /// Stop recording and return 16 kHz mono samples.
    pub fn stop(self) -> Result<Vec<f32>> {
        let Self { stream, pipe } = self;
        let _ = stream.pause();
        drop(stream);

        let mut raw = Vec::new();
        pipe.drain_raw(&mut raw);
        if raw.is_empty() {
            return Ok(Vec::new());
        }
        let mut resampler = IncrementalResampler::new(pipe.sample_rate, pipe.channels);
        let mut out = Vec::new();
        resampler.push_raw(&raw, &mut out);
        Ok(out)
    }

    /// Pause/drop the hardware stream cleanly while letting a consumer drain
    /// the last queued samples from the `AudioPipe`.
    pub fn finish_stream(self) {
        let _ = self.stream.pause();
        drop(self.stream);
    }
}

pub fn write_wav(path: &Path, samples: &[f32], sample_rate: u32) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)
        .with_context(|| format!("failed to create {}", path.display()))?;
    for &sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        writer.write_sample(value)?;
    }
    writer.finalize()?;
    Ok(())
}

pub fn read_wav(path: &Path) -> Result<Vec<f32>> {
    let reader = hound::WavReader::open(path)
        .with_context(|| format!("failed to open {}", path.display()))?;
    decode_wav(reader)
}

pub fn read_wav_bytes(bytes: &[u8]) -> Result<Vec<f32>> {
    let reader = hound::WavReader::new(std::io::Cursor::new(bytes))
        .context("failed to parse WAV data")?;
    decode_wav(reader)
}

fn decode_wav<R: Read>(mut reader: hound::WavReader<R>) -> Result<Vec<f32>> {
    let spec = reader.spec();
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .context("failed to read WAV samples")?,
        hound::SampleFormat::Int => {
            let max = (1i64 << (spec.bits_per_sample.saturating_sub(1))) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 / max))
                .collect::<Result<Vec<_>, _>>()
                .context("failed to read WAV samples")?
        }
    };

    let mut resampler = IncrementalResampler::new(spec.sample_rate, spec.channels);
    let mut out = Vec::new();
    resampler.push_raw(&samples, &mut out);
    Ok(out)
}

// ---------------------------------------------------------------------------
// Subtle synthesized UI audio cues (zero external files, zero extra crates)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub enum CueKind {
    Start,
    Stop,
    Done,
    Cancel,
}

pub fn play_cue(kind: CueKind) {
    std::thread::spawn(move || {
        let _ = play_cue_inner(kind);
    });
}

fn play_cue_inner(kind: CueKind) -> Result<()> {
    let host = cpal::default_host();
    let device = host.default_output_device().context("no output device")?;
    let supported = device.default_output_config()?;
    let rate = supported.sample_rate() as f32;
    let channels = supported.channels() as usize;
    let config: cpal::StreamConfig = supported.clone().into();
    let format = supported.sample_format();

    // Soft, short, organic sine tones (volume 0.08 max so never jarring).
    let tones: Vec<(f32, f32, f32)> = match kind {
        // (freq_hz, duration_ms, start_ms)
        CueKind::Start => vec![(520.0, 55.0, 0.0), (690.0, 65.0, 35.0)],
        CueKind::Stop => vec![(620.0, 55.0, 0.0), (460.0, 65.0, 35.0)],
        CueKind::Done => vec![(740.0, 48.0, 0.0), (988.0, 68.0, 42.0)],
        CueKind::Cancel => vec![(320.0, 80.0, 0.0)],
    };
    let total_ms = tones
        .iter()
        .map(|(_, d, s)| d + s)
        .fold(0.0f32, f32::max);
    let total_frames = ((total_ms / 1000.0) * rate) as usize;
    let mut mono = vec![0.0f32; total_frames];
    for (freq, dur_ms, start_ms) in tones {
        let s0 = ((start_ms / 1000.0) * rate) as usize;
        let len = ((dur_ms / 1000.0) * rate) as usize;
        for i in 0..len {
            if s0 + i >= total_frames {
                break;
            }
            let t = i as f32 / len as f32;
            let env = (t * std::f32::consts::PI).sin(); // smooth bell envelope
            let phase = 2.0 * std::f32::consts::PI * freq * (i as f32 / rate);
            mono[s0 + i] += phase.sin() * env * 0.08;
        }
    }

    let cursor = Arc::new(Mutex::new(0usize));
    let samples = Arc::new(mono);

    macro_rules! build_out {
        ($t:ty, $conv:expr) => {{
            let cursor = Arc::clone(&cursor);
            let samples = Arc::clone(&samples);
            device.build_output_stream(
                config,
                move |data: &mut [$t], _| {
                    let mut idx = cursor.lock().unwrap();
                    for frame in data.chunks_mut(channels) {
                        let s = if *idx < samples.len() {
                            let v = samples[*idx];
                            *idx += 1;
                            v
                        } else {
                            0.0
                        };
                        let val = $conv(s);
                        for ch in frame.iter_mut() {
                            *ch = val;
                        }
                    }
                },
                |_| {},
                None,
            )?
        }};
    }

    let stream = match format {
        SampleFormat::F32 => build_out!(f32, |v: f32| v),
        SampleFormat::I16 => build_out!(i16, |v: f32| (v.clamp(-1.0, 1.0) * i16::MAX as f32) as i16),
        SampleFormat::U16 => build_out!(u16, |v: f32| ((v.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16),
        SampleFormat::I32 => build_out!(i32, |v: f32| (v.clamp(-1.0, 1.0) * i32::MAX as f32) as i32),
        _ => return Ok(()),
    };
    stream.play()?;
    std::thread::sleep(Duration::from_millis((total_ms as u64) + 80));
    drop(stream);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_resampler_matches_single_shot() {
        let input: Vec<f32> = (0..4800).map(|i| (i as f32 * 0.05).sin()).collect();
        let mut single = Vec::new();
        IncrementalResampler::new(48000, 1).push_raw(&input, &mut single);

        let mut inc = IncrementalResampler::new(48000, 1);
        let mut chunked = Vec::new();
        for chunk in input.chunks(513) {
            inc.push_raw(chunk, &mut chunked);
        }
        assert!((single.len() as isize - chunked.len() as isize).abs() <= 2);
        let n = single.len().min(chunked.len());
        let max_err = single[..n]
            .iter()
            .zip(&chunked[..n])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(max_err < 1e-4, "max_err={max_err}");
    }

    #[test]
    fn incremental_resampler_handles_stereo_split_frame() {
        let mut inc = IncrementalResampler::new(16000, 2);
        let mut out = Vec::new();
        inc.push_raw(&[0.5, 0.5, 1.0], &mut out);
        assert_eq!(out, vec![0.5]);
        inc.push_raw(&[0.0], &mut out);
        assert_eq!(out, vec![0.5, 0.5]);
    }
}
