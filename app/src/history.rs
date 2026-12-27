use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::{json, Value};

use crate::config::{app_data_dir, write_atomic};

pub const MAX_HISTORY: usize = 200;

#[derive(Clone, Debug)]
pub struct HistoryItem {
    pub id: u64,
    pub text: String,
    pub elapsed: f32,
    pub at: SystemTime,
    pub model: String,
}

impl HistoryItem {
    pub fn word_count(&self) -> usize {
        self.text.split_whitespace().count()
    }
}

pub fn history_path() -> PathBuf {
    app_data_dir().join("history.json")
}

pub fn next_id(items: &[HistoryItem]) -> u64 {
    items.iter().map(|i| i.id).max().unwrap_or(0).saturating_add(1)
}

pub fn load_history() -> Vec<HistoryItem> {
    let Ok(text) = std::fs::read_to_string(history_path()) else {
        return Vec::new();
    };
    parse_history(&text)
}

pub fn parse_history(text: &str) -> Vec<HistoryItem> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(items.len().min(MAX_HISTORY));
    for (idx, item) in items.iter().enumerate() {
        let Some(text) = item.get("text").and_then(Value::as_str) else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        let elapsed = item
            .get("elapsed")
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as f32;
        let at_secs = item.get("at").and_then(Value::as_f64).unwrap_or(0.0).max(0.0);
        let model = item
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let id = item
            .get("id")
            .and_then(Value::as_u64)
            .unwrap_or((items.len() - idx) as u64);
        out.push(HistoryItem {
            id,
            text: text.to_owned(),
            elapsed,
            at: UNIX_EPOCH + Duration::from_secs_f64(at_secs),
            model,
        });
        if out.len() >= MAX_HISTORY {
            break;
        }
    }
    out
}

pub fn save_history(history: &[HistoryItem]) {
    let items: Vec<Value> = history
        .iter()
        .take(MAX_HISTORY)
        .map(|item| {
            let at = item
                .at
                .duration_since(UNIX_EPOCH)
                .map(|since| since.as_secs_f64())
                .unwrap_or(0.0);
            json!({
                "id": item.id,
                "text": item.text,
                "elapsed": item.elapsed,
                "at": at,
                "model": item.model,
            })
        })
        .collect();
    if let Err(err) = write_atomic(&history_path(), &Value::Array(items).to_string()) {
        eprintln!("[wispr] failed to save history: {err}");
    }
}

pub fn export_plain_text(history: &[HistoryItem]) -> String {
    let mut out = String::new();
    for item in history {
        let label = format_clock_time(item.at);
        out.push_str(&format!("[{} | {:.2}s]\n{}\n\n", label, item.elapsed, item.text));
    }
    out
}

pub fn relative_time(at: SystemTime) -> String {
    let secs = SystemTime::now()
        .duration_since(at)
        .map(|since| since.as_secs())
        .unwrap_or(0);
    match secs {
        0..=9 => "just now".to_owned(),
        10..=59 => format!("{secs}s ago"),
        60..=3599 => format!("{}m ago", secs / 60),
        3600..=86399 => format!("{}h ago", secs / 3600),
        _ => format!("{}d ago", secs / 86400),
    }
}

pub fn format_clock_time(at: SystemTime) -> String {
    let secs = at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let offset = local_utc_offset_secs();
    let local = (secs as i64 + offset).rem_euclid(86400);
    let h = local / 3600;
    let m = (local % 3600) / 60;
    format!("{h:02}:{m:02}")
}

pub fn day_index(at: SystemTime) -> i64 {
    let secs = at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    let offset = local_utc_offset_secs();
    (secs + offset).div_euclid(86400)
}

pub fn bucket_label(at: SystemTime) -> &'static str {
    let today = day_index(SystemTime::now());
    let d = day_index(at);
    if d == today {
        "Today"
    } else if d == today - 1 {
        "Yesterday"
    } else {
        "Earlier"
    }
}

#[derive(Default, Clone, Copy)]
pub struct TodayStats {
    pub count: usize,
    pub words: usize,
    pub avg_elapsed: f32,
}

pub fn today_stats(history: &[HistoryItem]) -> TodayStats {
    let today = day_index(SystemTime::now());
    let mut count = 0usize;
    let mut words = 0usize;
    let mut sum_elapsed = 0.0f32;
    let mut elapsed_count = 0usize;
    for item in history {
        if day_index(item.at) == today {
            count += 1;
            words += item.word_count();
            if item.elapsed > 0.0 && item.elapsed < 120.0 {
                sum_elapsed += item.elapsed;
                elapsed_count += 1;
            }
        }
    }
    TodayStats {
        count,
        words,
        avg_elapsed: if elapsed_count > 0 {
            sum_elapsed / elapsed_count as f32
        } else {
            0.0
        },
    }
}

#[cfg(windows)]
fn local_utc_offset_secs() -> i64 {
    // GetTimeZoneInformation returns bias in minutes: UTC = local + bias.
    // Querying without extra features: compute via Windows CRT? No, use a
    // quick fallback using std if unavailable; IST (+05:30) or UTC is handled
    // cleanly by calling GetSystemTime/SystemTimeToTzSpecificLocalTime?
    // Even simpler: cache offset computed from Win32 `GetLocalTime` vs `GetSystemTime`.
    use std::sync::OnceLock;
    static OFFSET: OnceLock<i64> = OnceLock::new();
    *OFFSET.get_or_init(|| {
        unsafe extern "system" {
            fn GetTimeZoneInformation(lp: *mut TimeZoneInfo) -> u32;
        }
        #[repr(C)]
        struct SystemTimeWin {
            year: u16,
            month: u16,
            dow: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            ms: u16,
        }
        #[repr(C)]
        struct TimeZoneInfo {
            bias: i32,
            standard_name: [u16; 32],
            standard_date: SystemTimeWin,
            standard_bias: i32,
            daylight_name: [u16; 32],
            daylight_date: SystemTimeWin,
            daylight_bias: i32,
        }
        unsafe {
            let mut tzi = std::mem::zeroed::<TimeZoneInfo>();
            let state = GetTimeZoneInformation(&mut tzi);
            let total_bias_min = match state {
                1 => tzi.bias + tzi.standard_bias,
                2 => tzi.bias + tzi.daylight_bias,
                _ => tzi.bias,
            };
            -(total_bias_min as i64) * 60
        }
    })
}

#[cfg(not(windows))]
fn local_utc_offset_secs() -> i64 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_legacy_history_without_id_or_model() {
        let json = r#"[{"at":1797922654.7,"elapsed":0.58,"text":"hello world"}]"#;
        let items = parse_history(json);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].text, "hello world");
        assert_eq!(items[0].word_count(), 2);
        assert_eq!(items[0].id, 1);
    }

    #[test]
    fn history_round_trips_through_temp_dir() {
        let dir = std::env::temp_dir().join(format!("wispr-hist-v2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let prev = std::env::var("APPDATA").ok();
        unsafe { std::env::set_var("APPDATA", &dir) };

        save_history(&[HistoryItem {
            id: 42,
            text: "testing save".into(),
            elapsed: 0.75,
            at: SystemTime::now(),
            model: "parakeet".into(),
        }]);
        let loaded = load_history();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, 42);
        assert_eq!(loaded[0].model, "parakeet");

        match prev {
            Some(v) => unsafe { std::env::set_var("APPDATA", v) },
            None => unsafe { std::env::remove_var("APPDATA") },
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
