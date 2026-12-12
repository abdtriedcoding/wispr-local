use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, Result};
use transcribe_cpp::{Model as TcModel, RunOptions, VadOptions};
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters,
};

fn tc_err(e: transcribe_cpp::Error) -> anyhow::Error {
    anyhow::anyhow!("transcribe.cpp: {e}")
}

/// GGUF models run on transcribe.cpp (Parakeet); whisper.cpp `.bin` models
/// keep the original whisper-rs path.
fn is_gguf(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gguf"))
}

pub const SILERO_VAD_FILE: &str = "silero-vad-v6.2-F32.gguf";

/// Locate the optional Silero VAD model: an explicit override wins, else the
/// file sitting next to the ASR model. `None` when neither exists (VAD is
/// best-effort; dictation works without it). Pure for testing.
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
            eprintln!("[wispr] could not load VAD {} ({err}); continuing without it", path.display());
            None
        }
    }
}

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

/// Whisper language for a model file name. English-only (`.en.`) models must
/// be pinned to "en"; multilingual models auto-detect when given `None`.
/// `WISPR_LANG` overrides both (`auto` forces detection).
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

/// One personal-dictionary replacement: what was heard -> what to type.
#[derive(Clone, Debug)]
pub struct DictionaryRule {
    pub from: String,
    pub to: String,
}

fn dictionary_path() -> Option<std::path::PathBuf> {
    if let Ok(path) = std::env::var("WISPR_DICTIONARY") {
        return Some(path.into());
    }
    std::env::var_os("APPDATA")
        .map(|dir| std::path::PathBuf::from(dir).join("wispr-local").join("dictionary.json"))
}

