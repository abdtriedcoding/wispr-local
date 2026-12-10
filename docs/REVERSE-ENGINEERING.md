# Wispr Flow → Wispr Local — reverse-engineering tracker

**PID (persistent investigation):** `wf-1757`
**Original:** Wispr Flow 1.6.1757 (Electron/Squirrel), `%LOCALAPPDATA%\WisprFlow\app-1.6.1757`
**Artifact:** `resources\app.asar` SHA-256 `050d446d6a45f2ca9491a4ecfd04d11ffc6d0013d03662fe6a7bcd4485632c6e`
**Local alternative:** `Projects\wispr-local` (Rust/egui + whisper.cpp), binary `app\target\release\wispr-local.exe`
**Rule:** one module at a time — RE the original, map it, build/test the local counterpart, fix bugs found, then move on. Status is updated in this file as each module is verified.

## RE evidence

| # | Evidence | Result |
|---|---|---|
| E1 | REA `inspect_artifact` on `app.asar` (`record-and-continue`) | 1,270 nodes / 1,343 occurrences; 3 integrity contradictions = Authenticode signed after packing (`node_sqlite3.node`, `crypt32-*.node`) — observed bytes retained as untrusted |
| E2 | REA `analyze_javascript_application` (summary) on main/preload/overlay/status/hub/opus/worklet | Partial: 1,159 modules, 7,954 findings; worker heap exhausted on 11 MB minified main + 7.2 MB hub bundles, so semantic IPC graph is a **known unknown**, not proof of absence |
| E3 | REA IPC fact-groups on E2 parent | Only literal channels are the `@zubridge/electron` plumbing (`zubridge:get-state`, `zubridge:dispatch`, `zubridge:register-thunk`, …) — real app actions are named thunks, registered dynamically |
| E4 | String-level trace of extracted bundles (inert, never executed) | Window titles `Flow Hub`, `Flow Status Indicator`, `Flow Context Menu`, `Scratchpad`, `Meeting Recorder`, `Voiceprint Inspector`, `Meeting AX Inspector`; cloud ASR strings (`Baseten … fallback`, OpenAI fallback), `/llm/polish_text`, `/api/v1/dictionary/*`, `/api/v1/meetings/transcribe`; domains `api.wisprflow.ai`, `auth-api.wisprflow.com`, Supabase project host, Sentry/PostHog — all subscription/cloud |
| E5 | `package.json` of original | `wispr-flow` 1.6.1757, deps incl. `@zubridge/electron`, `sqlite3`+`sequelize`+`umzug`, `onnxruntime-node`, `@grpc/grpc-js`, `@supabase/supabase-js`, `@workos-inc/node`, `@sentry/electron`, `posthog-node` |
| E6 | Original data dir (`%APPDATA%\Wispr Flow\flow.sqlite`, `config.json`, `session.json`, migrations dir) | SQLite history/dictionary/notes/meetings/todos/polish tables (~200 migrations); prefs incl. `subscription{status,plan,credits,…}`, `shortcuts`, `pushToTalk`, dictionary/snippets toggles — keys observed, values not copied into this repo |
| E7 | Native/bundled resources | `app.asar.unpacked\node_modules\onnxruntime-node`, `fasttext\lid.176.ftz` (language ID), `resources\Release\Wispr Flow Helper.exe` (accessibility/paste helper), `ax-inspect*.mjs` (accessibility-tree capture), tray/sound/lottie assets |

## Module map — original → local, with verification

Status: ✅ verified working · 🔧 bug found/fixed this pass · ⏭️ intentionally not cloned (cloud) · ❓ unknown (REA limit E2)

| ID | Original module (evidence) | Local counterpart | Status |
|---|---|---|---|
| WF-01 | Electron main process, Squirrel auto-update, single-instance (`main/index.js` 11.2 MB, `Update.exe`) | Native Rust binary, named-mutex single instance, no updater/telemetry | ✅ |
| WF-02 | Hub dashboard window (7.2 MB renderer) + status/overlay windows, zubridge state sync | egui dashboard + floating widget viewport, tray menu (`desktop/ui.rs`, `desktop/mod.rs`) | ✅ |
| WF-03 | Recorder: `AudioWorklet` 640-sample chunks → Opus encoder workers → streamed upload | cpal mic capture → resample 16 kHz mono (`audio.rs`); no Opus/streaming needed offline | ✅ |
| WF-04 | Cloud ASR (Baseten/OpenAI fallback, gRPC to `api*.wisprflow.ai`), fastText LID for language | whisper.cpp `ggml-base.en.bin` loaded once (`asr.rs`); **gap:** English-only model, see WF-11 | ✅ core |
| WF-05 | LLM polish/formatting (`/llm/polish_text`, auto-polish, diff viewer) | Rule cleanup only: non-speech marker removal (`asr.rs::clean_transcript`) | ⏭️ offline by design |
| WF-06 | Paste into focused app via accessibility helper (`Wispr Flow Helper.exe`, AX tree context for formatting) | Clipboard + synthetic Ctrl+V via enigo, focus-restore guard (`inject.rs`) | ✅ |
| WF-07 | Push-to-talk hotkey (global shortcuts, `pushToTalk`, onboarding hold-hotkey modal) | Clean `Ctrl+Alt` tap detector (`hotkey.rs`), tray *Toggle dictation* | ✅ |
| WF-08 | History: SQLite `History` table w/ stats, archive, feedback | `history.json` last 50 in `%APPDATA%\wispr-local`, copy/clear-all in dashboard | ✅ |
| WF-09 | Dictionary (personal/team sync, find-and-replace regex) + Snippets | Local personal dictionary at the ASR boundary (`%APPDATA%\wispr-local\dictionary.json`); team sync/snippets not cloned | ✅ core |
| WF-10 | Meetings/notetaker/calendar/todos/notes (whole 2026 migration train) | Not cloned — out of scope for a dictation replacement | ⏭️ |
| WF-11 | Multilingual ASR + language ID (`lid.176.ftz`, `selectedLanguages`) | Language follows the model file (`.en.` pinned, multilingual auto-detects, `WISPR_LANG` overrides); no separate LID model | ✅ core |
| WF-12 | Accounts/subscription (Supabase/WorkOS/Stripe, weekly word limits) | None. No account, no paywall, no network | ⏭️ intentional |
| WF-13 | Telemetry/crash/ads (Sentry, PostHog, feature flags) | None (`env_logger` only, local) | ⏭️ intentional |
| WF-14 | Tray icon, sounds, onboarding/tours, achievements | Tray icon + menu; widget pulse/spin/check states; no sounds/tours | ✅ core |

