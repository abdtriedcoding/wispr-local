mod ui;

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result};
use eframe::egui;
use tray_icon::{
    menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem},
    TrayIcon, TrayIconBuilder, TrayIconEvent,
};

use crate::{asr::Transcriber, audio::Recorder, inject};
use ui::{WidgetPhase, WidgetState};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Idle,
    Recording,
    Transcribing,
}

pub enum HotkeyEvent {
    Toggle,
}

/// Commands to the live-caption preview thread (Parakeet streaming takes).
enum LiveCmd {
    Stop,
    Cancel,
}


pub struct TranscribeOutcome {
    pub result: anyhow::Result<String>,
    pub elapsed: f32,
    pub insert: bool,
    pub target: Option<isize>,
}

pub struct HistoryItem {
    pub text: String,
    pub elapsed: f32,
    pub at: SystemTime,
}

pub struct DesktopApp {
    transcriber: Arc<Transcriber>,
    pub model_name: String,
    pub devices: Vec<String>,

    pub status: Status,
    recorder: Option<Recorder>,
    /// Live-caption (streaming) take plumbing; `Some` only while a
    /// Parakeet-streamed recording is running. See `start_live_preview`.
    live_cmd: Option<Sender<LiveCmd>>,
    live_prev: Option<Receiver<String>>,
    /// Latest live transcript preview (dashboard stage while recording).
    pub preview_text: String,
    recording_started: Option<Instant>,
    insert_on_result: bool,
    target_window: Option<isize>,
    pub level: f32,
    pub levels: VecDeque<f32>,

    pub history: Vec<HistoryItem>,
    pub toast: Option<(String, Instant)>,
    pub error: Option<String>,

    /// Kept for the preview thread, which must request a repaint after
    /// sending its outcome (egui idles otherwise and never polls it).
    egui_ctx: egui::Context,
    hotkey_rx: Receiver<HotkeyEvent>,
    result_rx: Receiver<TranscribeOutcome>,
    result_tx: Sender<TranscribeOutcome>,

    widget: Arc<Mutex<WidgetState>>,
    widget_pos: Arc<Mutex<Option<egui::Pos2>>>,
    /// The widget viewport's size/position are only placed once; after that
    /// the widget resizes itself centre-anchored (see ui::widget).
    widget_placed: bool,

    _tray: Option<TrayIcon>,
    open_id: MenuId,
    toggle_id: MenuId,
    quit_id: MenuId,

    pub auto_paste: bool,
    quit: bool,
}

impl DesktopApp {
    pub fn new(
        cc: &eframe::CreationContext,
        transcriber: Arc<Transcriber>,
        model_name: String,
    ) -> Result<Self> {
        ui::configure(&cc.egui_ctx);

        let (hotkey_tx, hotkey_rx) = mpsc::channel();
        let ctx = cc.egui_ctx.clone();
        std::thread::spawn(move || hotkey_watcher(hotkey_tx, ctx));

        let (result_tx, result_rx) = mpsc::channel();

        let open_item = MenuItem::with_id("open", "Open dashboard", true, None);
        let toggle_item = MenuItem::with_id("toggle", "Toggle dictation", true, None);
        let quit_item = MenuItem::with_id("quit", "Quit Wispr Local", true, None);
        let separator = PredefinedMenuItem::separator();
        let menu = Menu::new();
        menu.append_items(&[&open_item, &toggle_item, &separator, &quit_item])?;

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Wispr Local - tap Ctrl+Alt to dictate")
            .with_icon(load_tray_icon()?)
            .with_menu_on_left_click(false)
            .build()
            .context("failed to create the tray icon")?;

        Ok(Self {
            transcriber,
            model_name,
            devices: crate::audio::input_device_names(),
            status: Status::Idle,
            recorder: None,
            live_cmd: None,
            live_prev: None,
            preview_text: String::new(),
            recording_started: None,
            insert_on_result: false,
            target_window: None,
            level: 0.0,
            levels: VecDeque::from(vec![0.0; 48]),
            history: load_history(),
            toast: None,
            error: None,
            egui_ctx: cc.egui_ctx.clone(),
            hotkey_rx,
            result_rx,
            result_tx,
            widget: Arc::new(Mutex::new(WidgetState::default())),
            widget_pos: {
                let shared = Arc::new(Mutex::new(load_widget_pos()));
                let saver = Arc::clone(&shared);
                // Query pixels-per-point fresh on every poll: a value
                // captured once at startup can be stale (the creation
                // context may not know the real DPI yet), which made the
                // saved widget position drift between restarts.
                let saver_ctx = cc.egui_ctx.clone();
                std::thread::spawn(move || position_saver(saver, saver_ctx));
                shared
            },
            widget_placed: false,
            _tray: Some(tray),
            open_id: open_item.id().clone(),
            toggle_id: toggle_item.id().clone(),
            quit_id: quit_item.id().clone(),
            auto_paste: true,
            quit: false,
        })
    }

