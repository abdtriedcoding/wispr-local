# Wispr Local

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Platform: Windows](https://img.shields.io/badge/platform-Windows-0078D6.svg)](#requirements)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-DEA584.svg)](https://www.rust-lang.org/)
[![Runs offline](https://img.shields.io/badge/runs-100%25%20offline-2E7D32.svg)](#the-desktop-app)

A private, offline, subscription-free dictation app for Windows, inspired by Wispr Flow.
Speech is transcribed locally with Whisper (via whisper.cpp). Nothing leaves the machine.

## Overview

[![Wispr Local — app overview](docs/overview-poster.jpg)](docs/overview.mp4)

A short walkthrough: dictating with the floating widget straight into another app. Click the poster to play the video (or [download it](docs/overview.mp4)).

| Floating widget | Recording |
|---|---|
| ![Widget](docs/widget.png) | ![Recording](docs/widget-recording.png) |

Tap `Ctrl+Alt` anywhere to dictate, or click the floating mic. The text is typed into
whatever window you were in, and kept in your local history.

## Quick start

You need Windows 10/11 (64-bit), a microphone, and the build tools below.
Everything installs per-user — **no admin rights required**.

### 1. Install the prerequisites (once)

In PowerShell:

```powershell
winget install Git.Git
winget install Rustlang.Rustup
winget install BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe
winget install Kitware.CMake
```

Then select the GNU Rust toolchain (this project builds with the GNU/MinGW
target, not MSVC) and install libclang for bindgen:

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu
rustup default stable-x86_64-pc-windows-gnu
py -m pip install libclang
```

(`py` is the Windows Python launcher; if you installed Python from python.org
or WinGet, `pip install libclang` works too. You need Python 3.10+ for this step only.)

### 2. Clone and download the model

```powershell
git clone https://github.com/abdtriedcoding/wispr-local.git
cd wispr-local
```

The Whisper model (~148 MB) is not in the repo. Download
[`ggml-base.en.bin`](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin)
and put it in `models\` at the repo root, so the full path is
`wispr-local\models\ggml-base.en.bin`. This is the only download the app ever
needs — after this it runs fully offline. (It is English-only;
`--model <path>` / `WISPR_MODEL` can point at any other `ggml-*.bin` later.)

### 3. Build (same PowerShell window)

`env.ps1` locates your Rust/MinGW/CMake/libclang installs and puts them on
`PATH` for the current window — cargo needs it, so source it first, in the
same window you build in:

```powershell
. .\env.ps1
cd app; cargo build --release; cd ..
```

The **first build takes several minutes** — it compiles whisper.cpp's C++
code. The result is `app\target\release\wispr-local.exe`.

### 4. Install and launch

```powershell
.\install.ps1
```

This copies the MinGW runtime DLLs next to the exe (so it runs standalone),
creates a **Wispr Local** desktop + Start Menu shortcut (Windows search finds
it too), and registers it under App Paths. Launch it from the shortcut — or
use `.\run.ps1` to build-if-missing and run straight away.

## Requirements

- **Runtime:** Windows 10/11 64-bit, a microphone. Internet only for the
  one-time model download and the build-time prerequisites.
- **Building:** Git, Rustup with the `stable-x86_64-pc-windows-gnu`
  toolchain, MinGW-w64 (WinLibs build), CMake, and libclang (for bindgen) —
  see step 1 above. No admin rights needed.

## The desktop app

Launch `Wispr Local` from the desktop shortcut (or `run.ps1`). It is a native Rust
application built with `eframe`/`egui`:

- **Tray icon** - left click opens the dashboard; the menu has *Open dashboard*,
  *Toggle dictation* and *Quit Wispr Local*.
- **Dashboard** - live status, the push-to-talk keys, an animated waveform, recent
  transcripts with copy buttons, an *Insert at cursor* toggle, and drag & drop
  for WAV files. Errors (e.g. a failed recording) appear as a banner under the
  header.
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
  tap it again. The transcript is typed straight into the window you were
  dictating into (unless *Insert at cursor* is off), so you can keep going or
  press Enter. It is also left in the clipboard as a fallback.
- Closing the dashboard hides it to the tray; the app keeps running. Launching
  it again just reopens the dashboard (single instance).
- **Your data stays on your machine:** recent transcripts (last 50) live in
  `%APPDATA%\wispr-local\history.json`; the widget position in `config.json`
  in the same folder. Nothing is uploaded, ever.

## CLI modes

```
wispr-local [desktop] [--model <path>]            # desktop app (default)
wispr-local serve [--port <port>] [--model <path>] [--no-hotkey]
                                                  # local web UI at 127.0.0.1:7878
wispr-local transcribe <file.wav> [--paste] [--model <path>]
wispr-local mic-test [--seconds <n>] [--out <file.wav>]
wispr-local paste <text>
wispr-local devices
wispr-local --help
```

Set `WISPR_MODEL` to change the default model path. Without it, the app looks
for `models\ggml-base.en.bin` relative to the current directory, then next to
the exe (`models\` under the repo root when launched via the shortcut).

Transcription language follows the model: `.en.` models are pinned to
English, multilingual models (e.g. `ggml-base.bin`) auto-detect the language.
`WISPR_LANG` overrides this (`WISPR_LANG=auto` forces detection).

**Personal dictionary** — create `%APPDATA%\wispr-local\dictionary.json` to
fix spellings Whisper gets wrong (names, products). Both shapes work,
matching is case-insensitive and whole-word, and your spelling wins:

```json
{ "wisper": "Wispr", "open code": "OpenCode" }
```

(or `[{"from": "wisper", "to": "Wispr"}]`). `WISPR_DICTIONARY` points at a
different file. A missing or malformed file just means "no dictionary".

### Web UI

`wispr-local serve` runs a local-only web UI at `http://127.0.0.1:7878`:
record from the browser or drop a WAV file, get the transcript, copy it.
Useful JSON endpoints: `GET /health`, `GET /devices`, `POST /transcribe`
(raw WAV body), `POST /paste` (raw text body → clipboard).
`--no-hotkey` serves without the global `Ctrl+Alt` listener; `--port`
changes the port if 7878 is taken.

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
| `app/src/desktop/mod.rs` | Desktop app: tray, hotkey worker, widget viewport, history & config |
| `app/src/desktop/ui.rs` | Dashboard and floating widget rendering, theme |
| `app/src/web.rs` | Optional local HTTP server and JSON API |
| `app/src/web/index.html` | Optional web UI |

`app/vendor/whisper-rs-sys` is a locally patched copy of the crate to support the
MinGW toolchain (MSVC-only flags and library naming).

## Troubleshooting

- **`cargo` is not recognized / the build fails immediately.**
  You didn't source `env.ps1` in this window, or Rust isn't installed.
  Run `. .\env.ps1` first (same PowerShell window as the build), then retry.
  `env.ps1` prints a yellow warning naming anything it cannot find.
- **bindgen / libclang errors during build.**
  Install it with `py -m pip install libclang`, or point
  `$env:LIBCLANG_PATH` at the folder containing `libclang.dll`
  (usually `%APPDATA%\Python\PythonXX\site-packages\clang\native`) before
  sourcing `env.ps1`.
- **The exe exits instantly / `0xC0000135` (STATUS_DLL_NOT_FOUND).**
  The MinGW runtime DLLs are missing next to the exe. Run `.\install.ps1`
  (it copies them), or copy `libgcc_s_seh-1.dll`, `libstdc++-6.dll` and
  `libwinpthread-1.dll` from your MinGW `bin` folder into
  `app\target\release\`, or launch via `.\run.ps1`.
- **"failed to load model" on start.**
  The model file is missing or misnamed. It must be exactly
  `models\ggml-base.en.bin` at the repo root (148 MB) — or pass
  `--model <path>` / set `WISPR_MODEL`.
- **No microphone / recording does nothing.**
  Check Windows Settings → Privacy & security → Microphone access for
  desktop apps, and run `wispr-local devices` to see what Windows reports.
  Failures are shown in the dashboard's error banner.
- **`Ctrl+Alt` doesn't start dictation.**
  It must be a clean tap: press `Ctrl`+`Alt` together and release, twice
  (start/stop). Some apps grab that chord first. Note layouts where the
  `AltGr` key sends `Ctrl+Alt` can trigger it unexpectedly — use the widget.
- **Port 7878 already in use (web UI).** Run
  `wispr-local serve --port 7879` (and open that port in the browser).
- **Launching again seems to do nothing.** The app is single-instance and
  keeps running in the tray with its floating widget — a second launch just
  reopens the dashboard. Quit from the tray menu, or drag the widget onto
  the *Drop to close* target.
- **First build is slow.** Normal: whisper.cpp's C++ code compiles from
  scratch (several minutes). Later builds are incremental.
- **SmartScreen / antivirus warnings.** The binary is unsigned (built
  locally), and the app by design uses a global hotkey + synthetic `Ctrl+V`
  to type where you dictate — some AVs flag that pattern. Building from
  source and allowing the local binary is the intended path.

## Privacy

Fully offline after the one-time model download: no telemetry, no accounts,
no network calls. Audio is transcribed on-device; transcripts are stored
only in `%APPDATA%\wispr-local\history.json` (last 50, deletable any time
from the dashboard's *Clear all*).

## Performance

- Model: `ggml-base.en` (~148 MB), loaded once at startup.
- Release build: ~4x real-time transcription on the author's CPU
  (7.9 s of speech in ~1.9 s).
- Threads capped at 4.
- Desktop app working set: ~285 MB including the model.

## License

MIT - see [LICENSE](LICENSE).
