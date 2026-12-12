// The desktop app must never spawn a console window when it is opened from a
// shortcut. CLI modes still print by attaching to the terminal that launched
// them (see `attach_parent_console`).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod asr;
mod audio;
mod desktop;
mod hotkey;
mod inject;
mod web;

use std::{path::{Path, PathBuf}, sync::Arc};

use anyhow::{bail, Context, Result};

/// Preferred default: Parakeet GGUF via transcribe.cpp (streaming, ~15x
/// faster than the Whisper path on CPU — see README "Performance").
const DEFAULT_MODEL_GGUF: &str = "models/parakeet-unified-en-0.6b-Q8_0.gguf";
/// Fallback default: whisper.cpp model (any `ggml-*.bin` works via --model).
const DEFAULT_MODEL: &str = "models/ggml-small.en.bin";
const DEFAULT_PORT: u16 = 7878;

fn main() -> Result<()> {
    attach_parent_console();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    whisper_rs::install_logging_hooks();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("desktop");

    match command {
        "desktop" => desktop_main(args.get(1..).unwrap_or(&[])),
        "serve" => serve(&args[1..]),
        "transcribe" => transcribe_cmd(&args[1..]),
        "mic-test" => mic_test(&args[1..]),
        "paste" => {
            let text = args[1..].join(" ");
            if text.trim().is_empty() {
                bail!("usage: wispr-local paste <text>");
            }
            inject::paste_text(&text)?;
            println!("pasted into the active window");
            Ok(())
        }
        "devices" => {
            let devices = audio::input_device_names();
            if devices.is_empty() {
                println!("No input devices found.");
            }
            for (i, name) in devices.iter().enumerate() {
                println!("{i}: {name}");
            }
            Ok(())
        }
        "help" | "--help" | "-h" => {
            print_help();
            Ok(())
        }
        other if other.starts_with('-') => desktop_main(&args),
        other => bail!("unknown command '{other}'. Run with --help for usage."),
    }
}

/// The app is built as a GUI binary, so opening it from a shortcut never shows
/// a console window. When it is started from a terminal instead, attach to
/// that terminal so CLI output stays visible.
#[cfg(windows)]
fn attach_parent_console() {
    use windows::{
        core::w,
        Win32::{
            Storage::FileSystem::{
                CreateFileW, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_READ,
                FILE_SHARE_WRITE, OPEN_EXISTING,
            },
            System::Console::{
                AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS,
                STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
            },
        },
    };

    unsafe {
        // Pipes and redirected files are already valid handles - leave those
        // alone. Only a detached launch (from a shortcut) has none.
        if let Ok(stdout) = GetStdHandle(STD_OUTPUT_HANDLE) {
            if !stdout.is_invalid() && !stdout.0.is_null() {
                return;
            }
        }
        if AttachConsole(ATTACH_PARENT_PROCESS).is_err() {
            return;
        }
        // Attaching does not refresh the process' std handles.
        for (id, name, access) in [
            (STD_OUTPUT_HANDLE, w!("CONOUT$"), FILE_GENERIC_WRITE.0),
            (STD_ERROR_HANDLE, w!("CONOUT$"), FILE_GENERIC_WRITE.0),
            (STD_INPUT_HANDLE, w!("CONIN$"), FILE_GENERIC_READ.0),
        ] {
            if let Ok(handle) = CreateFileW(
                name,
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                Default::default(),
                None,
            ) {
                let _ = SetStdHandle(id, handle);
            }
        }
    }
}

#[cfg(not(windows))]
fn attach_parent_console() {}