    pub fn start_recording(&mut self, insert: bool) {
        if self.status != Status::Idle {
            return;
        }
        match Recorder::start() {
            Ok(recorder) => {
                eprintln!("[wispr] recording started (insert={insert})");
                self.recorder = Some(recorder);
                self.status = Status::Recording;
                self.recording_started = Some(Instant::now());
                self.insert_on_result = insert;
                self.target_window = if insert {
                    inject::foreground_if_foreign()
                } else {
                    None
                };
                self.level = 0.0;
                self.levels = VecDeque::from(vec![0.0; 48]);
                self.error = None;
                let mut widget = self.widget.lock().unwrap();
                widget.phase = WidgetPhase::Recording;
                widget.started = Some(Instant::now());
                drop(widget);
                self.start_live_preview(insert);
            }
            Err(err) => {
                self.error = Some(format!("{err:#}"));
                let mut widget = self.widget.lock().unwrap();
                widget.phase = WidgetPhase::Error;
                widget.started = Some(Instant::now());
            }
        }
    }

    /// Spawn the live-caption thread for this take (streaming Parakeet
    /// engine only): it snapshots the mic buffer as it fills, feeds a
    /// streaming session so the transcript accrues on screen *while*
    /// speaking, and on Stop finalizes into the normal outcome channel —
    /// the same paste/history handling as a batch transcription. A stream
    /// failure falls back to batch `transcribe` on the audio so far, so a
    /// take is never lost because captioning hiccuped.
    fn start_live_preview(&mut self, insert: bool) {
        self.preview_text.clear();
        let Some(recorder) = &self.recorder else {
            return;
        };
        if !self.transcriber.supports_streaming() {
            return;
        }
        let buffer = recorder.buffer_handle();
        let (rate, channels) = recorder.format();
        let (cmd_tx, cmd_rx) = mpsc::channel::<LiveCmd>();
        let (prev_tx, prev_rx) = mpsc::channel::<String>();
        self.live_cmd = Some(cmd_tx);
        self.live_prev = Some(prev_rx);
        let transcriber = Arc::clone(&self.transcriber);
        let result_tx = self.result_tx.clone();
        let repaint_ctx = self.egui_ctx.clone();
        let target = self.target_window;
        std::thread::spawn(move || {
            // The session+stream live inside `with_live` for exactly this
            // loop (the stream borrows the session), then drop in order.
            let streamed_outcome = transcriber
                .with_live(|live| {
            let mut fed = 0usize;
            let mut outcome: Option<(Result<String>, f32)> = None;
            'take: loop {
                match cmd_rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(LiveCmd::Stop) => {
                        let started = Instant::now();
                        let full = crate::audio::snapshot_16k(&buffer, rate, channels);
                        let streamed = if full.len() > fed {
                            match live.feed(&full[fed..]) {
                                Ok(_) => live.finish().ok(),
                                Err(_e) => None,
                            }
                        } else {
                            live.finish().ok()
                        };
                        // Same silence gate as the batch path.
                        outcome = streamed.map(|text| {
                            let text = if text.trim().is_empty() || transcriber.has_speech(&full) {
                                text
                            } else {
                                String::new()
                            };
                            (Ok(text), started.elapsed().as_secs_f32())
                        });
                        break 'take;
                    }
                    Ok(LiveCmd::Cancel) => {
                        let _ = live.discard();
                        break 'take;
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        let snap = crate::audio::snapshot_16k(&buffer, rate, channels);
                        if snap.len() > fed + 1600 {
                            match live.feed(&snap[fed..]) {
                                Ok(preview) => {
                                    fed = snap.len();
                                    let _ = prev_tx.send(preview);
                                }
                                Err(_e) => {
                                    // No batch here: the stream still holds
                                    // the model lease. Bail out; the outer
                                    // fallback transcribes after with_live.
                                    break 'take;
                                }
                            }
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break 'take,
                }
            }
            outcome
                })
                .ok()
                .flatten()
                .flatten();
            // Guaranteed outcome: if streaming failed anywhere (creation,
            // feed, finish), fall back to batch transcription — now safe,
            // because `with_live` has returned and the stream (and its
            // model lease) is dropped. The UI must never wait forever.
            let outcome = streamed_outcome.or_else(|| {
                let started = Instant::now();
                let full = crate::audio::snapshot_16k(&buffer, rate, channels);
                Some((transcriber.transcribe(&full), started.elapsed().as_secs_f32()))
            });
            if let Some((result, elapsed)) = outcome {
                let _ = result_tx.send(TranscribeOutcome {
                    result,
                    elapsed,
                    insert,
                    target,
                });
                // Wake the UI loop so it polls the outcome immediately
                // (the batch path does the same via ctx.request_repaint).
                repaint_ctx.request_repaint();
            }
        });
    }