## Verification log (this pass)

Run in order; each row is updated only from executed output.

| Module | Test | Result |
|---|---|---|
| WF-04 ASR | `wispr-local transcribe test.wav` (via `Start-Process -Wait`, see fix log) | ✅ exit 0, exact transcript “Hello, this is a test of the local dictation app. It should transcribe my voice without any internet connection.” (7.9 s audio, ~5 s) |
| WF-03 audio | `wispr-local devices`, `mic-test --seconds 1` | ✅ 1 device listed; 1.0 s capture written, peak 0.031 |
| WF-06/07 inject+hotkey | `wispr-local --help`; `CleanChord` logic reviewed, no live tap automated (needs a human at the keyboard) | ✅ help/devices work; live `Ctrl+Alt` tap verified only by prior manual runs in `desktop-release.log` |
| WF-01/02/08 desktop | release build (cargo, 9 unit tests green) + `install.ps1` + launch + `PrintWindow` capture | ✅ dashboard “Ready to listen”, Recent history loaded (40 items), floating widget visible; single-instance process running from the new binary |
| WF-02/03/04 web UI | `serve --no-hotkey --port 7879` + Playwright (`scripts/pw-web-check.mjs`): page load, `/health`, `/devices`, WAV upload → transcript, console errors | ✅ PASS — exact transcript in 4.9 s, zero console errors; screenshots `shots-verify-wf/web-ui-*.png` |
| WF-11 language-by-model | unit tests + release rebuild | ✅ `.en.` models pinned to en, multilingual models auto-detect, `WISPR_LANG`/`auto` override |
| WF-09 dictionary | unit tests + E2E `transcribe` with a fixture dictionary | ✅ `dictation` → `DICTIONARY` in transcript; whole-phrase/case-insensitive rules unit-tested |

## Fix log

- **WF-11 (was hardcoded `en`):** `asr.rs::language_for_model` — `.en.` models pin
  `en`, multilingual models pass `None` (Whisper auto-detect), `WISPR_LANG`
  overrides. Before: a multilingual `ggml-*.bin` swapped in via `--model`
  would still have been forced to English.
- **WF-09 (dictionary missing):** `asr.rs::apply_dictionary` + `load_dictionary`
  (`dictionary.json` object or array shape, BOM-tolerant, malformed file = no
  dictionary, never an error). Applied once in `Transcriber::transcribe`, so
  desktop, web, CLI and hotkey all get it. Unit tests caught a prefix-duplication
  bug on rejected (non-whole-word) matches — fixed before release (`my_wisper`
  must stay `my_wisper`).
- **CLI under a GUI-subsystem binary:** `& wispr-local.exe transcribe …` in
  PowerShell returns immediately (PowerShell only waits for console-subsystem
  processes) and piped output can be lost when the pipe closes. Not a dictation
  bug; scripts/CI should use `Start-Process -Wait -RedirectStandardOutput …`
  (as done for verification above). The desktop shortcut path is unaffected.
- **Playwright false alarm (test bug, not app bug):** first web-check waited on
  the textarea's `innerText`; transcripts land in its `value`. Fixed the script;
  re-run passed with screenshots (`enable` flow = choose file → Transcribe).
- **Window capture:** `CopyFromScreen` photographed the occluding terminal;
  added `scripts/capture-printwindow.ps1` (`PrintWindow`, PW_RENDERFULLCONTENT)
  which captures egui windows regardless of overlap.

## Known unknowns / limits

- REA semantic analysis of the two largest minified bundles hit its 1,024 MiB worker heap (E2); thunk-level IPC names beyond zubridge plumbing are therefore traced at string level (E4), not as a proven call graph.
- Static analysis never executed the original app; runtime behaviour claims above come from shipped strings/migrations/config keys, marked derived, not observed.
- Cloud ASR quality (their models + polish LLM) cannot be reproduced offline; the local substitute is whisper.cpp base.en, ~4× realtime on this machine.