/// Load `%APPDATA%\wispr-local\dictionary.json` if present. Accepted shapes:
/// `{"wisper": "Wispr"}` or `[{"from": "wisper", "to": "Wispr"}]`.
/// A missing or malformed file simply means "no dictionary" — dictation must
/// never fail because of a hand-edited JSON file.
fn load_dictionary() -> Vec<DictionaryRule> {
    let Some(path) = dictionary_path() else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let mut rules = Vec::new();
    match &value {
        serde_json::Value::Object(map) => {
            for (from, to) in map {
                if let Some(to) = to.as_str() {
                    if !from.trim().is_empty() {
                        rules.push(DictionaryRule {
                            from: from.clone(),
                            to: to.to_string(),
                        });
                    }
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                let (Some(from), Some(to)) = (
                    item.get("from").and_then(|v| v.as_str()),
                    item.get("to").and_then(|v| v.as_str()),
                ) else {
                    continue;
                };
                if !from.trim().is_empty() {
                    rules.push(DictionaryRule {
                        from: from.to_string(),
                        to: to.to_string(),
                    });
                }
            }
        }
        _ => {}
    }
    rules
}

/// Apply dictionary replacements: case-insensitive, whole-phrase only (the
/// characters around a match must not be alphanumeric or `_`), and the
/// replacement is inserted exactly as written — that is the point of a
/// personal dictionary (canonical spellings of names and products).
pub fn apply_dictionary(text: &str, rules: &[DictionaryRule]) -> String {
    let mut out = text.to_string();
    for rule in rules {
        if rule.from.is_empty() {
            continue;
        }
        let haystack = out.to_ascii_lowercase();
        let needle = rule.from.to_ascii_lowercase();
        let mut result = String::with_capacity(out.len());
        let mut cursor = 0usize;
        let mut search_from = 0usize;
        while let Some(rel) = haystack[search_from..].find(&needle) {
            let start = search_from + rel;
            let end = start + needle.len();
            let boundary = |idx: usize, out: &str| -> bool {
                out.as_bytes().get(idx).is_none_or(|b| !b.is_ascii_alphanumeric() && *b != b'_')
            };
            let before_ok = start == 0 || boundary(start - 1, &out);
            let after_ok = boundary(end, &out);
            if before_ok && after_ok {
                result.push_str(&out[cursor..start]);
                result.push_str(&rule.to);
                cursor = end;
            }
            search_from = if before_ok && after_ok { end } else { start + 1 };
        }
        result.push_str(&out[cursor..]);
        out = result;
    }
    out
}

/// Speech-to-text engine, chosen by model file extension at load:
/// `.gguf` → Parakeet through transcribe.cpp (the engine T3 Code uses:
/// FastConformer encoder + greedy RNN-T, streaming-capable, memory-mapped
/// weights, no autoregressive decoder to hallucinate with), everything else
/// → the original whisper.cpp path.
enum Engine {
    Whisper(WhisperContext),
    Parakeet { model: Arc<TcModel> },
}

pub struct Transcriber {
    engine: Engine,
    /// Optional Silero VAD model (same folder as the ASR model, or
    /// `$WISPR_VAD`). Used as a silence gate before ASR.
    vad: Option<Arc<TcModel>>,
    streaming: bool,
    model: String,
    language: Option<String>,
    dictionary: Vec<DictionaryRule>,
}

impl Transcriber {
    pub fn load(path: &Path) -> Result<Self> {
        let model = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dictionary = load_dictionary();
        let vad = load_vad(path);
        if is_gguf(path) {
            let m = TcModel::load(path).map_err(tc_err).with_context(|| {
                format!("failed to load model {}", path.display())
            })?;
            let streaming = m.capabilities().map(|c| c.supports_streaming).unwrap_or(false);
            eprintln!("[wispr] engine: transcribe.cpp (streaming={streaming})");
            return Ok(Self {
                engine: Engine::Parakeet { model: Arc::new(m) },
                vad,
                streaming,
                model,
                language: None,
                dictionary,
            });
        }
        let ctx = WhisperContext::new_with_params(path, WhisperContextParameters::default())
            .with_context(|| format!("failed to load model {}", path.display()))?;
        eprintln!("[wispr] engine: whisper.cpp");
        Ok(Self {
            engine: Engine::Whisper(ctx),
            vad,
            streaming: false,
            language: language_for_model(&model),
            dictionary,
            model,
        })
    }

    pub fn model_name(&self) -> &str {
        &self.model
    }

    /// Whether this engine can caption audio live while it is being spoken
    /// (Parakeet streaming) — the desktop preview path.
    pub fn supports_streaming(&self) -> bool {
        self.streaming
    }

    /// True when the clip contains speech. Without a VAD model — or if VAD
    /// itself fails — this is optimistically true: never drop dictation on a
    /// gate's say-so alone.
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

    /// Run `f` with a live-caption stream (Parakeet only; `None` for the
    /// batch whisper path). The transcribe.cpp stream borrows its session,
    /// so the preview loop (poll → feed → finish) runs inside the closure
    /// on the caller's thread; the session lives exactly that long.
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
        // Scope `live` so the wrapper (and its &mut borrow) drops before
        // `stream` itself — Stream has a Drop impl that resets the native
        // lease, and the borrow must not outlive it.
        let result = {
            let mut live = ParakeetLive {
                stream: &mut stream,
                dictionary: self.dictionary.clone(),
            };
            f(&mut live)
        };
        Ok(Some(result))
    }

    pub fn transcribe(&self, samples: &[f32]) -> Result<String> {
        if samples.is_empty() {
            return Ok(String::new());
        }
        // Silence gate: with Silero loaded, a clip with no speech returns
        // empty immediately — no ASR compute spent, and no chance for an
        // autoregressive decoder to invent text over noise or silence.
        if !self.has_speech(samples) {
            return Ok(String::new());
        }
        match &self.engine {
            Engine::Whisper(ctx) => self.transcribe_whisper(ctx, samples),
            Engine::Parakeet { model } => {
                let mut session = model.session().map_err(tc_err)?;
                let result = session.run(samples, &RunOptions::default()).map_err(tc_err)?;
                Ok(apply_dictionary(&clean_transcript(&result.text), &self.dictionary))
            }
        }
    }

    fn transcribe_whisper(&self, ctx: &WhisperContext, samples: &[f32]) -> Result<String> {
        let mut state = ctx.create_state()?;
        // Beam search is noticeably more accurate than greedy decoding, and
        // disabling the temperature fallback (inc = 0) stops whisper.cpp from
        // retrying low-confidence segments with sampled decoding, which is
        // what produces invented/gibberish words in place of unclear speech.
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
        Ok(apply_dictionary(&clean_transcript(&out), &self.dictionary))
    }
}

