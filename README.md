# Wispr Local

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Platform: Windows](https://img.shields.io/badge/platform-Windows-0078D6.svg)](#quick-start)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-DEA584.svg)](#why-rust-vs-electron)
[![100% Offline](https://img.shields.io/badge/runs-100%25%20offline-2E7D32.svg)](#privacy)

A fast, private, subscription-free dictation app for Windows — built in **Rust** as an offline alternative to Wispr Flow. Tap a shortcut anywhere (or click the floating pill), speak, and your words are transcribed locally and pasted straight into whatever app you're using.

> **v2 Redesign:** Rebuilt and redesigned from scratch with **Gemini Helium**.

## Screenshots

| Studio | Settings |
|---|---|
| ![Studio Dashboard](docs/dashboard.png) | ![Settings](docs/settings.png) |

| Floating pill (hover) | Recording bar |
|---|---|
| ![Floating Pill](docs/widget.png) | ![Recording Pill](docs/widget-recording.png) |

## What it does

- **Global dictation** — tap `Ctrl+Alt` (configurable; *Tap to toggle* or *Hold to talk*) from any Windows app to record, transcribe locally, and fast-paste via `Ctrl+V`.
- **Native Win32 floating pill** — zero-flicker `UpdateLayeredWindow` pill with SDF anti-aliasing, live audio-reactive waveform, drag-to-close target, and **0 Hz idle CPU**. Uses `WS_EX_NOACTIVATE`, so clicking it **never steals focus** from your active editor.
- **4-tab Graphite studio** (*Dark* / *Light* themes): **Studio** (live captions & stats), **History** (search, expand, copy, delete, export `.txt`), **Dictionary** (live hot-reloading spelling fixes), and **Settings** (mic picker + live test, hotkeys, paste modes, sound cues, model switcher).
- **Local engines** — defaults to **Parakeet** (`.gguf` via `transcribe.cpp`, streaming live captions + Silero VAD silence gate); also supports **Whisper** (`.bin` via `whisper.cpp`).
- **Optional web UI** — `wispr-local serve` starts a local-only page at `http://127.0.0.1:7878` with `/health`, `/devices`, `/transcribe`, and `/paste`.

## Why Rust (vs. Electron)

Measured on Windows (i5-1235U, CPU backend, 150% DPI):

| Metric | Wispr Local (Rust + Win32) | Typical Electron app (excl. model) |
|---|---|---|
| App binary (`exe` + 3 DLLs) | **38.26 MB** | ~150–300 MB |
| Runtime total (incl. 698.7 MB models) | **736.94 MB** | ~850–1,000+ MB |
| Idle CPU | **~1.0%** of 1 core (pill: **0 Hz**) | ~1–5% across helper processes |
| Private RAM / Working Set | **441.5 MB / 864.1 MB** | Higher (+ Chromium overhead) |
| Live mic finalize speed (Parakeet) | **~1.2 s** after stop | — |
| Silence gate (Silero VAD, 3 s quiet) | **~65 ms** (zero hallucinations) | — |

Most RAM is the **600M-parameter Parakeet model** kept warm in memory for instant dictation, not the UI. Quit from the tray or drag the pill onto the close target to free it anytime.

## Quick start

Windows 10/11 (64-bit), no admin rights required.

```powershell
# 1. Install build prerequisites (once)
winget install Git.Git Rustlang.Rustup Kitware.CMake `
  BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe
rustup toolchain install stable-x86_64-pc-windows-gnu
rustup default stable-x86_64-pc-windows-gnu
py -m pip install libclang

# 2. Clone and download models into models\
git clone https://github.com/abdtriedcoding/wispr-local.git
cd wispr-local
# Download into models\:
# - parakeet-unified-en-0.6b-Q8_0.gguf (~731 MB)
#   https://huggingface.co/handy-computer/parakeet-unified-en-0.6b-gguf/resolve/main/parakeet-unified-en-0.6b-Q8_0.gguf
# - silero-vad-v6.2-F32.gguf (~1 MB)
#   https://huggingface.co/handy-computer/silero-vad-v6.2-F32.gguf/resolve/main/silero-vad-v6.2-F32.gguf

# 3. Build, install shortcuts, and run
. .\env.ps1
cd app; cargo build --release; cd ..
.\install.ps1
```

> **Optional cleanup:** After building, deleting `app\target\debug\` and `app\target\release\build\` reclaims **~4.6 GB** of build cache while keeping `wispr-local.exe` and its DLLs (**0.79 GB** total repo size).

### CLI commands

```powershell
wispr-local [desktop] [--model <path>]      # Desktop app + floating pill (default)
wispr-local serve [--port 7878] [--no-hotkey]
wispr-local transcribe <file.wav> [--paste]
wispr-local mic-test [--seconds 3]
wispr-local devices
```

## Architecture

```
cpal mic (lock-free AudioPipe) ─► incremental 16 kHz resample ─► Silero VAD ─► Parakeet / Whisper
                                                                                      ▼
                                                   history.json + dictionary + Ctrl+V paste
```

| Path | Role |
|---|---|
| `app/src/desktop/widget_win.rs` | Native Win32 `UpdateLayeredWindow` pill & drag-to-close target |
| `app/src/desktop/{mod,ui,theme}.rs` | App state, tray icon, 4-tab dashboard, Dark/Light palettes |
| `app/src/{asr,audio,hotkey,inject}.rs` | Engines + VAD, streaming audio, hotkeys, fast paste |
| `app/src/{config,history,dictionary}.rs` | Atomic persistence in `%APPDATA%\wispr-local\` |
| `app/src/web.rs`, `app/src/web/index.html` | Optional local web server & UI |

## Privacy

100% offline after the one-time model download. No accounts, no telemetry, no cloud calls. Your transcripts (last 200), settings, and personal dictionary stay locally in `%APPDATA%\wispr-local\`.

## Credits & License

v2 redesigned and rebuilt from scratch with **Gemini Helium**.  
MIT — see [LICENSE](LICENSE).
