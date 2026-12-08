# Wispr Local

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Platform: Windows](https://img.shields.io/badge/platform-Windows-0078D6.svg)](#requirements)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-DEA584.svg)](https://www.rust-lang.org/)
[![Runs offline](https://img.shields.io/badge/runs-100%25%20offline-2E7D32.svg)](#the-desktop-app)

A private, offline, subscription-free dictation app for Windows, inspired by Wispr Flow.
Speech is transcribed locally with Whisper (via whisper.cpp). Nothing leaves the machine.

## Overview

![Wispr Local — app overview](docs/overview.mp4)

A walkthrough of the app: dictating with `Ctrl+Alt`, the floating widget, and the dashboard. ([Download the video](docs/overview.mp4) if the player doesn't load.)

| Floating widget | Recording |
|---|---|
| ![Widget](docs/widget.png) | ![Recording](docs/widget-recording.png) |

Tap `Ctrl+Alt` anywhere to dictate, or click the floating mic. The text is typed into
whatever window you were in, and kept in your local history.

## Quick start

```powershell
git clone https://github.com/abdtriedcoding/wispr-local.git
cd wispr-local
# Download ggml-base.en.bin (Whisper base.en) into models\ - see Build below.
. .\env.ps1
cd app; cargo build --release; cd ..
.\install.ps1
```

Then launch **Wispr Local** from your desktop or the Start Menu.

## The desktop app

Launch `Wispr Local` from the desktop shortcut (or `run.ps1`). It is a native Rust
application built with `eframe`/`egui`:

- **Tray icon** - left click opens the dashboard; the menu has *Open dashboard*,
  *Toggle dictation* and *Quit Wispr Local*.
- **Dashboard** - live status, the push-to-talk keys, an animated waveform, recent
  transcripts with copy buttons, an auto-paste toggle, and drag & drop for WAV files.
- **Floating widget** - a small always-on-top mic button you can drag anywhere on
  screen; its position is remembered between restarts. It pulses while recording,
  spins while transcribing, and flashes a check when the text has been inserted.
  Clicking it only listens: the transcript goes to the recent list and the
  clipboard and is never typed into another app, so a mic click can never hand
  focus to a different window. Dragging is done from the rim, clicking from the
  centre, so a tap is never swallowed by a window drag. While you drag, a
  *Drop to close* target appears at the bottom of the screen; dropping the
  widget on it closes the app.
- **Push-to-talk** - tap `Ctrl+Alt` anywhere in Windows to start, speak, then
  tap it again. The
  transcript is typed straight into the window you were dictating into, so you
  can keep going or press Enter. It is also left in the clipboard as a fallback.
- Closing the dashboard hides it to the tray; the app keeps running.

## Requirements

- Windows 10/11, a microphone.
- For building: Rust (GNU toolchain here), MinGW-w64, CMake, libclang for bindgen.
  See `env.ps1` for the paths used in this setup.

## Build

The Whisper model is not in the repo (it is ~148 MB). Download `ggml-base.en.bin`
from [huggingface.co/ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp)
and put it in `models\`.

```powershell
. .\env.ps1
cd app
cargo build --release
```

The binary is `app\target\release\wispr-local.exe`. The MinGW runtime DLLs must sit
next to it for it to run standalone:

## Install

```powershell
.\install.ps1
```

Creates a desktop shortcut and a Start Menu entry (so Windows search finds the
app) using the application icon, and registers `wispr-local` under App Paths.
The app runs as a single instance - launching it again reopens the dashboard of
the running copy.

## CLI modes

```
wispr-local [desktop] [--model <path>]            # desktop app (default)
wispr-local serve [--port <port>] [--no-hotkey]   # local web UI at 127.0.0.1:7878
wispr-local transcribe <file.wav> [--paste]
wispr-local mic-test [--seconds <n>] [--out <file.wav>]
wispr-local paste <text>
wispr-local devices
```

Set `WISPR_MODEL` to change the default model path.

## Architecture

```
cpal mic capture ──► resample 16 kHz ──► whisper.cpp (whisper-rs)
                                              │
browser/WAV upload ───────────────────────────┤
                                              ▼
                          transcript ──► arboard clipboard + enigo Ctrl+V
```

| File | Responsibility |
|---|---|
| `app/src/main.rs` | CLI, model resolution, desktop/serve entry points |
| `app/src/asr.rs` | Whisper context, transcription, non-speech marker cleanup |
| `app/src/audio.rs` | WAV decoding, resampling, microphone recording, level meter |
| `app/src/hotkey.rs` | Dictation chord detection (clean `Ctrl+Alt` tap) |
| `app/src/inject.rs` | Clipboard + paste into the focused window |
| `app/src/desktop/mod.rs` | Desktop app: tray, hotkey worker, widget viewport, review state, config |
| `app/src/desktop/ui.rs` | Dashboard and floating widget rendering, theme |
| `app/src/web.rs` | Optional local HTTP server and JSON API |
| `app/src/web/index.html` | Optional web UI |

## Notes on this machine's setup

The build uses a user-scoped toolchain (no admin rights):

- Rust `stable-x86_64-pc-windows-gnu` via rustup
- MinGW-w64 (WinLibs) for the C/C++ toolchain
- CMake from WinGet
- libclang from the Python `libclang` package (for bindgen)

`app/vendor/whisper-rs-sys` is a locally patched copy of the crate to support the
MinGW toolchain (MSVC-only flags and library naming).

## Performance

- Model: `ggml-base.en` (~148 MB), loaded once at startup.
- Release build: ~4x real-time transcription on this CPU (7.9 s of speech in ~1.9 s).
- Threads capped at 4 (the CPU has 2 performance cores).
- Desktop app working set: ~285 MB including the model.

## License

MIT - see [LICENSE](LICENSE).
