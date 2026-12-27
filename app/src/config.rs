use std::path::{Path, PathBuf};

use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HotkeyPreset {
    #[default]
    CtrlAlt,
    CtrlShiftSpace,
    CtrlSpace,
    RightAlt,
    F9,
    F8,
}

impl HotkeyPreset {
    pub const ALL: [HotkeyPreset; 6] = [
        HotkeyPreset::CtrlAlt,
        HotkeyPreset::CtrlShiftSpace,
        HotkeyPreset::CtrlSpace,
        HotkeyPreset::RightAlt,
        HotkeyPreset::F9,
        HotkeyPreset::F8,
    ];

    pub fn id(self) -> &'static str {
        match self {
            HotkeyPreset::CtrlAlt => "ctrl_alt",
            HotkeyPreset::CtrlShiftSpace => "ctrl_shift_space",
            HotkeyPreset::CtrlSpace => "ctrl_space",
            HotkeyPreset::RightAlt => "right_alt",
            HotkeyPreset::F9 => "f9",
            HotkeyPreset::F8 => "f8",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s {
            "ctrl_shift_space" => HotkeyPreset::CtrlShiftSpace,
            "ctrl_space" => HotkeyPreset::CtrlSpace,
            "right_alt" => HotkeyPreset::RightAlt,
            "f9" => HotkeyPreset::F9,
            "f8" => HotkeyPreset::F8,
            _ => HotkeyPreset::CtrlAlt,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            HotkeyPreset::CtrlAlt => "Ctrl + Alt",
            HotkeyPreset::CtrlShiftSpace => "Ctrl + Shift + Space",
            HotkeyPreset::CtrlSpace => "Ctrl + Space",
            HotkeyPreset::RightAlt => "Right Alt",
            HotkeyPreset::F9 => "F9",
            HotkeyPreset::F8 => "F8",
        }
    }