    /// Drain live-caption previews into `preview_text` for the dashboard.
    fn poll_live(&mut self) {
        if let Some(rx) = &self.live_prev {
            while let Ok(preview) = rx.try_recv() {
                self.preview_text = preview;
            }
        }
    }

    pub fn stop_recording(&mut self, ctx: &egui::Context) {
        // Live-caption take: freeze capture (dropping the Recorder pauses
        // the stream; the preview thread's buffer clone keeps the audio)
        // and let the thread feed the tail + finalize off-thread.
        if let Some(tx) = self.live_cmd.take() {
            self.recorder = None;
            self.recording_started = None;
            self.status = Status::Transcribing;
            self.widget.lock().unwrap().phase = WidgetPhase::Processing;
            let _ = tx.send(LiveCmd::Stop);
            return;
        }
        let Some(recorder) = self.recorder.take() else {
            return;
        };
        self.recording_started = None;

        let samples = match recorder.stop() {
            Ok(samples) => samples,
            Err(err) => {
                self.error = Some(format!("{err:#}"));
                self.status = Status::Idle;
                self.widget.lock().unwrap().phase = WidgetPhase::Idle;
                return;
            }
        };

        eprintln!(
            "[wispr] recording stopped: {} samples ({:.2}s)",
            samples.len(),
            samples.len() as f32 / 16000.0
        );
        if samples.len() < 3200 {
            self.status = Status::Idle;
            self.toast = Some(("Too short - try again".into(), Instant::now()));
            self.widget.lock().unwrap().phase = WidgetPhase::Idle;
            return;
        }

        self.spawn_transcription(samples, ctx);
    }

