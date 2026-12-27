use std::{
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};

use anyhow::{Context, Result};
use transcribe_cpp::{Model as TcModel, RunOptions, VadOptions};
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters,
};

use crate::dictionary::{apply_dictionary, load_dictionary, DictionaryRule};

fn tc_err(e: transcribe_cpp::Error) -> anyhow::Error {
    anyhow::anyhow!("transcribe.cpp: {e}")
}

pub fn is_gguf(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gguf"))
}

pub const SILERO_VAD_FILE: &str = "silero-vad-v6.2-F32.gguf";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineKind {
    Parakeet,
    Whisper,
}

impl EngineKind {
    pub fn label(self) -> &'static str {
        match self {
            EngineKind::Parakeet => "Parakeet",
            EngineKind::Whisper => "Whisper",
        }
    }

    pub fn backend_label(self) -> &'static str {
        match self {
            EngineKind::Parakeet => "transcribe.cpp",
            EngineKind::Whisper => "whisper.cpp",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ModelInfo {
    pub name: String,
    pub path: PathBuf,
    pub size_mb: u64,
    pub engine: EngineKind,
}

/// Discover all ASR model files installed in the repo/app `models/` directories.
pub fn discover_models() -> Vec<ModelInfo> {
    let mut dirs = vec![PathBuf::from("models")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.join("models"));
            dirs.push(dir.join("..").join("models"));
            dirs.push(dir.join("..").join("..").join("models"));
            dirs.push(dir.join("..").join("..").join("..").join("models"));
        }
    }

    let mut seen = Vec::<PathBuf>::new();
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let lower = name.to_ascii_lowercase();
            if lower.contains("silero") || lower.contains("vad") {
                continue;
            }
            let is_supported = lower.ends_with(".gguf") || lower.ends_with(".bin");
            if !is_supported {
                continue;
            }
            let canonical = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if seen.iter().any(|p| p == &canonical) {
                continue;
            }
            seen.push(canonical);
            let size_mb = entry.metadata().map(|m| m.len() / (1024 * 1024)).unwrap_or(0);
            out.push(ModelInfo {
                name: name.to_owned(),
                path,
                size_mb,
                engine: if lower.ends_with(".gguf") {
                    EngineKind::Parakeet
                } else {
                    EngineKind::Whisper
                },
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn vad_path_for(asr_path: &Path, env_override: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = env_override.filter(|p| !p.trim().is_empty()) {
        let p = PathBuf::from(p);
        return p.exists().then_some(p);
    }
    let sibling = asr_path.parent()?.join(SILERO_VAD_FILE);
    sibling.exists().then_some(sibling)
}

fn load_vad(asr_path: &Path) -> Option<Arc<TcModel>> {
    let path = vad_path_for(asr_path, std::env::var("WISPR_VAD").ok().as_deref())?;
    match TcModel::load(path.as_path()) {
        Ok(model) => {
            eprintln!("[wispr] Silero VAD loaded: {}", path.display());
            Some(Arc::new(model))
        }
        Err(err) => {
            eprintln!(
                "[wispr] could not load VAD {} ({err}); continuing without it",
                path.display()
            );
            None
        }
    }
}

/// Remove non-speech markers emitted for silence/noise and collapse double spaces.
pub fn clean_transcript(raw: &str) -> String {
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
    let mut text = raw.trim().to_owned();
    for marker in MARKERS {
        text = text.replace(marker, "");
    }
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let only_marker = collapsed.starts_with('[')
        && collapsed.ends_with(']')
        && !collapsed.contains('.')
        && collapsed.len() < 40;
    if only_marker {
        String::new()
    } else {
        collapsed
    }
}

fn language_for_model(model_name: &str) -> Option<String> {
    if let Ok(lang) = std::env::var("WISPR_LANG") {
        let lang = lang.trim().to_ascii_lowercase();
        if lang.is_empty() || lang == "auto" {
            return None;
        }
        return Some(lang);
    }
    if model_name.contains(".en.") || model_name.ends_with(".en.bin") {
        Some("en".to_string())
    } else {
        None
    }
}

enum Engine {
    Whisper(WhisperContext),
    Parakeet { model: Arc<TcModel> },
}

pub struct Transcriber {
    engine: Engine,
    engine_kind: EngineKind,
    vad: Option<Arc<TcModel>>,
    streaming: bool,
    model: String,
    model_path: PathBuf,
    language: Option<String>,
    dictionary: Arc<RwLock<Vec<DictionaryRule>>>,
}

impl Transcriber {
    pub fn load(path: &Path) -> Result<Self> {
        let model = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dictionary = Arc::new(RwLock::new(load_dictionary()));
        let vad = load_vad(path);
        if is_gguf(path) {
            let m = TcModel::load(path)
                .map_err(tc_err)
                .with_context(|| format!("failed to load model {}", path.display()))?;
            let streaming = m.capabilities().map(|c| c.supports_streaming).unwrap_or(false);
            eprintln!("[wispr] engine: transcribe.cpp (streaming={streaming})");
            return Ok(Self {
                engine: Engine::Parakeet { model: Arc::new(m) },
                engine_kind: EngineKind::Parakeet,
                vad,
                streaming,
                model,
                model_path: path.to_path_buf(),
                language: None,
                dictionary,
            });
        }
        let ctx = WhisperContext::new_with_params(path, WhisperContextParameters::default())
            .with_context(|| format!("failed to load model {}", path.display()))?;
        eprintln!("[wispr] engine: whisper.cpp");
        Ok(Self {
            engine: Engine::Whisper(ctx),
            engine_kind: EngineKind::Whisper,
            vad,
            streaming: false,
            language: language_for_model(&model),
            dictionary,
            model,
            model_path: path.to_path_buf(),
        })
    }

    pub fn model_name(&self) -> &str {
        &self.model
    }

    pub fn model_path(&self) -> &Path {
        &self.model_path
    }

    pub fn engine_kind(&self) -> EngineKind {
        self.engine_kind
    }

    pub fn supports_streaming(&self) -> bool {
        self.streaming
    }

    pub fn has_vad(&self) -> bool {
        self.vad.is_some()
    }

    pub fn set_dictionary(&self, rules: Vec<DictionaryRule>) {
        if let Ok(mut guard) = self.dictionary.write() {
            *guard = rules;
        }
    }

    fn apply_dict(&self, raw: &str) -> String {
        let cleaned = clean_transcript(raw);
        let guard = self.dictionary.read().ok();
        match guard {
            Some(rules) => apply_dictionary(&cleaned, &rules),
            None => cleaned,
        }
    }

    pub fn has_speech(&self, samples: &[f32]) -> bool {
        let Some(vad) = &self.vad else {
            return true;
        };
        if samples.is_empty() {
            return false;
        }
        match vad
            .vad_session()
            .and_then(|mut s| s.run(samples, &VadOptions::default()))
        {
            Ok(result) => !result.segments.is_empty(),
            Err(err) => {
                eprintln!("[wispr] VAD failed ({err}); transcribing anyway");
                true
            }
        }
    }

    pub fn with_live<R>(&self, f: impl FnOnce(&mut dyn LiveStream) -> R) -> Result<Option<R>> {
        let Engine::Parakeet { model } = &self.engine else {
            return Ok(None);
        };
        if !self.streaming {
            return Ok(None);
        }
        let mut session = model.session().map_err(tc_err)?;
        let mut stream = session
            .stream(&RunOptions::default(), &Default::default())
            .map_err(tc_err)?;
        let dict = Arc::clone(&self.dictionary);
        let result = {
            let mut live = ParakeetLive {
                stream: &mut stream,
                dictionary: dict,
            };
            f(&mut live)
        };
        Ok(Some(result))
    }

    pub fn transcribe(&self, samples: &[f32]) -> Result<String> {
        if samples.is_empty() {
            return Ok(String::new());
        }
        if !self.has_speech(samples) {
            return Ok(String::new());
        }
        match &self.engine {
            Engine::Whisper(ctx) => self.transcribe_whisper(ctx, samples),
            Engine::Parakeet { model } => {
                let mut session = model.session().map_err(tc_err)?;
                let result = session
                    .run(samples, &RunOptions::default())
                    .map_err(tc_err)?;
                Ok(self.apply_dict(&result.text))
            }
        }
    }

    fn transcribe_whisper(&self, ctx: &WhisperContext, samples: &[f32]) -> Result<String> {
        let mut state = ctx.create_state()?;
        let mut params = FullParams::new(SamplingStrategy::BeamSearch {
            beam_size: 5,
            patience: -1.0,
        });
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().min(8) as i32)
            .unwrap_or(4);
        params.set_n_threads(threads);
        params.set_temperature(0.0);
        params.set_temperature_inc(0.0);
        params.set_language(self.language.as_deref());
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
        Ok(self.apply_dict(&out))
    }
}

pub trait LiveStream {
    fn feed(&mut self, samples: &[f32]) -> Result<String>;
    fn finish(&mut self) -> Result<String>;
    fn discard(&mut self) -> Result<()>;
}

struct ParakeetLive<'s, 'b> {
    stream: &'b mut transcribe_cpp::Stream<'s>,
    dictionary: Arc<RwLock<Vec<DictionaryRule>>>,
}

impl LiveStream for ParakeetLive<'_, '_> {
    fn feed(&mut self, samples: &[f32]) -> Result<String> {
        if !samples.is_empty() {
            self.stream.feed(samples).map_err(tc_err)?;
        }
        Ok(self.stream.text().full)
    }

    fn finish(&mut self) -> Result<String> {
        self.stream.finalize().map_err(tc_err)?;
        let text = clean_transcript(&self.stream.snapshot().text);
        let guard = self.dictionary.read().ok();
        Ok(match guard {
            Some(rules) => apply_dictionary(&text, &rules),
            None => text,
        })
    }

    fn discard(&mut self) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_models_are_pinned_to_en() {
        unsafe { std::env::remove_var("WISPR_LANG") };
        assert_eq!(language_for_model("ggml-base.en.bin"), Some("en".into()));
        assert_eq!(language_for_model("ggml-large-v3-turbo.en.bin"), Some("en".into()));
    }

    #[test]
    fn multilingual_models_auto_detect() {
        unsafe { std::env::remove_var("WISPR_LANG") };
        assert_eq!(language_for_model("ggml-base.bin"), None);
    }

    #[test]
    fn non_speech_markers_collapse_spaces() {
        assert_eq!(clean_transcript("[BLANK_AUDIO]"), "");
        assert_eq!(clean_transcript("hello [MUSIC] world"), "hello world");
    }

    #[test]
    fn gguf_selects_parakeet() {
        assert!(is_gguf(Path::new("parakeet-unified-en-0.6b-Q8_0.gguf")));
        assert!(!is_gguf(Path::new("ggml-small.en.bin")));
    }
}