/// A live caption stream: audio is fed in chunks as it is captured, so
/// transcription compute overlaps speaking instead of starting after the
/// stop tap.
pub trait LiveStream {
    /// Feed the next chunk of 16 kHz mono audio; returns the current live
    /// transcript (committed + tentative) for on-screen preview.
    fn feed(&mut self, samples: &[f32]) -> Result<String>;
    /// Finalize and return the transcript (personal dictionary applied).
    /// The stream is spent afterwards.
    fn finish(&mut self) -> Result<String>;
    /// Abandon the stream (cancelled take): reset native state so the
    /// model lease is released deterministically, not just on drop.
    fn discard(&mut self) -> Result<()>;
}

struct ParakeetLive<'s, 'b> {
    // 's = the session borrow inside Stream; 'b = this local &mut borrow
    // (shorter). Keeping them distinct lets the wrapper drop before Stream.
    stream: &'b mut transcribe_cpp::Stream<'s>,
    dictionary: Vec<DictionaryRule>,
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
        let text = self.stream.snapshot().text;
        Ok(apply_dictionary(&clean_transcript(&text), &self.dictionary))
    }

    fn discard(&mut self) -> Result<()> {
        // Stream::reset consumes the stream, which we cannot do through
        // &mut; dropping the wrapper at scope end resets it (RAII) and
        // releases the model lease. Nothing else to clean up.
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
        assert_eq!(language_for_model("ggml-large-v3.bin"), None);
    }

    #[test]
    fn dictionary_replaces_case_insensitively_with_canonical_spelling() {
        let rules = vec![DictionaryRule {
            from: "wisper".into(),
            to: "Wispr".into(),
        }];
        assert_eq!(
            apply_dictionary("I use Wisper and wisper daily", &rules),
            "I use Wispr and Wispr daily"
        );
    }

    #[test]
    fn dictionary_never_replaces_inside_a_word() {
        let rules = vec![DictionaryRule {
            from: "wisper".into(),
            to: "Wispr".into(),
        }];
        assert_eq!(apply_dictionary("wisperflow", &rules), "wisperflow");
        assert_eq!(apply_dictionary("my_wisper", &rules), "my_wisper");
    }

    #[test]
    fn dictionary_handles_phrases_and_empty_rules() {
        let rules = vec![DictionaryRule {
            from: "open code".into(),
            to: "OpenCode".into(),
        }];
        assert_eq!(apply_dictionary("open Open Code please", &rules), "open OpenCode please");
        assert_eq!(apply_dictionary("unchanged", &[]), "unchanged");
    }

    #[test]
    fn non_speech_markers_are_removed() {
        assert_eq!(clean_transcript("[BLANK_AUDIO]"), "");
        assert_eq!(clean_transcript("hello [MUSIC] world"), "hello  world");
    }

    #[test]
    fn gguf_extension_selects_parakeet_engine() {
        assert!(is_gguf(Path::new("parakeet-unified-en-0.6b-Q8_0.gguf")));
        assert!(is_gguf(Path::new("MODEL.GGUF")));
        assert!(!is_gguf(Path::new("ggml-small.en.bin")));
        assert!(!is_gguf(Path::new("model")));
    }

    #[test]
    fn vad_path_prefers_env_override_then_sibling() {
        let dir = std::env::temp_dir().join(format!("wispr-vad-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sibling = dir.join(SILERO_VAD_FILE);
        std::fs::write(&sibling, b"").unwrap();
        let model = dir.join("model.gguf");

        // Sibling next to the ASR model.
        assert_eq!(vad_path_for(&model, None), Some(sibling.clone()));
        // Explicit override wins when the file exists.
        let other = dir.join("custom-vad.gguf");
        std::fs::write(&other, b"").unwrap();
        assert_eq!(vad_path_for(&model, Some(other.to_str().unwrap())), Some(other.clone()));
        // Missing override / missing sibling: no VAD (never invented).
        assert_eq!(vad_path_for(&model, Some(dir.join("nope.gguf").to_str().unwrap())), None);
        let bare = dir.join("bare");
        std::fs::create_dir_all(&bare).unwrap();
        assert_eq!(vad_path_for(&bare.join("model.gguf"), None), None);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
