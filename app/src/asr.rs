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

pub struct Transcriber {
    ctx: WhisperContext,
    model: String,
    language: Option<String>,
    dictionary: Vec<DictionaryRule>,
}

impl Transcriber {
    pub fn load(path: &Path) -> Result<Self> {
        let ctx = WhisperContext::new_with_params(path, WhisperContextParameters::default())
            .with_context(|| format!("failed to load model {}", path.display()))?;
        let model = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(Self {
            language: language_for_model(&model),
            dictionary: load_dictionary(),
            ctx,
            model,
        })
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
}