    /// Throws the current take away (the ✕ on the recording bar): stops the
    /// mic, discards the audio, and shrinks the widget back to its pill.
    pub fn cancel_recording(&mut self) {
        if self.status != Status::Recording {
            return;
        }
        if let Some(tx) = self.live_cmd.take() {
            let _ = tx.send(LiveCmd::Cancel);
        }
        self.live_prev = None;
        self.preview_text.clear();
        if let Some(recorder) = self.recorder.take() {
            let _ = recorder.stop();
        }
        self.recording_started = None;
        self.status = Status::Idle;
        self.level = 0.0;
        self.toast = Some(("Recording discarded".into(), Instant::now()));
        eprintln!("[wispr] recording discarded");
        let mut widget = self.widget.lock().unwrap();
        widget.phase = WidgetPhase::Idle;
        widget.started = None;
        widget.level = 0.0;
    }

    fn spawn_transcription(&mut self, samples: Vec<f32>, ctx: &egui::Context) {
        self.status = Status::Transcribing;
        self.widget.lock().unwrap().phase = WidgetPhase::Processing;

        let tx = self.result_tx.clone();
        let transcriber = Arc::clone(&self.transcriber);
        let ctx = ctx.clone();
        let insert = self.insert_on_result;
        let target = self.target_window;
        std::thread::spawn(move || {
            let started = Instant::now();
            let result = transcriber.transcribe(&samples);
            let _ = tx.send(TranscribeOutcome {
                result,
                elapsed: started.elapsed().as_secs_f32(),
                insert,
                target,
            });
            ctx.request_repaint();
        });
    }

    pub fn transcribe_file(&mut self, path: &std::path::Path, ctx: &egui::Context) {
        if self.status != Status::Idle {
            self.toast = Some(("Busy - try again in a moment".into(), Instant::now()));
            return;
        }
        match crate::audio::read_wav(path) {
            Ok(samples) if !samples.is_empty() => {
                self.insert_on_result = false;
                self.target_window = None;
                self.spawn_transcription(samples, ctx);
            }
            Ok(_) => self.error = Some("The audio file is empty".into()),
            Err(err) => self.error = Some(format!("{err:#}")),
        }
    }

    fn poll_hotkey(&mut self, ctx: &egui::Context) {
        while self.hotkey_rx.try_recv().is_ok() {
            match self.status {
                Status::Idle => self.start_recording(true),
                Status::Recording => self.stop_recording(ctx),
                Status::Transcribing => {}
            }
        }
    }

    fn poll_widget(&mut self, ctx: &egui::Context) {
        let (toggle, cancel, close) = {
            let mut widget = self.widget.lock().unwrap();
            (
                std::mem::take(&mut widget.toggle_requested),
                std::mem::take(&mut widget.cancel_requested),
                std::mem::take(&mut widget.close_requested),
            )
        };
        if close {
            self.quit_app(ctx);
            return;
        }
        if cancel && self.status == Status::Recording {
            self.cancel_recording();
            return;
        }
        if toggle {
            match self.status {
                // A mic click is a request to listen, never to hand focus to
                // another app: record without inserting into a foreign window.
                Status::Idle => self.start_recording(false),
                Status::Recording => self.stop_recording(ctx),
                _ => {}
            }
        }
    }

    /// Closes every viewport and lets the event loop exit.
    fn quit_app(&mut self, ctx: &egui::Context) {
        self.quit = true;
        ctx.send_viewport_cmd_to(widget_viewport_id(), egui::ViewportCommand::Close);
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        save_history(&self.history);
    }

