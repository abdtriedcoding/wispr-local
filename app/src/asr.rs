use std::path::Path;

use anyhow::{Context, Result};
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters,
};

/// Remove the non-speech markers Whisper emits for silence or noise.
fn clean_transcript(raw: &str) -> String {
    const MARKERS: [&str; 13] = [
        "[BLANK_AUDIO]",
        "[ Silence ]",
        "[silence]",
        "[SILENCE]",
        "(silence)",
        "[MUSIC]",
        "[APPLAUSE]",
        "[LAUGHTER]",
        "[NOISE]",
        "(inaudible)",
        "[ Inaudible ]",
        "[INAUDIBLE]",
        "[inaudible]",
    ];
    let mut text = raw.trim().to_string();
    for marker in MARKERS {
        text = text.replace(marker, "");
    }
    let text = text.trim().to_string();
    let only_marker =
        text.starts_with('[') && text.ends_with(']') && !text.contains('.') && text.len() < 40;
    if only_marker {
        String::new()
    } else {
        text
    }
}

pub struct Transcriber {
    ctx: WhisperContext,
    model: String,
}

impl Transcriber {
    pub fn load(path: &Path) -> Result<Self> {
        let ctx = WhisperContext::new_with_params(path, WhisperContextParameters::default())
            .with_context(|| format!("failed to load model {}", path.display()))?;
        let model = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(Self { ctx, model })
    }

    pub fn model_name(&self) -> &str {
        &self.model
    }

    pub fn transcribe(&self, samples: &[f32]) -> Result<String> {
        if samples.is_empty() {
            return Ok(String::new());
        }

        let mut state = self.ctx.create_state()?;
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });

        let threads = std::thread::available_parallelism()
            .map(|n| n.get().min(4) as i32)
            .unwrap_or(4);
        params.set_n_threads(threads);
        params.set_language(Some("en"));
        params.set_translate(false);
        params.set_no_context(true);
        params.set_single_segment(false);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);

        state.full(params, samples)?;

        let mut out = String::new();
        for i in 0..state.full_n_segments() {
            if let Some(segment) = state.get_segment(i) {
                out.push_str(segment.to_str_lossy()?.trim());
                out.push(' ');
            }
        }
        Ok(clean_transcript(&out))
    }
}
