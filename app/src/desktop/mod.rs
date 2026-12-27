mod theme;
mod ui;
mod widget_win;

use std::{
    collections::{HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime},
};

use anyhow::{Context, Result};
use eframe::egui;
use tray_icon::{
    menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem},
    TrayIcon, TrayIconBuilder, TrayIconEvent,
};

use crate::{
    asr::{self, EngineKind, ModelInfo, Transcriber},
    audio::{self, AudioPipe, CueKind, IncrementalResampler, Recorder},
    config::{AppConfig, HotkeyPreset, ThemeMode, TriggerMode},
    dictionary::{self, DictionaryRule},
    history::{self, HistoryItem},
    hotkey::{HotkeyAction, HotkeyDetector},
    inject,
};
use widget_win::{WidgetEvent, WidgetHandle, WidgetPhase};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Idle,
    Recording,
    Transcribing,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Studio,
    History,
    Dictionary,
    Settings,
}

enum LiveCmd {
    Stop,
    Cancel,
}

pub struct TranscribeOutcome {
    pub take_id: u64,
    pub result: anyhow::Result<String>,
    pub elapsed: f32,
    pub insert: bool,
    pub target: Option<isize>,
}

struct ModelLoadOutcome {
    result: anyhow::Result<Transcriber>,
}

struct HotkeyConfig {
    preset: HotkeyPreset,
    mode: TriggerMode,
}

pub struct DesktopApp {
    pub tab: Tab,
    pub config: AppConfig,

    transcriber: Arc<Transcriber>,
    pub model_name: String,
    pub engine_kind: EngineKind,
    pub has_vad: bool,
    pub supports_streaming: bool,
    pub available_models: Vec<ModelInfo>,
    pub model_loading: bool,
    model_load_rx: Option<Receiver<ModelLoadOutcome>>,

    pub devices: Vec<String>,
    pub status: Status,
    recorder: Option<Recorder>,
    active_pipe: Option<AudioPipe>,
    live_cmd: Option<Sender<LiveCmd>>,
    live_prev: Option<Receiver<String>>,
    pub preview_text: String,
    recording_started: Option<Instant>,
    insert_on_result: bool,
    target_window: Option<isize>,
    take_seq: u64,
    active_take_id: u64,
    pub level: f32,
    pub levels: VecDeque<f32>,

    // Mic test state (Settings tab).
    mic_test_recorder: Option<Recorder>,
    pub mic_test_level: f32,

    pub history: Vec<HistoryItem>,
    pub history_search: String,
    pub expanded_ids: HashSet<u64>,
    pub confirm_clear_history: bool,
    pub copied_id: Option<(u64, Instant)>,

    pub dictionary: Vec<DictionaryRule>,
    pub dict_new_from: String,
    pub dict_new_to: String,
    pub dict_test_input: String,

    pub toast: Option<(String, Instant)>,
    pub error: Option<String>,

    egui_ctx: egui::Context,
    hotkey_cfg: Arc<Mutex<HotkeyConfig>>,
    hotkey_rx: Receiver<HotkeyAction>,
    widget_rx: Receiver<WidgetEvent>,
    result_rx: Receiver<TranscribeOutcome>,
    result_tx: Sender<TranscribeOutcome>,
    show_flag: Arc<AtomicBool>,

    widget: WidgetHandle,
    tray: Option<TrayIcon>,
    tray_state: Status,
    open_id: MenuId,
    toggle_id: MenuId,
    pill_id: MenuId,
    quit_id: MenuId,

    quit: bool,
    theme_applied: ThemeMode,
}

