use std::path::PathBuf;

use serde_json::{json, Value};

use crate::config::{app_data_dir, write_atomic};

/// One personal-dictionary replacement: what was heard -> canonical spelling.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DictionaryRule {
    pub from: String,
    pub to: String,
}

pub fn dictionary_path() -> PathBuf {
    if let Ok(path) = std::env::var("WISPR_DICTIONARY") {
        if !path.trim().is_empty() {
            return PathBuf::from(path);
        }
    }
    app_data_dir().join("dictionary.json")
}

/// Load `%APPDATA%\wispr-local\dictionary.json` if present. Accepts both:
/// `{"wisper": "Wispr"}` and `[{"from": "wisper", "to": "Wispr"}]`.
/// Never fails on a missing or malformed file.
pub fn load_dictionary() -> Vec<DictionaryRule> {
    let path = dictionary_path();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    parse_dictionary(&text)
}

pub fn parse_dictionary(text: &str) -> Vec<DictionaryRule> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut rules = Vec::new();
    match &value {
        Value::Object(map) => {
            for (from, to) in map {
                if let Some(to) = to.as_str() {
                    if !from.trim().is_empty() {
                        rules.push(DictionaryRule {
                            from: from.trim().to_owned(),
                            to: to.to_owned(),
                        });
                    }
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                let (Some(from), Some(to)) = (
                    item.get("from").and_then(Value::as_str),
                    item.get("to").and_then(Value::as_str),
                ) else {
                    continue;
                };
                if !from.trim().is_empty() {
                    rules.push(DictionaryRule {
                        from: from.trim().to_owned(),
                        to: to.to_owned(),
                    });
                }
            }
        }
        _ => {}
    }
    rules
}

pub fn save_dictionary(rules: &[DictionaryRule]) -> Result<(), String> {
    let arr: Vec<Value> = rules
        .iter()
        .filter(|r| !r.from.trim().is_empty())
        .map(|r| json!({ "from": r.from.trim(), "to": r.to }))
        .collect();
    let content = serde_json::to_string_pretty(&Value::Array(arr))
        .map_err(|e| format!("failed to serialize dictionary: {e}"))?;
    write_atomic(&dictionary_path(), &content)
        .map_err(|e| format!("failed to save dictionary: {e}"))
}

/// Apply dictionary replacements: case-insensitive, whole-phrase only,
/// longest phrases first so `"open code"` always beats `"code"`.
pub fn apply_dictionary(text: &str, rules: &[DictionaryRule]) -> String {
    if rules.is_empty() || text.is_empty() {
        return text.to_owned();
    }
    let mut sorted: Vec<&DictionaryRule> = rules
        .iter()
        .filter(|r| !r.from.trim().is_empty())
        .collect();
    sorted.sort_by(|a, b| b.from.len().cmp(&a.from.len()));

    let mut out = text.to_owned();
    for rule in sorted {
        let needle = rule.from.to_lowercase();
        if needle.is_empty() {
            continue;
        }
        let mut result = String::with_capacity(out.len());
        let out_lower = out.to_lowercase();
        // Safe ASCII/UTF-8 scan on chars to avoid byte-index mismatch when
        // lowercase changes UTF-8 byte length.
        if out.len() != out_lower.len() {
            // Fall back to simple char-based scan for non-ASCII case folding.
            out = replace_word_unicode(&out, &rule.from, &rule.to);
            continue;
        }
        let mut cursor = 0usize;
        let mut search_from = 0usize;
        while let Some(rel) = out_lower[search_from..].find(&needle) {
            let start = search_from + rel;
            let end = start + needle.len();
            let before_ok = out[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric() && c != '_');
            let after_ok = out[end..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric() && c != '_');
            if before_ok && after_ok {
                result.push_str(&out[cursor..start]);
                result.push_str(&rule.to);
                cursor = end;
                search_from = end;
            } else {
                let step = out[start..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
                search_from = start + step;
            }
        }
        result.push_str(&out[cursor..]);
        out = result;
    }
    out
}

fn replace_word_unicode(text: &str, from: &str, to: &str) -> String {
    let target: Vec<char> = from.chars().flat_map(|c| c.to_lowercase()).collect();
    if target.is_empty() {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let before_ok = i == 0 || (!chars[i - 1].is_alphanumeric() && chars[i - 1] != '_');
        if before_ok && i + target.len() <= chars.len() {
            let slice_lower: Vec<char> = chars[i..i + target.len()]
                .iter()
                .flat_map(|c| c.to_lowercase())
                .collect();
            let after_ok = i + target.len() == chars.len()
                || (!chars[i + target.len()].is_alphanumeric()
                    && chars[i + target.len()] != '_');
            if slice_lower == target && after_ok {
                out.push_str(to);
                i += target.len();
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_case_insensitively_with_whole_word_boundary() {
        let rules = vec![DictionaryRule {
            from: "wisper".into(),
            to: "Wispr".into(),
        }];
        assert_eq!(
            apply_dictionary("I use Wisper, wisper, and wisperflow.", &rules),
            "I use Wispr, Wispr, and wisperflow."
        );
    }

    #[test]
    fn longest_phrase_wins() {
        let rules = vec![
            DictionaryRule {
                from: "code".into(),
                to: "CODE".into(),
            },
            DictionaryRule {
                from: "open code".into(),
                to: "OpenCode".into(),
            },
        ];
        assert_eq!(
            apply_dictionary("open code editor", &rules),
            "OpenCode editor"
        );
    }

    #[test]
    fn parses_object_and_array_formats() {
        let obj = parse_dictionary(r#"{"wisper": "Wispr", "t3": "T3"}"#);
        assert_eq!(obj.len(), 2);
        let arr = parse_dictionary(r#"[{"from": "open code", "to": "OpenCode"}]"#);
        assert_eq!(arr[0].to, "OpenCode");
    }
}
