# Wispr Local

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Platform: Windows](https://img.shields.io/badge/platform-Windows-0078D6.svg)](#requirements)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-DEA584.svg)](https://www.rust-lang.org/)
[![Runs offline](https://img.shields.io/badge/runs-100%25%20offline-2E7D32.svg)](#the-desktop-app)

A private, offline, subscription-free dictation app for Windows, inspired by Wispr Flow.
Speech is transcribed locally — Parakeet via transcribe.cpp by default (live
streaming captions, as in T3 Code), with whisper.cpp models also supported.
Nothing leaves the machine.

> **v2 Redesign:** Completely rebuilt and redesigned from scratch with **Gemini Helium** — replacing the old OpenGL floating widget with a zero-flicker native Win32 layered pill (`WS_EX_NOACTIVATE`), introducing a Graphite Dark/Light desktop studio with History search, live-reloading Dictionary, microphone picker, configurable hotkeys, and eliminating the O(N²) audio cloning and cancelled-take bugs.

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

No model is in the repo — download one into `models\` at the repo root.
After this one-time download the app runs fully offline.

**Recommended: Parakeet via transcribe.cpp** (the same engine T3 Code uses
for its mic dictation — streaming live captions, ~15× faster than the
Whisper path on this machine's CPU, and no autoregressive decoder to
hallucinate text over silence):

- [`parakeet-unified-en-0.6b-Q8_0.gguf`](https://huggingface.co/handy-computer/parakeet-unified-en-0.6b-gguf/resolve/main/parakeet-unified-en-0.6b-Q8_0.gguf)
  (~731 MB; weights under the NVIDIA Open Model License, engine MIT)
- [`silero-vad-v6.2-F32.gguf`](https://huggingface.co/handy-computer/silero-vad-v6.2-gguf/resolve/main/silero-vad-v6.2-F32.gguf)
  (~1 MB; silence gate so noise/silence never becomes text)

**Alternative: Whisper** — [`ggml-small.en.bin`](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.en.bin)
(~465 MB, English-only). The engine is chosen by extension: `.gguf` →
transcribe.cpp/Parakeet, `.bin` → whisper.cpp. `--model <path>` /
`WISPR_MODEL` can point at any other model later (multilingual GGUFs such as
`nemotron-labs-unified-asr-0.6b` also work on the transcribe.cpp path).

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
application built with `eframe`/`egui` plus a dedicated native Win32 floating pill:

- **Tray icon** — state-reactive icon (cobalt at idle, coral while recording,
  amber while finalizing). Left click opens the dashboard; the menu has
  *Open dashboard*, *Start / stop dictation*, *Show/Hide floating pill*, and
  *Quit Wispr Local*.
- **Dashboard (4 tabs, Graphite Dark & Light themes)**:
  - **Studio** — active hotkey keycaps, sculpted resting & live audio-reactive
    waveform, real-time streaming captions while speaking, quick *Auto-paste* and
    *Pill* toggles, today's stats (*dictations*, *words*, *avg speed*), expandable
    recent transcripts, and drag-and-drop WAV transcription.
  - **History** — live search, date grouping (*Today* / *Yesterday* / *Earlier*),
    full wrapped text with *Show full text* expansion, per-item copy feedback and
    delete, *Export .txt*, and two-step *Clear all* confirmation.
  - **Dictionary** — visual rule manager (`Heard → Spell as`) with instant preview
    tester; changes hot-reload into the active model without restarting.
  - **Settings** — microphone device picker + live *Test mic* level bar,
    configurable global shortcut (`Ctrl+Alt`, `Ctrl+Shift+Space`, `Ctrl+Space`,
    `Right Alt`, `F9`, `F8`), *Tap to toggle* or *Hold to talk* mode, fast `Ctrl+V`
    paste vs. character typing, clipboard restore, subtle synthesized sound cues,
    floating pill controls & position reset, background model switcher, and
    Dark/Light theme toggle.
- **Native Win32 floating pill** — a fixed-size, always-on-top
  `UpdateLayeredWindow` pill with SDF anti-aliased rendering (no OpenGL, no
  window resizing, no flickering, no black corners, **0 Hz / 0% CPU at idle**):
  - Uses `WS_EX_NOACTIVATE` + `MA_NOACTIVATE`, so clicking the pill **never steals
    focus** from the app you are typing into — dictations insert directly at your
    cursor. Everything outside the pill hitbox is click-through (`HTTRANSPARENT`).
  - Smoothly morphs inside its fixed canvas: compact idle capsule → hover mic
    pill → live `[✕ | audio-reactive waveform | ✓]` recording bar → amber
    processing spinner → emerald checkmark / coral error flash.
  - Right-click opens a quick menu (*Start/Stop*, *Open dashboard*, *Reset pill
    position*, *Hide floating pill*, *Quit*). Dragging it reveals a translucent
    *Drop to close* target at the bottom-center of the screen.
- **Global dictation** — tap `Ctrl+Alt` (or your chosen shortcut) anywhere in
  Windows to start, speak, then tap again (or use *Hold to talk*). Fast `Ctrl+V`
  paste inserts even long paragraphs instantaneously; text is also kept in the
  clipboard unless *Restore previous clipboard* is enabled.
- Closing the dashboard hides it cleanly to the tray. Launching the app again
  wakes the existing instance via a named Windows event (`Local\wispr-local-show`).
- **Your data stays on your machine:** transcripts (last 200), settings, and
  dictionary rules live in `%APPDATA%\wispr-local\` (`history.json`,
  `config.json`, `dictionary.json`), saved atomically. Nothing is uploaded, ever.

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
for `models\parakeet-unified-en-0.6b-Q8_0.gguf` first, then
`models\ggml-small.en.bin` — relative to the current directory, then next to
the exe (`models\` under the repo root when launched via the shortcut).
`WISPR_VAD` overrides the Silero VAD path (default: `silero-vad-v6.2-F32.gguf`
next to the ASR model; missing VAD just disables the silence gate).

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
cpal mic capture ──► resample 16 kHz ──► Silero VAD gate ──► ASR engine
                                              │                 │
browser/WAV upload ───────────────────────────┘                 │
        (engine by model extension: .gguf = Parakeet via transcribe.cpp,
         live streaming captions; .bin = Whisper via whisper-rs, batch)
                                              ▼
                          transcript ──► arboard clipboard + enigo Ctrl+V
```

| File | Responsibility |
|---|---|
| `app/src/main.rs` | CLI, model resolution, single-instance mutex + named show-event, entry points |
| `app/src/config.rs` | Atomic `AppConfig` persistence (hotkey, audio, paste, theme, pill position) |
| `app/src/history.rs` | Atomic transcript history (up to 200 items), stats, date grouping, export |
| `app/src/dictionary.rs` | Personal dictionary loader/saver and longest-phrase Unicode replacer |
| `app/src/asr.rs` | Parakeet (`transcribe-cpp`) & Whisper (`whisper-rs`), Silero VAD, live streaming, model discovery |
| `app/src/audio.rs` | Lock-free RMS `AudioPipe`, `IncrementalResampler` (O(delta)), WAV I/O, synthesized sound cues |
| `app/src/hotkey.rs` | Configurable global hotkey detector (*Tap to toggle* & *Hold to talk*) |
| `app/src/inject.rs` | Fast `Ctrl+V` paste (with optional clipboard restore) and Unicode typing fallback |
| `app/src/desktop/mod.rs` | Desktop controller, state-reactive tray icons, take generation guards, model hot-swap |
| `app/src/desktop/theme.rs` | Graphite Dark / Light palettes, typography, vector icons, UI primitives |
| `app/src/desktop/ui.rs` | Redesigned dashboard (*Studio*, *History*, *Dictionary*, *Settings*) |
| `app/src/desktop/widget_win.rs` | Native Win32 `UpdateLayeredWindow` pill, SDF renderer, drag-to-close target |
| `app/src/web.rs` | Optional local HTTP server and JSON API (`/health`, `/devices`, `/transcribe`, `/paste`) |
| `app/src/web/index.html` | Matching Graphite web UI |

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
  The model file is missing or misnamed. Use
  `models\parakeet-unified-en-0.6b-Q8_0.gguf` (~731 MB, recommended) or
  `models\ggml-small.en.bin` (~465 MB) at the repo root — or pass
  `--model <path>` / set `WISPR_MODEL`. The engine follows the extension.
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

## Performance, Footprint & Why Rust (vs. Electron)

Measured on the author's Windows machine (i5-1235U, Iris Xe iGPU, CPU backend, 150% DPI):

### Disk Storage (measured after build cleanup)

| Component | Size | Needed at runtime? |
|---|---|---|
| `wispr-local.exe` (release) | **34.82 MB** | Yes |
| MinGW runtime DLLs (3 files) | **3.43 MB** | Yes |
| **Total app binary** | **38.26 MB** | **Yes** |
| `models/` (`parakeet-unified-en-0.6b-Q8_0.gguf` + `silero-vad-v6.2-F32.gguf`) | **698.66 MB** | Yes (offline AI model) |
| `%APPDATA%\wispr-local\` (config + 50 transcripts) | **0.02 MB** | Yes |
| **Runtime-only total** | **736.94 MB** | **Yes** |
| Source, vendor, docs, `.git` | **72.80 MB** | No |
| **Total repo folder (cleaned)** | **809.72 MB (0.79 GB)** | — |

> **Tip to save ~4.6 GB after building:** Cargo's build cache (`app\target\debug\` and `app\target\release\build\`) grows to **~4.6 GB** while compiling C++ dependencies (`whisper.cpp` + `transcribe.cpp`). It is unused at runtime — deleting `app\target\debug\` and `app\target\release\build\` (while keeping `wispr-local.exe` and the 3 MinGW DLLs) drops the repo folder from **~5.33 GB → ~0.79 GB**.

### Rust vs. Electron

| Aspect | Wispr Local (Rust + Win32) | Typical Electron app (without model) |
|---|---|---|
| App binary size (excl. AI model) | **38.26 MB** | ~150–300 MB (bundled Chromium + Node) |
| UI idle CPU | **~1.0% of 1 core** (hotkey watcher; floating pill sleeps at **0 Hz**) | Often 1–5% across renderer/GPU/helper processes |
| Floating overlay tech | Native Win32 `UpdateLayeredWindow` (`WS_EX_NOACTIVATE`, zero OpenGL, zero focus steal) | Separate Chromium renderer window |
| Runtime dependencies | Self-contained `.exe` + 3 MinGW DLLs | Chromium + Node runtime |

### Memory (RAM) — Live Idle Measurement

| Metric | Measured (`parakeet-unified-en-0.6b-Q8_0.gguf`) |
|---|---|
| **Working Set** (includes memory-mapped model pages) | **864.1 MB** |
| **Private Memory** (actual committed RAM) | **441.5 MB** |
| **Threads** | **13** |

Most of the RAM comes from the **600M-parameter Parakeet neural speech model** (697.4 MiB memory-mapped `CPU_Mapped` + 48 `F16` conv weights promoted to `F32` on CPU + decode scratch buffers), not the Rust UI itself. Quit from the tray or drag the pill onto the close target anytime you want all of that RAM back, or switch to a smaller Whisper `.bin` model in *Settings* if you prioritize lower memory over streaming speed.

### Transcription Speed

- **Parakeet Q8_0 (transcribe.cpp, CPU)**:
  - Live end-to-end physical mic streaming (`4.35–4.41 s` utterances): final text pasted in **1.19–1.20 s** after stop.
  - Batch transcription (`7.9 s` `test.wav`): **~0.81–2.05 s** (`82 ms` RNN-T decode; warm vs. cold run).
  - Silero VAD silence gate (`3.0 s` silence): short-circuits to empty in **~65 ms** (zero hallucinations).
- **Whisper `ggml-small.en` (whisper.cpp, beam search)**: **5.71 s** batch after you stop (~1.4× real time); Silero VAD also gates silence/noise clips before ASR runs.
- Optional speed-up: installing the Vulkan SDK and enabling transcribe-cpp's `vulkan` feature roughly halves Parakeet batch time on integrated GPUs (~0.39 s measured via T3 Code's build on the same clip). It is off by default because the SDK is a heavyweight extra prerequisite.

## Credits

The v2 rebuild and redesign (native Win32 floating pill, Graphite studio dashboard, streaming audio pipeline, configurable hotkeys, hot-reloading dictionary, and web UI) were redesigned and built from scratch with **Gemini Helium**.

## License

MIT - see [LICENSE](LICENSE).
