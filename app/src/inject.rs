use std::time::Duration;

use anyhow::{anyhow, Result};
use arboard::Clipboard;
use enigo::{Direction, Enigo, Key, Keyboard, Settings};

/// The window that had focus before we started, unless it belongs to this process.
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

/// Bring `hwnd` back to the foreground if focus moved elsewhere.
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
        std::thread::sleep(Duration::from_millis(60));
    }
}

/// Whether `hwnd` is the window that currently has focus.
#[cfg(windows)]
pub fn foreground_is(hwnd: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    unsafe { GetForegroundWindow().0 as isize == hwnd }
}

/// Whether the focused window belongs to this process.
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
pub fn foreground_is(_hwnd: isize) -> bool {
    false
}

#[cfg(not(windows))]
pub fn foreground_is_ours() -> bool {
    false
}

#[cfg(not(windows))]
pub fn ensure_foreground(_hwnd: isize) {}

pub fn copy_to_clipboard(text: &str) -> Result<()> {
    let mut clipboard = Clipboard::new()?;
    clipboard.set_text(text.to_string())?;
    Ok(())
}

/// Type text into the focused window as Unicode input (layout independent).
pub fn type_text(text: &str) -> Result<()> {
    // If a modifier is still held, the text would become shortcuts.
    wait_for_modifiers_release(Duration::from_millis(1200));

    let mut enigo = Enigo::new(&Settings::default())
        .map_err(|e| anyhow!("could not initialize input simulation: {e}"))?;
    // Newlines would execute commands in a terminal; keep it to one line.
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
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(not(windows))]
fn wait_for_modifiers_release(_timeout: Duration) {}

/// Paste text into whatever window currently has focus.
pub fn paste_text(text: &str) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }

    let mut clipboard = Clipboard::new()?;
    let previous = clipboard.get_text().ok();
    clipboard.set_text(text.to_string())?;
    // Give the clipboard a moment to settle before the target app reads it.
    std::thread::sleep(Duration::from_millis(60));

    let mut enigo = Enigo::new(&Settings::default())
        .map_err(|e| anyhow!("could not initialize input simulation: {e}"))?;
    enigo.key(Key::Control, Direction::Press)?;
    enigo.key(Key::Unicode('v'), Direction::Click)?;
    enigo.key(Key::Control, Direction::Release)?;

    // Let the paste happen before restoring the old clipboard.
    std::thread::sleep(Duration::from_millis(150));
    if let Some(previous) = previous {
        let _ = clipboard.set_text(previous);
    }
    Ok(())
}