    fn poll_results(&mut self) {
        while let Ok(outcome) = self.result_rx.try_recv() {
            // The take is done (batch or live-streamed): stop caption polls.
            self.live_prev = None;
            self.preview_text.clear();
            match outcome.result {
                Ok(text) if !text.trim().is_empty() => {
                    eprintln!("[wispr] transcript ({:.2}s): {text}", outcome.elapsed);

                    // Put the words into the window the user was dictating
                    // into, but never yank another app to the foreground: only
                    // restore the target when one of our own windows has focus,
                    // and only type when the target is still the active window.
                    if outcome.insert && self.auto_paste {
                        let target_active = outcome
                            .target
                            .map(inject::foreground_is)
                            .unwrap_or(false);
                        let ours = outcome.target.is_some() && inject::foreground_is_ours();
                        if ours {
                            if let Some(target) = outcome.target {
                                inject::ensure_foreground(target);
                            }
                        }
                        if target_active || ours {
                            if let Err(err) = inject::type_text(&text) {
                                eprintln!("[wispr] could not insert the text: {err:#}");
                                self.error = Some(format!("could not insert the text: {err:#}"));
                            }
                        }
                    }
                    let _ = inject::copy_to_clipboard(&text);

                    self.history.insert(
                        0,
                        HistoryItem {
                            text,
                            elapsed: outcome.elapsed,
                            at: SystemTime::now(),
                        },
                    );
                    self.history.truncate(50);
                    save_history(&self.history);
                    self.status = Status::Idle;
                    {
                        let mut widget = self.widget.lock().unwrap();
                        widget.phase = WidgetPhase::Done;
                        widget.started = Some(Instant::now());
                    }
                }
                Ok(_) => {
                    eprintln!("[wispr] no speech detected");
                    self.status = Status::Idle;
                    self.widget.lock().unwrap().phase = WidgetPhase::Idle;
                    self.toast = Some(("No speech detected".into(), Instant::now()));
                }
                Err(err) => {
                    eprintln!("[wispr] transcription failed: {err:#}");
                    self.status = Status::Idle;
                    self.widget.lock().unwrap().phase = WidgetPhase::Idle;
                    self.error = Some(format!("{err:#}"));
                }
            }
        }
    }

    fn poll_tray(&mut self, ctx: &egui::Context) {
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id == self.open_id {
                show_dashboard(ctx);
            } else if event.id == self.toggle_id {
                match self.status {
                    Status::Idle => self.start_recording(true),
                    Status::Recording => self.stop_recording(ctx),
                    _ => {}
                }
            } else if event.id == self.quit_id {
                self.quit_app(ctx);
            }
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            match event {
                TrayIconEvent::DoubleClick {
                    button: tray_icon::MouseButton::Left,
                    ..
                }
                | TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                } => show_dashboard(ctx),
                _ => {}
            }
        }
    }

    fn tick_levels(&mut self) {
        if self.status != Status::Recording {
            return;
        }
        if let Some(recorder) = &self.recorder {
            let target = (recorder.level() * 10.0).clamp(0.0, 1.0);
            self.level = self.level * 0.55 + target * 0.45;
            self.levels.push_back(self.level);
            if self.levels.len() > 48 {
                self.levels.pop_front();
            }
            self.widget.lock().unwrap().level = self.level;
        }
    }

    fn handle_close(&mut self, ctx: &egui::Context) {
        if ctx.viewport_id() == egui::ViewportId::ROOT
            && ctx.input(|i| i.viewport().close_requested())
            && !self.quit
        {
            // Ask for "visible" first: when a second launch has shown the
            // window behind winit's back, winit still caches it as hidden and
            // would silently ignore the hide request below.
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }

    fn draw_widget(&mut self, ctx: &egui::Context) {
        let id = widget_viewport_id();
        let widget = Arc::clone(&self.widget);
        let size = ui::WIDGET_PILL_WINDOW;
        let screen = ctx
            .input(|i| i.viewport().monitor_size)
            .unwrap_or(egui::vec2(1920.0, 1080.0));
        let position = {
            let mut guard = self.widget_pos.lock().unwrap();
            match *guard {
                Some(pos) => pos,
                None => {
                    let pos = egui::pos2(
                        (screen.x - size.x - 28.0).max(0.0),
                        (screen.y - size.y - 96.0).max(0.0),
                    );
                    *guard = Some(pos);
                    pos
                }
            }
        };

        // Size/position are placed on the first frame only. Afterwards the
        // widget resizes itself centre-anchored between pill, mic circle and
        // recording bar (ui::apply_widget_size); re-sending a fixed builder
        // size/position every frame would fight those resizes.
        let mut builder = egui::ViewportBuilder::default()
            .with_title("Wispr Local widget")
            .with_decorations(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_active(false)
            // No DWM shadow: the window is mostly transparent padding around
            // the pill, so a shadow would draw an ugly box around it.
            .with_has_shadow(false)
            .with_transparent(true);
        if !self.widget_placed {
            builder = builder.with_inner_size(size).with_position(position);
            self.widget_placed = true;
        }
        ctx.show_viewport_deferred(
            id,
            builder,
            move |ctx, _class| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| ui::widget(ui, &widget));

                let (phase, dragging) = {
                    let widget = widget.lock().unwrap();
                    (widget.phase, widget.dragging)
                };
                ctx.request_repaint_after(if dragging {
                    // Keep the drag-to-close hand-off snappy while the rim is held.
                    Duration::from_millis(16)
                } else {
                    match phase {
                        WidgetPhase::Idle => Duration::from_millis(60),
                        _ => Duration::from_millis(16),
                    }
                });
            },
        );
    }
}

