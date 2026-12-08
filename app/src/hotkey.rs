use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_MENU,
};

use crate::{asr::Transcriber, audio::Recorder, inject};

fn is_down(key: VIRTUAL_KEY) -> bool {
    unsafe { (GetAsyncKeyState(key.0 as i32) as u16 & 0x8000) != 0 }
}

/// Any key or mouse button other than Ctrl and Alt that is currently down.
fn any_other_key_down() -> bool {
    // Ctrl and Alt are reported under both their generic and their
    // left/right virtual-key codes, so all of them have to be ignored.
    const CHORD: [u16; 6] = [
        VK_CONTROL.0,
        VK_MENU.0,
        0xA2, // VK_LCONTROL
        0xA3, // VK_RCONTROL
        0xA4, // VK_LMENU
        0xA5, // VK_RMENU
    ];
    (0x01u16..=0xFE).any(|vk| {
        !CHORD.contains(&vk) && unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
    })
}

/// A clean tap of Ctrl+Alt: both held together, then released, with no other
/// key pressed in between. AltGr only produces a character when a letter is
/// pressed together with Ctrl+Alt, so a clean tap never types anything.
#[derive(Default)]
pub struct CleanChord {
    started: Option<Instant>,
    dirty: bool,
}

impl CleanChord {
    const MIN_HOLD: Duration = Duration::from_millis(60);
    const MAX_HOLD: Duration = Duration::from_secs(3);

    /// True on the frame where a clean Ctrl+Alt tap was released.
    pub fn poll(&mut self) -> bool {
        if is_down(VK_CONTROL) && is_down(VK_MENU) {
            self.started.get_or_insert_with(Instant::now);
            if any_other_key_down() {
                self.dirty = true;
            }
            return false;
        }

        let Some(started) = self.started.take() else {
            self.dirty = false;
            return false;
        };
        let held = started.elapsed();
        let fired =
            !self.dirty && held >= Self::MIN_HOLD && held <= Self::MAX_HOLD;
        self.dirty = false;
        fired
    }
}

/// Dictation loop: tap Ctrl+Alt to start recording, tap it again to transcribe
/// and paste into the active window.
pub fn run(transcriber: Arc<Transcriber>) -> Result<()> {
    let mut detector = CleanChord::default();
    let mut recorder: Option<Recorder> = None;

    loop {
        if detector.poll() {
            match recorder.take() {
                None => match Recorder::start() {
                    Ok(rec) => {
                        recorder = Some(rec);
                        println!("● Recording... (tap Ctrl+Alt to stop)");
                    }
                    Err(err) => {
                        eprintln!("could not start recording: {err:#}");
                        std::thread::sleep(Duration::from_secs(1));
                    }
                },
                Some(rec) => {
                    let samples = rec.stop()?;
                    if samples.len() < 3200 {
                        println!("(too short, ignored)");
                    } else {
                        println!("Transcribing {:.1}s...", samples.len() as f32 / 16000.0);
                        match transcriber.transcribe(&samples) {
                            Ok(text) if !text.trim().is_empty() => {
                                println!("→ {text}");
                                if let Err(err) = inject::paste_text(&text) {
                                    eprintln!("paste failed: {err:#}");
                                }
                            }
                            Ok(_) => println!("(no speech detected)"),
                            Err(err) => eprintln!("transcription failed: {err:#}"),
                        }
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}