    pub fn keys(self) -> &'static [&'static str] {
        match self {
            HotkeyPreset::CtrlAlt => &["Ctrl", "Alt"],
            HotkeyPreset::CtrlShiftSpace => &["Ctrl", "Shift", "Space"],
            HotkeyPreset::CtrlSpace => &["Ctrl", "Space"],
            HotkeyPreset::RightAlt => &["Right Alt"],
            HotkeyPreset::F9 => &["F9"],
            HotkeyPreset::F8 => &["F8"],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TriggerMode {
    #[default]
    Toggle,
    Hold,
}

impl TriggerMode {
    pub fn id(self) -> &'static str {
        match self {
            TriggerMode::Toggle => "toggle",
            TriggerMode::Hold => "hold",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s {
            "hold" => TriggerMode::Hold,
            _ => TriggerMode::Toggle,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TriggerMode::Toggle => "Tap to toggle",
            TriggerMode::Hold => "Hold to talk",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

impl ThemeMode {
    pub fn id(self) -> &'static str {
        match self {
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s {
            "light" => ThemeMode::Light,
            _ => ThemeMode::Dark,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AppConfig {
    /// Physical screen center of the floating pill (pixels).
    pub widget_center_px: Option<[i32; 2]>,
    pub show_widget: bool,
    pub widget_inserts: bool,
    pub auto_paste: bool,
    pub copy_to_clipboard: bool,
    pub restore_clipboard: bool,
    pub fast_paste: bool,
    pub sound_cues: bool,
    pub hotkey_preset: HotkeyPreset,
    pub trigger_mode: TriggerMode,
    pub mic_device: Option<String>,
    pub model_path: Option<String>,
    pub theme: ThemeMode,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            widget_center_px: None,
            show_widget: true,
            widget_inserts: true,
            auto_paste: true,
            copy_to_clipboard: true,
            restore_clipboard: false,
            fast_paste: true,
            sound_cues: true,
            hotkey_preset: HotkeyPreset::CtrlAlt,
            trigger_mode: TriggerMode::Toggle,
            mic_device: None,
            model_path: None,
            theme: ThemeMode::Dark,
        }
    }
}

pub fn app_data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|dir| PathBuf::from(dir).join("wispr-local"))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn config_path() -> PathBuf {
    app_data_dir().join("config.json")
}

pub fn write_atomic(path: &Path, contents: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, contents)?;
    std::fs::rename(&tmp, path)
}

impl AppConfig {
    pub fn load() -> Self {
        let Ok(text) = std::fs::read_to_string(config_path()) else {
            return Self::default();
        };
        let Ok(v) = serde_json::from_str::<Value>(&text) else {
            return Self::default();
        };
        Self::from_json(&v)
    }

    pub fn from_json(v: &Value) -> Self {
        let mut cfg = Self::default();
        if let Some(arr) = v.get("widget_center_px").and_then(Value::as_array) {
            if let (Some(x), Some(y)) = (
                arr.first().and_then(Value::as_i64),
                arr.get(1).and_then(Value::as_i64),
            ) {
                cfg.widget_center_px = Some([x as i32, y as i32]);
            }
        }
        if let Some(b) = v.get("show_widget").and_then(Value::as_bool) {
            cfg.show_widget = b;
        }
        if let Some(b) = v.get("widget_inserts").and_then(Value::as_bool) {
            cfg.widget_inserts = b;
        }
        if let Some(b) = v.get("auto_paste").and_then(Value::as_bool) {
            cfg.auto_paste = b;
        }
        if let Some(b) = v.get("copy_to_clipboard").and_then(Value::as_bool) {
            cfg.copy_to_clipboard = b;
        }
        if let Some(b) = v.get("restore_clipboard").and_then(Value::as_bool) {
            cfg.restore_clipboard = b;
        }
        if let Some(b) = v.get("fast_paste").and_then(Value::as_bool) {
            cfg.fast_paste = b;
        }
        if let Some(b) = v.get("sound_cues").and_then(Value::as_bool) {
            cfg.sound_cues = b;
        }
        if let Some(s) = v.get("hotkey_preset").and_then(Value::as_str) {
            cfg.hotkey_preset = HotkeyPreset::from_id(s);
        }
        if let Some(s) = v.get("trigger_mode").and_then(Value::as_str) {
            cfg.trigger_mode = TriggerMode::from_id(s);
        }
        if let Some(s) = v.get("mic_device").and_then(Value::as_str) {
            if !s.trim().is_empty() {
                cfg.mic_device = Some(s.to_owned());
            }
        }
        if let Some(s) = v.get("model_path").and_then(Value::as_str) {
            if !s.trim().is_empty() {
                cfg.model_path = Some(s.to_owned());
            }
        }
        if let Some(s) = v.get("theme").and_then(Value::as_str) {
            cfg.theme = ThemeMode::from_id(s);
        }
        cfg
    }

    pub fn to_json(&self) -> Value {
        json!({
            "widget_center_px": self.widget_center_px,
            "show_widget": self.show_widget,
            "widget_inserts": self.widget_inserts,
            "auto_paste": self.auto_paste,
            "copy_to_clipboard": self.copy_to_clipboard,
            "restore_clipboard": self.restore_clipboard,
            "fast_paste": self.fast_paste,
            "sound_cues": self.sound_cues,
            "hotkey_preset": self.hotkey_preset.id(),
            "trigger_mode": self.trigger_mode.id(),
            "mic_device": self.mic_device,
            "model_path": self.model_path,
            "theme": self.theme.id(),
        })
    }

    pub fn save(&self) {
        let content = serde_json::to_string_pretty(&self.to_json()).unwrap_or_else(|_| "{}".into());
        if let Err(err) = write_atomic(&config_path(), &content) {
            eprintln!("[wispr] failed to save config: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trips_all_fields() {
        let cfg = AppConfig {
            widget_center_px: Some([960, 1020]),
            show_widget: false,
            widget_inserts: false,
            auto_paste: false,
            copy_to_clipboard: true,
            restore_clipboard: true,
            fast_paste: false,
            sound_cues: false,
            hotkey_preset: HotkeyPreset::CtrlShiftSpace,
            trigger_mode: TriggerMode::Hold,
            mic_device: Some("USB Mic".into()),
            model_path: Some("models/parakeet.gguf".into()),
            theme: ThemeMode::Light,
        };
        let parsed = AppConfig::from_json(&cfg.to_json());
        assert_eq!(parsed.widget_center_px, Some([960, 1020]));
        assert!(!parsed.show_widget);
        assert!(!parsed.widget_inserts);
        assert!(!parsed.auto_paste);
        assert!(parsed.restore_clipboard);
        assert!(!parsed.fast_paste);
        assert!(!parsed.sound_cues);
        assert_eq!(parsed.hotkey_preset, HotkeyPreset::CtrlShiftSpace);
        assert_eq!(parsed.trigger_mode, TriggerMode::Hold);
        assert_eq!(parsed.mic_device.as_deref(), Some("USB Mic"));
        assert_eq!(parsed.theme, ThemeMode::Light);
    }

    #[test]
    fn config_tolerates_legacy_minimal_file() {
        let legacy = json!({ "widget_pos_v2": [1058.33, 159.0] });
        let parsed = AppConfig::from_json(&legacy);
        assert!(parsed.show_widget);
        assert!(parsed.auto_paste);
        assert_eq!(parsed.hotkey_preset, HotkeyPreset::CtrlAlt);
        assert_eq!(parsed.widget_center_px, None);
    }
}