impl eframe::App for DesktopApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_hotkey(ctx);
        self.poll_widget(ctx);
        self.poll_live();
        self.poll_results();
        self.poll_tray(ctx);
        self.tick_levels();
        self.handle_close(ctx);

        if self.status == Status::Recording {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        {
            let mut widget = self.widget.lock().unwrap();
            if widget.phase == WidgetPhase::Done
                && widget
                    .started
                    .map(|t| t.elapsed() > Duration::from_millis(1400))
                    .unwrap_or(true)
            {
                widget.phase = WidgetPhase::Idle;
            }
            if widget.phase == WidgetPhase::Done {
                ctx.request_repaint_after(Duration::from_millis(60));
            }
        }
        if let Some((_, at)) = &self.toast {
            if at.elapsed() < Duration::from_secs(3) {
                ctx.request_repaint_after(Duration::from_millis(50));
            } else {
                self.toast = None;
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ui::dashboard(ui, self);
        self.draw_widget(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // Transparent so the floating widget is a clean circle on the desktop;
        // the dashboard paints its own backdrop over the whole window.
        [0.0, 0.0, 0.0, 0.0]
    }
}

fn widget_viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("wispr-widget")
}

fn show_dashboard(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
}

fn hotkey_watcher(tx: Sender<HotkeyEvent>, ctx: egui::Context) {
    let mut detector = crate::hotkey::CleanChord::default();
    loop {
        if detector.poll() {
            let _ = tx.send(HotkeyEvent::Toggle);
            ctx.request_repaint();
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// Watches the real widget window position and persists it. This runs
/// independently of the UI frame loop, which the OS pauses during a native
/// window drag.
fn position_saver(shared: Arc<Mutex<Option<egui::Pos2>>>, ctx: egui::Context) {
    loop {
        std::thread::sleep(Duration::from_millis(700));
        let pixels_per_point = ctx.pixels_per_point();
        if let Some((left, top, right, bottom)) = ui::widget_window_physical_rect() {
            // The window resizes around its centre between pill, mic and
            // recording bar. Persist the pill's top-left for that centre, so
            // the widget reopens exactly where it sits now, whatever shape
            // it happens to be in when the saver runs.
            let center = egui::pos2(
                (left + right) / 2.0 / pixels_per_point,
                (top + bottom) / 2.0 / pixels_per_point,
            );
            let pos = center - ui::WIDGET_PILL_WINDOW / 2.0;
            let mut current = shared.lock().unwrap();
            let changed = current
                .map(|known| (known - pos).length() > 1.0)
                .unwrap_or(true);
            if changed {
                *current = Some(pos);
                save_widget_pos(pos);
            }
        }
    }
}

fn config_path() -> PathBuf {
    std::env::var("APPDATA")
        .map(|dir| PathBuf::from(dir).join("wispr-local").join("config.json"))
        .unwrap_or_else(|_| PathBuf::from("wispr-local-config.json"))
}

fn load_widget_pos() -> Option<egui::Pos2> {
    let text = std::fs::read_to_string(config_path()).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let read_pos = |key: &str| -> Option<egui::Pos2> {
        let arr = value.get(key)?.as_array()?;
        let x = arr.first()?.as_f64()? as f32;
        let y = arr.get(1)?.as_f64()? as f32;
        Some(egui::pos2(x, y))
    };
    if let Some(pos) = read_pos("widget_pos_v2") {
        return Some(pos);
    }
    // Legacy format: top-left of the old fixed 104pt window. Convert its
    // centre to the pill window's top-left so the widget stays put.
    let legacy = read_pos("widget_pos")?;
    Some(legacy + egui::Vec2::splat(52.0) - ui::WIDGET_PILL_WINDOW / 2.0)
}

fn save_widget_pos(pos: egui::Pos2) {
    let path = config_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let value = serde_json::json!({ "widget_pos_v2": [pos.x, pos.y] });
    let _ = std::fs::write(path, value.to_string());
}

fn history_path() -> PathBuf {
    config_path().with_file_name("history.json")
}

/// Recent transcripts survive restarts: they are the app's only record of
/// what has been dictated.
fn load_history() -> Vec<HistoryItem> {
    let Ok(text) = std::fs::read_to_string(history_path()) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let text = item.get("text")?.as_str()?.to_owned();
                    if text.trim().is_empty() {
                        return None;
                    }
                    let elapsed = item.get("elapsed")?.as_f64()? as f32;
                    let at = item.get("at")?.as_f64()?;
                    Some(HistoryItem {
                        text,
                        elapsed,
                        at: UNIX_EPOCH + Duration::from_secs_f64(at),
                    })
                })
                .take(50)
                .collect()
        })
        .unwrap_or_default()
}

