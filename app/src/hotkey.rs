use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_F8, VK_F9, VK_MENU, VK_RMENU, VK_SHIFT,
    VK_SPACE,
};

use crate::{
    asr::Transcriber,
    audio::Recorder,
    config::{HotkeyPreset, TriggerMode},
    inject,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyAction {
    Toggle,
    Start,
    Stop,
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    unsafe { (GetAsyncKeyState(key.0 as i32) as u16 & 0x8000) != 0 }
}

fn preset_chord_down(preset: HotkeyPreset) -> bool {
    match preset {
        HotkeyPreset::CtrlAlt => is_down(VK_CONTROL) && is_down(VK_MENU),
        HotkeyPreset::CtrlShiftSpace => {
            is_down(VK_CONTROL) && is_down(VK_SHIFT) && is_down(VK_SPACE)
        }
        HotkeyPreset::CtrlSpace => is_down(VK_CONTROL) && is_down(VK_SPACE) && !is_down(VK_SHIFT),
        HotkeyPreset::RightAlt => is_down(VK_RMENU) && !is_down(VK_CONTROL),
        HotkeyPreset::F9 => is_down(VK_F9) && !is_down(VK_CONTROL) && !is_down(VK_MENU),
        HotkeyPreset::F8 => is_down(VK_F8) && !is_down(VK_CONTROL) && !is_down(VK_MENU),
    }
}

fn is_ignored_vk(preset: HotkeyPreset, vk: u16) -> bool {
    // Always ignore IME/packet/unassigned codes that can falsely dirty a tap.
    if matches!(vk, 0x07 | 0xE5 | 0xE7 | 0xFF) {
        return true;
    }
    match preset {
        HotkeyPreset::CtrlAlt => matches!(vk, 0x11 | 0x12 | 0xA2 | 0xA3 | 0xA4 | 0xA5),
        HotkeyPreset::CtrlShiftSpace => {
            matches!(vk, 0x10 | 0x11 | 0x20 | 0xA0 | 0xA1 | 0xA2 | 0xA3)
        }
        HotkeyPreset::CtrlSpace => matches!(vk, 0x11 | 0x20 | 0xA2 | 0xA3),
        HotkeyPreset::RightAlt => matches!(vk, 0x12 | 0xA5),
        HotkeyPreset::F9 => vk == VK_F9.0,
        HotkeyPreset::F8 => vk == VK_F8.0,
    }
}

fn any_other_key_down(preset: HotkeyPreset) -> bool {
    (0x01u16..=0xFE).any(|vk| {
        !is_ignored_vk(preset, vk)
            && unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
    })
}

/// Pure detector state machine supporting both tap-to-toggle and hold-to-talk.
pub struct HotkeyDetector {
    preset: HotkeyPreset,
    mode: TriggerMode,
    started: Option<Instant>,
    dirty: bool,
    holding_active: bool,
}

impl Default for HotkeyDetector {
    fn default() -> Self {
        Self::new(HotkeyPreset::CtrlAlt, TriggerMode::Toggle)
    }
}

impl HotkeyDetector {
    const MIN_TAP: Duration = Duration::from_millis(45);
    const MAX_TAP: Duration = Duration::from_secs(3);
    const HOLD_DELAY: Duration = Duration::from_millis(120);

    pub fn new(preset: HotkeyPreset, mode: TriggerMode) -> Self {
        Self {
            preset,
            mode,
            started: None,
            dirty: false,
            holding_active: false,
        }
    }

    pub fn set_config(&mut self, preset: HotkeyPreset, mode: TriggerMode) {
        if self.preset != preset || self.mode != mode {
            self.preset = preset;
            self.mode = mode;
            self.started = None;
            self.dirty = false;
            self.holding_active = false;
        }
    }

    pub fn poll(&mut self) -> Option<HotkeyAction> {
        let down = preset_chord_down(self.preset);
        let other = if down {
            any_other_key_down(self.preset)
        } else {
            false
        };
        self.step(down, other, Instant::now())
    }

    /// Deterministic step function for unit testing.
    fn step(&mut self, down: bool, other_key: bool, now: Instant) -> Option<HotkeyAction> {
        match self.mode {
            TriggerMode::Toggle => {
                if down {
                    self.started.get_or_insert(now);
                    if other_key {
                        self.dirty = true;
                    }
                    return None;
                }
                let started = self.started.take()?;
                let held = now.saturating_duration_since(started);
                let fired = !self.dirty && held >= Self::MIN_TAP && held <= Self::MAX_TAP;
                self.dirty = false;
                fired.then_some(HotkeyAction::Toggle)
            }
            TriggerMode::Hold => {
                if down {
                    let started = *self.started.get_or_insert(now);
                    if other_key && !self.holding_active {
                        self.dirty = true;
                    }
                    if !self.holding_active
                        && !self.dirty
                        && now.saturating_duration_since(started) >= Self::HOLD_DELAY
                    {
                        self.holding_active = true;
                        return Some(HotkeyAction::Start);
                    }
                    return None;
                }
                self.started = None;
                self.dirty = false;
                if self.holding_active {
                    self.holding_active = false;
                    return Some(HotkeyAction::Stop);
                }
                None
            }
        }
    }
}

/// CLI dictation loop (`wispr-local serve`).
pub fn run(transcriber: Arc<Transcriber>) -> Result<()> {
    let mut detector = HotkeyDetector::default();
    let mut recorder: Option<Recorder> = None;

    loop {
        if let Some(action) = detector.poll() {
            match (action, recorder.take()) {
                (HotkeyAction::Toggle | HotkeyAction::Start, None) => match Recorder::start() {
                    Ok(rec) => {
                        recorder = Some(rec);
                        println!("● Recording... (tap Ctrl+Alt to stop)");
                    }
                    Err(err) => {
                        eprintln!("could not start recording: {err:#}");
                        std::thread::sleep(Duration::from_secs(1));
                    }
                },
                (HotkeyAction::Toggle | HotkeyAction::Stop, Some(rec)) => {
                    let samples = rec.stop()?;
                    if samples.len() < 3200 {
                        println!("(too short, ignored)");
                    } else {
                        println!("Transcribing {:.1}s...", samples.len() as f32 / 16000.0);
                        match transcriber.transcribe(&samples) {
                            Ok(text) if !text.trim().is_empty() => {
                                println!("→ {text}");
                                if let Err(err) = inject::paste_text_ex(&text, false) {
                                    eprintln!("paste failed: {err:#}");
                                }
                            }
                            Ok(_) => println!("(no speech detected)"),
                            Err(err) => eprintln!("transcription failed: {err:#}"),
                        }
                    }
                }
                (_, other) => recorder = other,
            }
        }
        std::thread::sleep(Duration::from_millis(12));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_fires_on_clean_tap() {
        let mut d = HotkeyDetector::new(HotkeyPreset::CtrlAlt, TriggerMode::Toggle);
        let t0 = Instant::now();
        assert_eq!(d.step(true, false, t0), None);
        assert_eq!(d.step(true, false, t0 + Duration::from_millis(100)), None);
        assert_eq!(
            d.step(false, false, t0 + Duration::from_millis(120)),
            Some(HotkeyAction::Toggle)
        );
    }

    #[test]
    fn toggle_ignores_dirty_chord() {
        let mut d = HotkeyDetector::new(HotkeyPreset::CtrlAlt, TriggerMode::Toggle);
        let t0 = Instant::now();
        assert_eq!(d.step(true, false, t0), None);
        assert_eq!(d.step(true, true, t0 + Duration::from_millis(80)), None);
        assert_eq!(d.step(false, false, t0 + Duration::from_millis(140)), None);
    }

    #[test]
    fn hold_emits_start_then_stop() {
        let mut d = HotkeyDetector::new(HotkeyPreset::CtrlAlt, TriggerMode::Hold);
        let t0 = Instant::now();
        assert_eq!(d.step(true, false, t0), None);
        assert_eq!(
            d.step(true, false, t0 + Duration::from_millis(150)),
            Some(HotkeyAction::Start)
        );
        assert_eq!(d.step(true, false, t0 + Duration::from_millis(500)), None);
        assert_eq!(
            d.step(false, false, t0 + Duration::from_millis(600)),
            Some(HotkeyAction::Stop)
        );
    }
}