impl DesktopApp {
    pub fn new(
        cc: &eframe::CreationContext,
        transcriber: Arc<Transcriber>,
        mut config: AppConfig,
        show_flag: Arc<AtomicBool>,
    ) -> Result<Self> {
        theme::install_fonts(&cc.egui_ctx);
        theme::apply_theme(&cc.egui_ctx, config.theme);

        // Make sure the configured model matches what actually loaded.
        if config.model_path.is_none() {
            config.model_path = Some(transcriber.model_path().to_string_lossy().into_owned());
        }

        let hotkey_cfg = Arc::new(Mutex::new(HotkeyConfig {
            preset: config.hotkey_preset,
            mode: config.trigger_mode,
        }));
        let (hotkey_tx, hotkey_rx) = mpsc::channel();
        {
            let ctx = cc.egui_ctx.clone();
            let cfg_shared = Arc::clone(&hotkey_cfg);
            std::thread::Builder::new()
                .name("wispr-hotkey".into())
                .spawn(move || hotkey_watcher(hotkey_tx, cfg_shared, ctx))
                .ok();
        }

        let (result_tx, result_rx) = mpsc::channel();
        let (widget_tx, widget_rx) = mpsc::channel();

        let wake_ctx = cc.egui_ctx.clone();
        let widget = WidgetHandle::spawn(
            config.widget_center_px,
            config.show_widget,
            config.theme,
            widget_tx,
            move || wake_ctx.request_repaint(),
        );

        let open_item = MenuItem::with_id("open", "Open dashboard", true, None);
        let toggle_item = MenuItem::with_id("toggle", "Start / stop dictation", true, None);
        let pill_item = MenuItem::with_id(
            "pill",
            if config.show_widget {
                "Hide floating pill"
            } else {
                "Show floating pill"
            },
            true,
            None,
        );
        let quit_item = MenuItem::with_id("quit", "Quit Wispr Local", true, None);
        let sep1 = PredefinedMenuItem::separator();
        let sep2 = PredefinedMenuItem::separator();
        let menu = Menu::new();
        menu.append_items(&[&open_item, &toggle_item, &pill_item, &sep1, &sep2, &quit_item])?;

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(format!(
                "Wispr Local — {} to dictate",
                config.hotkey_preset.label()
            ))
            .with_icon(render_tray_icon(Status::Idle)?)
            .with_menu_on_left_click(false)
            .build()
            .context("failed to create the tray icon")?;

        // Wake the dashboard immediately whenever another launch signals us.
        let show_watcher_ctx = cc.egui_ctx.clone();
        let show_watcher_flag = Arc::clone(&show_flag);
        std::thread::Builder::new()
            .name("wispr-show-event".into())
            .spawn(move || watch_show_event(show_watcher_flag, show_watcher_ctx))
            .ok();

        let model_name = transcriber.model_name().to_owned();
        let engine_kind = transcriber.engine_kind();
        let has_vad = transcriber.has_vad();
        let supports_streaming = transcriber.supports_streaming();
        let theme_applied = config.theme;

        Ok(Self {
            tab: Tab::Studio,
            config,
            transcriber,
            model_name,
            engine_kind,
            has_vad,
            supports_streaming,
            available_models: asr::discover_models(),
            model_loading: false,
            model_load_rx: None,
            devices: audio::input_device_names(),
            status: Status::Idle,
            recorder: None,
            active_pipe: None,
            live_cmd: None,
            live_prev: None,
            preview_text: String::new(),
            recording_started: None,
            insert_on_result: false,
            target_window: None,
            take_seq: 0,
            active_take_id: 0,
            level: 0.0,
            levels: VecDeque::from(vec![0.0; 48]),
            mic_test_recorder: None,
            mic_test_level: 0.0,
            history: history::load_history(),
            history_search: String::new(),
            expanded_ids: HashSet::new(),
            confirm_clear_history: false,
            copied_id: None,
            dictionary: dictionary::load_dictionary(),
            dict_new_from: String::new(),
            dict_new_to: String::new(),
            dict_test_input: String::new(),
            toast: None,
            error: None,
            egui_ctx: cc.egui_ctx.clone(),
            hotkey_cfg,
            hotkey_rx,
            widget_rx,
            result_rx,
            result_tx,
            show_flag,
            widget,
            tray: Some(tray),
            tray_state: Status::Idle,
            open_id: open_item.id().clone(),
            toggle_id: toggle_item.id().clone(),
            pill_id: pill_item.id().clone(),
            quit_id: quit_item.id().clone(),
            quit: false,
            theme_applied,
        })
    }