fn save_history(history: &[HistoryItem]) {
    let path = history_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let items: Vec<serde_json::Value> = history
        .iter()
        .map(|item| {
            let at = item
                .at
                .duration_since(UNIX_EPOCH)
                .map(|since| since.as_secs_f64())
                .unwrap_or(0.0);
            serde_json::json!({ "text": item.text, "elapsed": item.elapsed, "at": at })
        })
        .collect();
    let _ = std::fs::write(path, serde_json::Value::Array(items).to_string());
}

fn load_tray_icon() -> Result<tray_icon::Icon> {
    let bytes = include_bytes!("../../assets/icon-32.png");
    let image = image::load_from_memory(bytes)?.to_rgba8();
    let (width, height) = image.dimensions();
    tray_icon::Icon::from_rgba(image.into_raw(), width, height).context("invalid tray icon data")
}

pub fn window_icon() -> egui::IconData {
    let bytes = include_bytes!("../../assets/icon.png");
    match image::load_from_memory(bytes) {
        Ok(image) => {
            let image = image.to_rgba8();
            let (width, height) = image.dimensions();
            egui::IconData {
                rgba: image.into_raw(),
                width,
                height,
            }
        }
        Err(_) => egui::IconData {
            rgba: vec![124, 92, 255, 255].repeat(32 * 32),
            width: 32,
            height: 32,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_round_trips_through_the_file() {
        let dir = std::env::temp_dir().join(format!("wispr-history-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let previous = std::env::var("APPDATA").ok();
        // SAFETY: this test is the only one touching the process environment.
        unsafe { std::env::set_var("APPDATA", &dir) };

        save_history(&[HistoryItem {
            text: "hello world".into(),
            elapsed: 1.25,
            at: SystemTime::now(),
        }]);
        let loaded = load_history();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].text, "hello world");
        assert_eq!(loaded[0].elapsed, 1.25);

        match previous {
            Some(value) => unsafe { std::env::set_var("APPDATA", value) },
            None => unsafe { std::env::remove_var("APPDATA") },
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