/// Surfaces the already-running instance's dashboard. Returns false when its
/// window could not be found (e.g. it is still starting up or shutting down).
#[cfg(windows)]
fn show_running_instance() -> bool {
    use windows::{
        core::w,
        Win32::UI::WindowsAndMessaging::{
            FindWindowW, SetForegroundWindow, ShowWindow, SW_SHOW,
        },
    };

    for _ in 0..20 {
        unsafe {
            if let Ok(hwnd) = FindWindowW(w!("Window Class"), w!("Wispr Local")) {
                if !hwnd.is_invalid() {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                    let _ = SetForegroundWindow(hwnd);
                    return true;
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

fn desktop_main(args: &[String]) -> Result<()> {
    #[cfg(windows)]
    let _instance = match single_instance::acquire() {
        Some(guard) => guard,
        None => {
            // Another instance owns the mutex: bring its dashboard back
            // instead of nagging that the app is already running.
            if !show_running_instance() {
                message_box(
                    "Wispr Local is already running.\n\nLook for the floating mic or the tray icon.",
                    false,
                );
            }
            return Ok(());
        }
    };

    let result = run_desktop(args);
    if let Err(err) = &result {
        // Never fail silently: a GUI launch has no console to print to.
        message_box(&format!("Wispr Local could not start:\n\n{err:#}"), true);
    }
    result
}

fn run_desktop(args: &[String]) -> Result<()> {
    let model_path = flag_value(args, "--model")
        .map(PathBuf::from)
        .unwrap_or_else(default_model_path);

    let transcriber = Arc::new(asr::Transcriber::load(&model_path)?);
    let model_name = transcriber.model_name().to_string();

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Wispr Local")
            .with_inner_size([560.0, 668.0])
            .with_min_inner_size([460.0, 560.0])
            .with_icon(desktop::window_icon()),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "Wispr Local",
        options,
        Box::new(move |cc| {
            let app = desktop::DesktopApp::new(cc, transcriber, model_name).map_err(
                |err| -> Box<dyn std::error::Error + Send + Sync> {
                    Box::new(std::io::Error::other(format!("{err:#}")))
                },
            )?;
            Ok(Box::new(app))
        }),
    )
    .map_err(|err| anyhow::anyhow!("desktop app failed: {err}"))?;
    Ok(())
}

fn serve(args: &[String]) -> Result<()> {
    let model_path = flag_value(args, "--model")
        .map(PathBuf::from)
        .unwrap_or_else(default_model_path);
    let port: u16 = match flag_value(args, "--port") {
        Some(p) => p.parse().context("--port must be a number")?,
        None => DEFAULT_PORT,
    };
    let no_hotkey = has_flag(args, "--no-hotkey");

    println!("Loading model: {}", model_path.display());
    let transcriber = Arc::new(asr::Transcriber::load(&model_path)?);
    println!("Model ready.");

    let addr = format!("127.0.0.1:{port}");
    let web_transcriber = Arc::clone(&transcriber);
    let web_addr = addr.clone();
    std::thread::spawn(move || {
        if let Err(err) = web::serve(&web_addr, web_transcriber) {
            eprintln!("web server stopped: {err:#}");
        }
    });
    println!("Web UI: http://{addr}");

    if no_hotkey {
        println!("Hotkey disabled (--no-hotkey). Press Ctrl+C to stop.");
        loop {
            std::thread::park();
        }
    }

    println!("Tap Ctrl+Alt to dictate into the active window. Press Ctrl+C to stop.");
    hotkey::run(transcriber)
}

fn transcribe_cmd(args: &[String]) -> Result<()> {
    let file = positional(args).context(
        "usage: wispr-local transcribe <file.wav> [--paste] [--model <path>]",
    )?;
    let model_path = flag_value(args, "--model")
        .map(PathBuf::from)
        .unwrap_or_else(default_model_path);
    let paste = has_flag(args, "--paste");

    let transcriber = asr::Transcriber::load(&model_path)?;
    let samples = audio::read_wav(Path::new(file))?;
    println!("Transcribing {:.1}s of audio...", samples.len() as f32 / 16000.0);
    let started = std::time::Instant::now();
    let text = transcriber.transcribe(&samples)?;
    println!("({:.2?})", started.elapsed());
    println!("{text}");

    if paste && !text.trim().is_empty() {
        inject::paste_text(&text)?;
        println!("(pasted into the active window)");
    }
    Ok(())
}

fn mic_test(args: &[String]) -> Result<()> {
    let seconds: u32 = match flag_value(args, "--seconds") {
        Some(s) => s.parse().context("--seconds must be a number")?,
        None => 3,
    };
    let out = flag_value(args, "--out").unwrap_or("mic-test.wav");

    println!("Recording {seconds}s from the default microphone...");
    let recorder = audio::Recorder::start()?;
    std::thread::sleep(std::time::Duration::from_secs(seconds as u64));
    let samples = recorder.stop()?;
    audio::write_wav(Path::new(out), &samples, audio::TARGET_RATE)?;
    let peak = samples.iter().fold(0f32, |acc, s| acc.max(s.abs()));
    println!(
        "Wrote {out} ({:.1}s, peak {:.3})",
        samples.len() as f32 / audio::TARGET_RATE as f32,
        peak
    );
    Ok(())
}

fn print_help() {
    println!(
        r#"wispr-local - private, offline dictation

USAGE:
  wispr-local [desktop] [--model <path>]
  wispr-local serve [--port <port>] [--model <path>] [--no-hotkey]
  wispr-local transcribe <file.wav> [--paste] [--model <path>]
  wispr-local mic-test [--seconds <n>] [--out <file.wav>]
  wispr-local paste <text>
  wispr-local devices
  wispr-local --help

MODES:
  desktop      Run the desktop app with a tray icon and dashboard (default).
  serve        Run the local web UI and the push-to-talk hotkey.
  transcribe   Transcribe a WAV file from the command line.
  devices      List the available microphone input devices.

HOTKEY:
  Tap Ctrl+Alt to start recording; tap it again and the text is typed into the
  active window.

ENVIRONMENT:
  WISPR_MODEL       Default model path (overridden by --model). `.gguf`
                    models (Parakeet) run on transcribe.cpp with live
                    captions; `ggml-*.bin` models run the whisper.cpp path.
  WISPR_VAD         Silero VAD model path for the silence gate (default:
                    silero-vad-v6.2-F32.gguf next to the ASR model).
  WISPR_LANG        Transcription language (default: "en" for .en models,
                    auto-detect for multilingual models; "auto" forces detection).
  WISPR_DICTIONARY  Personal dictionary JSON path (default:
                    %APPDATA%\wispr-local\dictionary.json)."#
    );
}

fn default_model_path() -> PathBuf {
    if let Ok(path) = std::env::var("WISPR_MODEL") {
        return PathBuf::from(path);
    }
    // Preference: Parakeet GGUF first, then the Whisper `.bin` — checked
    // relative to the working directory, then next to the exe (`models/`
    // under the repo root when launched via the shortcut), then one level up.
    let mut candidates = vec![
        PathBuf::from(DEFAULT_MODEL_GGUF),
        PathBuf::from(DEFAULT_MODEL),
    ];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for base in [dir.to_path_buf(), dir.join("..")] {
                candidates.push(base.join(DEFAULT_MODEL_GGUF));
                candidates.push(base.join(DEFAULT_MODEL));
            }
        }
    }
    candidates
        .into_iter()
        .find(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from(DEFAULT_MODEL_GGUF))
}

fn flag_value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn has_flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn positional(args: &[String]) -> Option<&str> {
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "--model" || arg == "--port" {
            i += 2;
            continue;
        }
        if arg.starts_with("--") {
            i += 1;
            continue;
        }
        return Some(arg);
    }
    None
}

/// Shows a small native dialog. GUI launches have no console, so errors and
/// notices must surface some other way.
fn message_box(text: &str, error: bool) {
    #[cfg(windows)]
    unsafe {
        use windows::{
            core::HSTRING,
            Win32::UI::WindowsAndMessaging::{
                MessageBoxW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK,
            },
        };
        let text = HSTRING::from(text);
        let caption = HSTRING::from("Wispr Local");
        MessageBoxW(
            None,
            &text,
            &caption,
            MB_OK
                | if error {
                    MB_ICONERROR
                } else {
                    MB_ICONINFORMATION
                },
        );
    }
    #[cfg(not(windows))]
    eprintln!("{text}");
}

/// A named mutex that keeps the desktop app to one instance, so a second
/// launch cannot duplicate the tray icon and the floating widget.
#[cfg(windows)]
mod single_instance {
    use windows::{
        core::w,
        Win32::{
            Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE},
            System::Threading::CreateMutexW,
        },
    };

    pub struct Guard(HANDLE);

    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    pub fn acquire() -> Option<Guard> {
        unsafe {
            let handle = CreateMutexW(None, false, w!("Local\\wispr-local-desktop")).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                None
            } else {
                Some(Guard(handle))
            }
        }
    }
}
