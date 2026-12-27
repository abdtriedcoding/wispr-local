use std::time::Duration;

use anyhow::{anyhow, Result};
use arboard::Clipboard;
use enigo::{Direction, Enigo, Key, Keyboard, Settings};

#[cfg(windows)]
pub fn foreground_if_foreign() -> Option<isize> {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == std::process::id() {
            None
        } else {
            Some(hwnd.0 as isize)
        }
    }
}

#[cfg(not(windows))]
pub fn foreground_if_foreign() -> Option<isize> {
    None
}

#[cfg(windows)]
pub fn ensure_foreground(hwnd: isize) {
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow},
    };

    unsafe {
        let target = HWND(hwnd as *mut core::ffi::c_void);
        if GetForegroundWindow() == target {
            return;
        }
        let _ = SetForegroundWindow(target);
        std::thread::sleep(Duration::from_millis(45));
    }
}

#[cfg(not(windows))]
pub fn ensure_foreground(_hwnd: isize) {}

#[cfg(windows)]
pub fn foreground_is(hwnd: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    unsafe { GetForegroundWindow().0 as isize == hwnd }
}

#[cfg(not(windows))]
pub fn foreground_is(_hwnd: isize) -> bool {
    false
}

#[cfg(windows)]
pub fn foreground_is_ours() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid == std::process::id()
    }
}

#[cfg(not(windows))]
pub fn foreground_is_ours() -> bool {
    false
}

pub fn copy_to_clipboard(text: &str) -> Result<()> {
    let mut clipboard = Clipboard::new()?;
    clipboard.set_text(text.to_owned())?;
    Ok(())
}

/// Fast clipboard paste (`Ctrl+V`). Wait for modifiers to release first so a
/// held Alt/Shift never mutates the paste chord. Optionally restores the user's
/// previous clipboard text after the target app finishes reading.
pub fn paste_text_ex(text: &str, restore_clipboard: bool) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    wait_for_modifiers_release(Duration::from_millis(900));

    let mut clipboard = Clipboard::new()?;
    let previous = if restore_clipboard {
        clipboard.get_text().ok()
    } else {
        None
    };
    clipboard.set_text(text.to_owned())?;
    std::thread::sleep(Duration::from_millis(35));

    let mut enigo = Enigo::new(&Settings::default())
        .map_err(|e| anyhow!("could not initialize input simulation: {e}"))?;
    enigo.key(Key::Control, Direction::Press)?;
    enigo.key(Key::Unicode('v'), Direction::Click)?;
    enigo.key(Key::Control, Direction::Release)?;

    if let Some(prev) = previous {
        std::thread::sleep(Duration::from_millis(160));
        let _ = clipboard.set_text(prev);
    }
    Ok(())
}

pub fn paste_text(text: &str) -> Result<()> {
    paste_text_ex(text, true)
}

/// Type text character-by-character as Unicode input (fallback mode).
pub fn type_text(text: &str) -> Result<()> {
    wait_for_modifiers_release(Duration::from_millis(900));
    let mut enigo = Enigo::new(&Settings::default())
        .map_err(|e| anyhow!("could not initialize input simulation: {e}"))?;
    let sanitized = text.replace(['\r', '\n'], " ");
    enigo.text(&sanitized)?;
    Ok(())
}

#[cfg(windows)]
fn wait_for_modifiers_release(timeout: Duration) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
    };

    fn is_down(key: VIRTUAL_KEY) -> bool {
        unsafe { (GetAsyncKeyState(key.0 as i32) as u16 & 0x8000) != 0 }
    }

    let started = std::time::Instant::now();
    while started.elapsed() < timeout {
        if ![VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
            .into_iter()
            .any(is_down)
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[cfg(not(windows))]
fn wait_for_modifiers_release(_timeout: Duration) {}
