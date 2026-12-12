use std::{
    io::Read,
    path::Path,
    sync::{Arc, Mutex},
};

use anyhow::{bail, Context, Result};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    SampleFormat,
};

pub const TARGET_RATE: u32 = 16000;

pub fn input_device_names() -> Vec<String> {
    let host = cpal::default_host();
    match host.input_devices() {
        Ok(devices) => devices.map(|d| d.to_string()).collect(),
        Err(_) => Vec::new(),
    }
}

pub struct Recorder {
    stream: cpal::Stream,
    buffer: Arc<Mutex<Vec<f32>>>,
    sample_rate: u32,
    channels: u16,
}

impl Recorder {
    pub fn start() -> Result<Self> {
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .context("no microphone input device found")?;
        let supported = device.default_input_config()?;
        let sample_rate = supported.sample_rate();
        let channels = supported.channels();
        let config: cpal::StreamConfig = supported.clone().into();
        let format = supported.sample_format();

        let buffer = Arc::new(Mutex::new(Vec::<f32>::new()));
        let sink = Arc::clone(&buffer);
        let error_cb = |err| eprintln!("audio stream error: {err}");

        macro_rules! build {
            ($t:ty, $convert:expr) => {{
                let sink = Arc::clone(&sink);
                device.build_input_stream(
                    config.clone(),
                    move |data: &[$t], _: &cpal::InputCallbackInfo| {
                        let mut buf = sink.lock().unwrap();
                        buf.extend(data.iter().map($convert));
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

        stream.play()?;
        Ok(Self {
            stream,
            buffer,
            sample_rate,
            channels,
        })
    }

    /// Handle to the capture buffer, so a background thread can snapshot the
    /// audio recorded so far (live-caption previews) without owning the stream.
    pub fn buffer_handle(&self) -> Arc<Mutex<Vec<f32>>> {
        Arc::clone(&self.buffer)
    }

    /// (sample_rate, channels) the device is capturing at.
    pub fn format(&self) -> (u32, u16) {
        (self.sample_rate, self.channels)
    }

    /// Root-mean-square level of the most recent samples, for VU meters.
    pub fn level(&self) -> f32 {
        let buffer = self.buffer.lock().unwrap();
        let count = buffer.len().min(2048);
        if count == 0 {
            return 0.0;
        }
        let sum: f32 = buffer[buffer.len() - count..].iter().map(|s| s * s).sum();
        (sum / count as f32).sqrt()
    }

    /// Stop recording and return 16 kHz mono samples.
    pub fn stop(self) -> Result<Vec<f32>> {
        let Self {
            stream,
            buffer,
            sample_rate,
            channels,
        } = self;
        stream.pause().ok();
        drop(stream);

        let raw = std::mem::take(&mut *buffer.lock().unwrap());
        if raw.is_empty() {
            return Ok(Vec::new());
        }
        let mono = downmix(&raw, channels);
        Ok(resample(&mono, sample_rate, TARGET_RATE))
    }
}

/// Snapshot a capture buffer as 16 kHz mono samples. The resampler is
/// stateless over the whole buffer, so prefix snapshots agree with the final
/// `Recorder::stop` output — callers can feed the delta since the last
/// snapshot to a streaming transcriber.
pub fn snapshot_16k(buffer: &Arc<Mutex<Vec<f32>>>, sample_rate: u32, channels: u16) -> Vec<f32> {
    let raw = buffer.lock().unwrap().clone();
    if raw.is_empty() {
        return Vec::new();
    }
    let mono = downmix(&raw, channels);
    resample(&mono, sample_rate, TARGET_RATE)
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

    let mono = downmix(&samples, spec.channels);
    Ok(resample(&mono, spec.sample_rate, TARGET_RATE))
}

fn downmix(samples: &[f32], channels: u16) -> Vec<f32> {
    if channels <= 1 {
        return samples.to_vec();
    }
    let channels = channels as usize;
    samples
        .chunks(channels)
        .map(|frame| frame.iter().sum::<f32>() / frame.len() as f32)
        .collect()
}

/// Linear-interpolation resampler. Good enough for speech at 16 kHz.
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let ratio = to as f64 / from as f64;
    let out_len = (input.len() as f64 * ratio) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src = i as f64 / ratio;
        let idx = src.floor() as usize;
        let frac = src - idx as f64;
        let a = input[idx.min(input.len() - 1)] as f64;
        let b = input[(idx + 1).min(input.len() - 1)] as f64;
        out.push((a + (b - a) * frac) as f32);
    }
    out
}