    pub fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
        self.egui_ctx.request_repaint();
    }

    pub fn set_theme(&mut self, mode: ThemeMode) {
        self.config.theme = mode;
        self.config.save();
        if self.theme_applied != mode {
            theme::apply_theme(&self.egui_ctx, mode);
            self.theme_applied = mode;
        }
        self.widget.set_theme(mode);
    }

    pub fn set_hotkey(&mut self, preset: HotkeyPreset, mode: TriggerMode) {
        self.config.hotkey_preset = preset;
        self.config.trigger_mode = mode;
        self.config.save();
        if let Ok(mut hc) = self.hotkey_cfg.lock() {
            hc.preset = preset;
            hc.mode = mode;
        }
        if let Some(tray) = &self.tray {
            let _ = tray.set_tooltip(Some(format!(
                "Wispr Local — {} to dictate",
                preset.label()
            )));
        }
    }

    pub fn set_show_widget(&mut self, show: bool) {
        self.config.show_widget = show;
        self.config.save();
        self.widget.set_visible(show);
    }

    pub fn reset_widget_pos(&mut self) {
        self.widget.reset_position();
        self.set_toast("Floating pill reset");
    }

    pub fn refresh_devices(&mut self) {
        self.devices = audio::input_device_names();
        self.available_models = asr::discover_models();
        self.set_toast("Devices & models refreshed");
    }

    pub fn toggle_mic_test(&mut self) {
        if let Some(rec) = self.mic_test_recorder.take() {
            let _ = rec.stop();
            self.mic_test_level = 0.0;
            return;
        }
        if self.status != Status::Idle {
            self.set_toast("Stop dictation before testing mic");
            return;
        }
        match Recorder::start_with_device(self.config.mic_device.as_deref()) {
            Ok(rec) => {
                self.mic_test_recorder = Some(rec);
                self.error = None;
            }
            Err(err) => {
                self.error = Some(format!("Mic test failed: {err:#}"));
            }
        }
    }

    pub fn save_and_reload_dictionary(&mut self) {
        match dictionary::save_dictionary(&self.dictionary) {
            Ok(()) => {
                self.transcriber.set_dictionary(self.dictionary.clone());
                self.set_toast("Dictionary saved");
            }
            Err(err) => {
                self.error = Some(err);
            }
        }
    }

    pub fn switch_model(&mut self, path: PathBuf) {
        if self.model_loading || self.status != Status::Idle {
            self.set_toast("Wait until idle before switching models");
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.model_loading = true;
        self.model_load_rx = Some(rx);
        self.error = None;
        let wake = self.egui_ctx.clone();
        std::thread::spawn(move || {
            let result = Transcriber::load(&path);
            let _ = tx.send(ModelLoadOutcome { result });
            wake.request_repaint();
        });
    }

    pub fn start_recording(&mut self, insert: bool) {
        if self.status != Status::Idle || self.model_loading {
            return;
        }
        // Show the recording pill immediately for crisp tactile response even
        // while WASAPI opens the mic stream.
        self.widget.set_phase(WidgetPhase::Recording, None);
        if let Some(rec) = self.mic_test_recorder.take() {
            let _ = rec.stop();
            self.mic_test_level = 0.0;
        }
        match Recorder::start_with_device(self.config.mic_device.as_deref()) {
            Ok(recorder) => {
                self.take_seq = self.take_seq.wrapping_add(1);
                let take_id = self.take_seq;
                self.active_take_id = take_id;

                let pipe = recorder.pipe();
                self.active_pipe = Some(pipe.clone());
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
                self.preview_text.clear();
                self.error = None;

                if self.config.sound_cues {
                    audio::play_cue(CueKind::Start);
                }
                self.widget.set_phase(WidgetPhase::Recording, Some(pipe.clone()));
                self.update_tray_icon(Status::Recording);
                self.start_live_preview(take_id, pipe, insert, self.target_window);
                self.egui_ctx.request_repaint();
            }
            Err(err) => {
                self.error = Some(format!("{err:#}"));
                self.widget.set_phase(WidgetPhase::Error, None);
            }
        }
    }

    /// Incremental streaming live-caption worker (O(delta) resampling — zero
    /// O(N^2) cloning, zero audio underruns, zero cancelled-take leaks!).
    fn start_live_preview(
        &mut self,
        take_id: u64,
        pipe: AudioPipe,
        insert: bool,
        target: Option<isize>,
    ) {
        if !self.transcriber.supports_streaming() {
            return;
        }
        let (cmd_tx, cmd_rx) = mpsc::channel::<LiveCmd>();
        let (prev_tx, prev_rx) = mpsc::channel::<String>();
        self.live_cmd = Some(cmd_tx);
        self.live_prev = Some(prev_rx);

        let transcriber = Arc::clone(&self.transcriber);
        let result_tx = self.result_tx.clone();
        let repaint_ctx = self.egui_ctx.clone();

        std::thread::Builder::new()
            .name("wispr-live-asr".into())
            .spawn(move || {
                let mut resampler = IncrementalResampler::new(pipe.sample_rate, pipe.channels);
                let mut raw_chunk = Vec::with_capacity(8192);
                let mut full_16k = Vec::with_capacity(16000 * 10);
                let mut fed = 0usize;
                let mut cancelled = false;

                let streamed_outcome = transcriber
                    .with_live(|live| {
                        let mut outcome: Option<(Result<String>, f32)> = None;
                        'take: loop {
                            match cmd_rx.recv_timeout(Duration::from_millis(180)) {
                                Ok(LiveCmd::Stop) => {
                                    let started = Instant::now();
                                    // Drain remaining hardware samples.
                                    pipe.drain_raw(&mut raw_chunk);
                                    resampler.push_raw(&raw_chunk, &mut full_16k);
                                    eprintln!("[wispr] live stop: full_16k={} ({:.2}s), fed={}", full_16k.len(), full_16k.len() as f32 / 16000.0, fed);
                                    if full_16k.len() < 2400 {
                                        outcome = Some((Ok(String::new()), started.elapsed().as_secs_f32()));
                                        break 'take;
                                    }
                                    let streamed = if full_16k.len() > fed {
                                        match live.feed(&full_16k[fed..]) {
                                            Ok(p) => {
                                                eprintln!("[wispr] live tail fed ok: len={}", p.len());
                                                match live.finish() {
                                                    Ok(t) => Some(t),
                                                    Err(e) => {
                                                        eprintln!("[wispr] live.finish err: {e:#}");
                                                        None
                                                    }
                                                }
                                            }
                                            Err(e) => {
                                                eprintln!("[wispr] live tail feed err: {e:#}");
                                                None
                                            }
                                        }
                                    } else {
                                        match live.finish() {
                                            Ok(t) => Some(t),
                                            Err(e) => {
                                                eprintln!("[wispr] live.finish err: {e:#}");
                                                None
                                            }
                                        }
                                    };
                                    outcome = streamed.map(|text| {
                                        let has_sp = text.trim().is_empty() || transcriber.has_speech(&full_16k);
                                        eprintln!("[wispr] live finalized: has_speech={has_sp}, text={text:?}");
                                        let final_text = if has_sp { text } else { String::new() };
                                        (Ok(final_text), started.elapsed().as_secs_f32())
                                    });
                                    break 'take;
                                }
                                Ok(LiveCmd::Cancel) => {
                                    cancelled = true;
                                    let _ = live.discard();
                                    break 'take;
                                }
                                Err(mpsc::RecvTimeoutError::Timeout) => {
                                    pipe.drain_raw(&mut raw_chunk);
                                    if !raw_chunk.is_empty() {
                                        resampler.push_raw(&raw_chunk, &mut full_16k);
                                    }
                                    if full_16k.len() > fed + 1600 {
                                        match live.feed(&full_16k[fed..]) {
                                            Ok(preview) => {
                                                fed = full_16k.len();
                                                let _ = prev_tx.send(preview);
                                                repaint_ctx.request_repaint();
                                            }
                                            Err(e) => {
                                                eprintln!("[wispr] live feed err: {e:#}");
                                                // Stream dropped or hiccuped: break to batch fallback.
                                                break 'take;
                                            }
                                        }
                                    }
                                }
                                Err(mpsc::RecvTimeoutError::Disconnected) => {
                                    cancelled = true;
                                    break 'take;
                                }
                            }
                        }
                        outcome
                    })
                    .ok()
                    .flatten()
                    .flatten();

                // CRITICAL: never run batch fallback or emit an outcome for a cancelled take!
                if cancelled {
                    return;
                }

                let (result, elapsed) = streamed_outcome.unwrap_or_else(|| {
                    let started = Instant::now();
                    pipe.drain_raw(&mut raw_chunk);
                    resampler.push_raw(&raw_chunk, &mut full_16k);
                    (
                        transcriber.transcribe(&full_16k),
                        started.elapsed().as_secs_f32(),
                    )
                });
                let _ = result_tx.send(TranscribeOutcome {
                    take_id,
                    result,
                    elapsed,
                    insert,
                    target,
                });
                repaint_ctx.request_repaint();
            })
            .ok();
    }

    pub fn stop_recording(&mut self) {
        if self.status != Status::Recording {
            return;
        }
        if self.config.sound_cues {
            audio::play_cue(CueKind::Stop);
        }
        if let Some(tx) = self.live_cmd.take() {
            if let Some(rec) = self.recorder.take() {
                rec.finish_stream();
            }
            self.active_pipe = None;
            self.recording_started = None;
            self.status = Status::Transcribing;
            self.widget.set_phase(WidgetPhase::Processing, None);
            self.update_tray_icon(Status::Transcribing);
            let _ = tx.send(LiveCmd::Stop);
            self.egui_ctx.request_repaint();
            return;
        }

        let Some(recorder) = self.recorder.take() else {
            return;
        };
        self.active_pipe = None;
        self.recording_started = None;
        let samples = match recorder.stop() {
            Ok(s) => s,
            Err(err) => {
                self.error = Some(format!("{err:#}"));
                self.status = Status::Idle;
                self.widget.set_phase(WidgetPhase::Error, None);
                self.update_tray_icon(Status::Idle);
                return;
            }
        };
        if samples.len() < 2400 {
            self.status = Status::Idle;
            self.set_toast("Too short — hold a bit longer");
            self.widget.set_phase(WidgetPhase::Idle, None);
            self.update_tray_icon(Status::Idle);
            return;
        }
        self.spawn_batch_transcription(self.active_take_id, samples, self.insert_on_result, self.target_window);
    }

    pub fn cancel_recording(&mut self) {
        if self.status != Status::Recording {
            return;
        }
        if let Some(tx) = self.live_cmd.take() {
            let _ = tx.send(LiveCmd::Cancel);
        }
        self.live_prev = None;
        self.preview_text.clear();
        if let Some(rec) = self.recorder.take() {
            rec.finish_stream();
        }
        self.active_pipe = None;
        self.active_take_id = self.active_take_id.wrapping_add(1);
        self.recording_started = None;
        self.status = Status::Idle;
        self.level = 0.0;
        if self.config.sound_cues {
            audio::play_cue(CueKind::Cancel);
        }
        self.widget.set_phase(WidgetPhase::Idle, None);
        self.update_tray_icon(Status::Idle);
        self.set_toast("Recording discarded");
    }

    fn spawn_batch_transcription(
        &mut self,
        take_id: u64,
        samples: Vec<f32>,
        insert: bool,
        target: Option<isize>,
    ) {
        self.status = Status::Transcribing;
        self.widget.set_phase(WidgetPhase::Processing, None);
        self.update_tray_icon(Status::Transcribing);

        let tx = self.result_tx.clone();
        let transcriber = Arc::clone(&self.transcriber);
        let ctx = self.egui_ctx.clone();
        std::thread::spawn(move || {
            let started = Instant::now();
            let result = transcriber.transcribe(&samples);
            let _ = tx.send(TranscribeOutcome {
                take_id,
                result,
                elapsed: started.elapsed().as_secs_f32(),
                insert,
                target,
            });
            ctx.request_repaint();
        });
    }

    pub fn transcribe_file(&mut self, path: &Path) {
        if self.status != Status::Idle || self.model_loading {
            self.set_toast("Busy — wait for the current take to finish");
            return;
        }
        match audio::read_wav(path) {
            Ok(samples) if !samples.is_empty() => {
                self.take_seq = self.take_seq.wrapping_add(1);
                let take_id = self.take_seq;
                self.active_take_id = take_id;
                self.spawn_batch_transcription(take_id, samples, false, None);
            }
            Ok(_) => self.error = Some("That audio file is empty.".into()),
            Err(err) => self.error = Some(format!("Could not read audio file: {err:#}")),
        }
    }

    pub fn copy_item(&mut self, id: u64, text: &str) {
        match inject::copy_to_clipboard(text) {
            Ok(()) => {
                self.copied_id = Some((id, Instant::now()));
                self.set_toast("Copied to clipboard");
            }
            Err(err) => {
                self.error = Some(format!("Copy failed: {err:#}"));
            }
        }
    }

    pub fn delete_item(&mut self, id: u64) {
        self.history.retain(|item| item.id != id);
        self.expanded_ids.remove(&id);
        history::save_history(&self.history);
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        self.expanded_ids.clear();
        self.confirm_clear_history = false;
        history::save_history(&self.history);
        self.set_toast("History cleared");
    }

    pub fn export_history(&mut self) {
        let out_path = crate::config::app_data_dir().join("transcripts-export.txt");
        let text = history::export_plain_text(&self.history);
        match std::fs::write(&out_path, text) {
            Ok(()) => {
                let _ = inject::copy_to_clipboard(&out_path.to_string_lossy());
                self.set_toast(format!("Exported to {}", out_path.file_name().unwrap_or_default().to_string_lossy()));
            }
            Err(err) => self.error = Some(format!("Export failed: {err}")),
        }
    }

    pub fn open_data_folder(&self) {
        let dir = crate::config::app_data_dir();
        let _ = std::fs::create_dir_all(&dir);
        #[cfg(windows)]
        {
            let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
        }
    }

    fn update_tray_icon(&mut self, status: Status) {
        if self.tray_state == status {
            return;
        }
        self.tray_state = status;
        if let Some(tray) = &self.tray {
            if let Ok(icon) = render_tray_icon(status) {
                let _ = tray.set_icon(Some(icon));
            }
        }
    }

    fn quit_app(&mut self) {
        self.quit = true;
        if let Some(rec) = self.mic_test_recorder.take() {
            let _ = rec.stop();
        }
        if let Some(rec) = self.recorder.take() {
            rec.finish_stream();
        }
        self.widget.shutdown();
        self.egui_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn poll_show_event(&mut self) {
        if self.show_flag.swap(false, Ordering::SeqCst) {
            self.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Visible(true));
            self.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            self.egui_ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    fn poll_hotkey(&mut self) {
        while let Ok(action) = self.hotkey_rx.try_recv() {
            match (action, self.status) {
                (HotkeyAction::Toggle, Status::Idle) => {
                    self.start_recording(self.config.auto_paste);
                }
                (HotkeyAction::Start, Status::Idle) => {
                    self.start_recording(self.config.auto_paste);
                }
                (HotkeyAction::Toggle | HotkeyAction::Stop, Status::Recording) => {
                    self.stop_recording();
                }
                _ => {}
            }
        }
    }

    fn poll_widget(&mut self) {
        while let Ok(ev) = self.widget_rx.try_recv() {
            match ev {
                WidgetEvent::Toggle => match self.status {
                    Status::Idle => {
                        // Our Win32 layered widget uses WS_EX_NOACTIVATE, so clicking it
                        // preserves focus in the user's target app!
                        let insert = self.config.widget_inserts && self.config.auto_paste;
                        self.start_recording(insert);
                    }
                    Status::Recording => self.stop_recording(),
                    _ => {}
                },
                WidgetEvent::Cancel => self.cancel_recording(),
                WidgetEvent::OpenDashboard => {
                    self.show_flag.store(true, Ordering::SeqCst);
                    self.poll_show_event();
                }
                WidgetEvent::Hide => {
                    self.config.show_widget = false;
                    self.config.save();
                }
                WidgetEvent::Moved(center) => {
                    self.config.widget_center_px = Some(center);
                    self.config.save();
                }
                WidgetEvent::Quit => self.quit_app(),
            }
        }
    }

    fn poll_live(&mut self) {
        if let Some(rx) = &self.live_prev {
            while let Ok(preview) = rx.try_recv() {
                self.preview_text = preview;
            }
        }
    }

    fn poll_results(&mut self) {
        while let Ok(outcome) = self.result_rx.try_recv() {
            // Ignore stale outcomes from a previously cancelled take.
            if outcome.take_id != self.active_take_id {
                eprintln!("[wispr] dropped stale outcome take_id={} active={}", outcome.take_id, self.active_take_id);
                continue;
            }
            self.live_prev = None;
            self.preview_text.clear();
            self.status = Status::Idle;
            self.update_tray_icon(Status::Idle);

            match outcome.result {
                Ok(text) if !text.trim().is_empty() => {
                    let text = text.trim().to_owned();
                    eprintln!("[wispr] transcript ({:.2}s, insert={}): {text}", outcome.elapsed, outcome.insert);
                    let should_insert = outcome.insert && self.config.auto_paste;
                    if should_insert {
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
                        if target_active || ours || outcome.target.is_none() {
                            let res = if self.config.fast_paste {
                                inject::paste_text_ex(&text, self.config.restore_clipboard)
                            } else {
                                inject::type_text(&text)
                            };
                            if let Err(err) = res {
                                self.error = Some(format!("Could not insert text: {err:#}"));
                            }
                        }
                    }
                    if self.config.copy_to_clipboard && !self.config.restore_clipboard {
                        // Fast paste already leaves the text on the clipboard when restore is off.
                        if !should_insert || !self.config.fast_paste {
                            let _ = inject::copy_to_clipboard(&text);
                        }
                    }

                    let id = history::next_id(&self.history);
                    self.history.insert(
                        0,
                        HistoryItem {
                            id,
                            text,
                            elapsed: outcome.elapsed,
                            at: SystemTime::now(),
                            model: self.model_name.clone(),
                        },
                    );
                    self.history.truncate(history::MAX_HISTORY);
                    history::save_history(&self.history);

                    if self.config.sound_cues {
                        audio::play_cue(CueKind::Done);
                    }
                    self.widget.set_phase(WidgetPhase::Done, None);
                    self.set_toast(format!("Transcribed in {:.1}s", outcome.elapsed));
                }
                Ok(_) => {
                    eprintln!("[wispr] transcript empty (no speech detected)");
                    self.widget.set_phase(WidgetPhase::Idle, None);
                    self.set_toast("No speech detected");
                }
                Err(err) => {
                    eprintln!("[wispr] transcript error: {err:#}");
                    self.error = Some(format!("Transcription failed: {err:#}"));
                    self.widget.set_phase(WidgetPhase::Error, None);
                }
            }
        }
    }

    fn poll_model_load(&mut self) {
        if let Some(rx) = &self.model_load_rx {
            if let Ok(outcome) = rx.try_recv() {
                self.model_loading = false;
                self.model_load_rx = None;
                match outcome.result {
                    Ok(t) => {
                        self.model_name = t.model_name().to_owned();
                        self.engine_kind = t.engine_kind();
                        self.has_vad = t.has_vad();
                        self.supports_streaming = t.supports_streaming();
                        self.config.model_path =
                            Some(t.model_path().to_string_lossy().into_owned());
                        self.config.save();
                        self.transcriber = Arc::new(t);
                        self.set_toast(format!("Loaded {}", self.model_name));
                    }
                    Err(err) => {
                        self.error = Some(format!("Failed to load model: {err:#}"));
                    }
                }
            }
        }
    }

    fn poll_tray(&mut self) {
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id == self.open_id {
                self.show_flag.store(true, Ordering::SeqCst);
                self.poll_show_event();
            } else if event.id == self.toggle_id {
                match self.status {
                    Status::Idle => self.start_recording(self.config.auto_paste),
                    Status::Recording => self.stop_recording(),
                    _ => {}
                }
            } else if event.id == self.pill_id {
                self.set_show_widget(!self.config.show_widget);
            } else if event.id == self.quit_id {
                self.quit_app();
            }
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if matches!(
                event,
                TrayIconEvent::DoubleClick {
                    button: tray_icon::MouseButton::Left,
                    ..
                } | TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                }
            ) {
                self.show_flag.store(true, Ordering::SeqCst);
                self.poll_show_event();
            }
        }
    }

    fn tick_levels(&mut self) {
        if self.status == Status::Recording {
            if let Some(pipe) = &self.active_pipe {
                let target = pipe.level();
                self.level = self.level * 0.45 + target * 0.55;
                self.levels.push_back(self.level);
                if self.levels.len() > 48 {
                    self.levels.pop_front();
                }
            }
        }
        if let Some(rec) = &self.mic_test_recorder {
            let target = rec.level();
            self.mic_test_level = self.mic_test_level * 0.4 + target * 0.6;
        }
    }

    fn handle_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit {
            // Hide cleanly to tray — no Visible(true) flicker hack needed because
            // single-instance activation uses our named event instead of FindWindow!
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }

    pub fn is_mic_testing(&self) -> bool {
        self.mic_test_recorder.is_some()
    }
}

impl eframe::App for DesktopApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_show_event();
        self.poll_hotkey();
        self.poll_widget();
        self.poll_live();
        self.poll_results();
        self.poll_model_load();
        self.poll_tray();
        self.tick_levels();
        self.handle_close(ctx);

        // Only repaint actively when something is actually moving! (0% CPU when idle!)
        if self.status == Status::Recording
            || self.status == Status::Transcribing
            || self.mic_test_recorder.is_some()
            || self.model_loading
        {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        if let Some((_, at)) = &self.toast {
            if at.elapsed() < Duration::from_secs(3) {
                ctx.request_repaint_after(Duration::from_millis(120));
            } else {
                self.toast = None;
            }
        }
        if let Some((_, at)) = &self.copied_id {
            if at.elapsed() < Duration::from_millis(1600) {
                ctx.request_repaint_after(Duration::from_millis(150));
            } else {
                self.copied_id = None;
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui::dashboard(ui, self);
    }
}

fn hotkey_watcher(
    tx: Sender<HotkeyAction>,
    cfg: Arc<Mutex<HotkeyConfig>>,
    ctx: egui::Context,
) {
    let mut detector = HotkeyDetector::default();
    loop {
        if let Ok(hc) = cfg.lock() {
            detector.set_config(hc.preset, hc.mode);
        }
        if let Some(action) = detector.poll() {
            let _ = tx.send(action);
            ctx.request_repaint();
        }
        std::thread::sleep(Duration::from_millis(12));
    }
}

#[cfg(windows)]
fn watch_show_event(flag: Arc<AtomicBool>, ctx: egui::Context) {
    use windows::{
        core::w,
        Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE},
    };
    unsafe {
        let Ok(ev) = CreateEventW(None, false, false, w!("Local\\wispr-local-show")) else {
            return;
        };
        loop {
            let res = WaitForSingleObject(ev, INFINITE);
            if res.0 == 0 {
                flag.store(true, Ordering::SeqCst);
                ctx.request_repaint();
            } else {
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
}

#[cfg(not(windows))]
fn watch_show_event(_flag: Arc<AtomicBool>, _ctx: egui::Context) {}

/// Generate crisp state-reactive 32×32 tray icons (Idle cobalt, Recording coral,
/// Working amber) with anti-aliased waveform bars — zero blurry scaling!
fn render_tray_icon(status: Status) -> Result<tray_icon::Icon> {
    const S: usize = 32;
    let mut rgba = vec![0u8; S * S * 4];
    let accent: [u8; 3] = match status {
        Status::Idle => [79, 140, 255],        // Cobalt
        Status::Recording => [255, 90, 95],    // Coral
        Status::Transcribing => [245, 183, 66],// Amber
    };
    let bg: [u8; 3] = [18, 22, 30];
    let bar_h = [0.22f32, 0.44, 0.56, 0.40, 0.22];

    for y in 0..S {
        for x in 0..S {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let cx = 16.0;
            let cy = 16.0;
            let hw = 14.0;
            let hh = 14.0;
            let r = 7.0;
            let qx = (fx - cx).abs() - hw + r;
            let qy = (fy - cy).abs() - hh + r;
            let sd = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
            let a = (1.0 - ((sd + 0.5) / 1.0).clamp(0.0, 1.0)).clamp(0.0, 1.0);
            if a <= 0.0 {
                continue;
            }
            let mut rgb = bg;
            // Subtle rim.
            if (sd + 0.7).abs() < 0.9 {
                rgb = [
                    (bg[0] as f32 * 0.65 + accent[0] as f32 * 0.35) as u8,
                    (bg[1] as f32 * 0.65 + accent[1] as f32 * 0.35) as u8,
                    (bg[2] as f32 * 0.65 + accent[2] as f32 * 0.35) as u8,
                ];
            }
            // Waveform bars.
            for (i, hf) in bar_h.iter().enumerate() {
                let bx = cx + (i as f32 - 2.0) * 4.4;
                let bh = 16.0 * hf;
                let bqx = (fx - bx).abs() - 1.25 + 1.25;
                let bqy = (fy - cy).abs() - bh + 1.25;
                let bsd = (bqx.max(0.0).powi(2) + bqy.max(0.0).powi(2)).sqrt()
                    + bqx.max(bqy).min(0.0)
                    - 1.25;
                let ba = (1.0 - ((bsd + 0.5) / 1.0).clamp(0.0, 1.0)).clamp(0.0, 1.0);
                if ba > 0.0 {
                    let fg = if i == 2 || status != Status::Idle {
                        accent
                    } else {
                        [240, 244, 250]
                    };
                    rgb = [
                        (rgb[0] as f32 * (1.0 - ba) + fg[0] as f32 * ba) as u8,
                        (rgb[1] as f32 * (1.0 - ba) + fg[1] as f32 * ba) as u8,
                        (rgb[2] as f32 * (1.0 - ba) + fg[2] as f32 * ba) as u8,
                    ];
                }
            }
            let idx = (y * S + x) * 4;
            rgba[idx] = rgb[0];
            rgba[idx + 1] = rgb[1];
            rgba[idx + 2] = rgb[2];
            rgba[idx + 3] = (a * 255.0) as u8;
        }
    }
    tray_icon::Icon::from_rgba(rgba, S as u32, S as u32).context("invalid tray icon")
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
            rgba: vec![79, 140, 255, 255].repeat(32 * 32),
            width: 32,
            height: 32,
        },
    }
}
