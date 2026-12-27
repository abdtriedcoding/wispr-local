use std::time::Instant;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Layout, Margin, Pos2, Rect, RichText, Sense,
    Stroke, StrokeKind, Ui, Vec2,
};

use super::{
    theme::{self, Palette},
    DesktopApp, Status, Tab,
};
use crate::{
    config::{HotkeyPreset, ThemeMode, TriggerMode},
    dictionary::{apply_dictionary, DictionaryRule},
    history::{self, HistoryItem},
};

pub fn dashboard(ui: &mut Ui, app: &mut DesktopApp) {
    let p = Palette::for_mode(app.config.theme);
    let ctx = ui.ctx().clone();

    // Handle drag-and-drop WAV files anywhere on the dashboard.
    let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
        i.raw
            .dropped_files
            .iter()
            .map(|file| file.path().to_path_buf())
            .collect()
    });
    for path in dropped {
        app.transcribe_file(&path);
    }

    // Two-column layout: slim left navigation rail + main workspace.
    egui::Panel::left("wispr-sidebar")
        .exact_size(168.0)
        .resizable(false)
        .frame(
            egui::Frame::NONE
                .fill(p.sidebar)
                .inner_margin(Margin::symmetric(12, 16))
                .stroke(Stroke::new(1.0, p.border)),
        )
        .show(ui, |ui| sidebar(ui, app, &p));

    egui::CentralPanel::default()
        .frame(
            egui::Frame::NONE
                .fill(p.bg)
                .inner_margin(Margin::symmetric(24, 18)),
        )
        .show(ui, |ui| {
            if app.error.is_some() {
                error_banner(ui, app, &p);
                ui.add_space(12.0);
            }
            match app.tab {
                Tab::Studio => studio_view(ui, app, &p),
                Tab::History => history_view(ui, app, &p),
                Tab::Dictionary => dictionary_view(ui, app, &p),
                Tab::Settings => settings_view(ui, app, &p),
            }
        });

    toast(&ctx, app, &p);
    drop_overlay(&ctx, &p);
}

// ---------------------------------------------------------------------------
// Sidebar Navigation
// ---------------------------------------------------------------------------

fn sidebar(ui: &mut Ui, app: &mut DesktopApp, p: &Palette) {
    // Brand header.
    ui.horizontal(|ui| {
        let (mark, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
        theme::paint_brand_mark(ui.painter(), mark, p.accent);
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(
                RichText::new("Wispr Local")
                    .font(theme::bold(14.5))
                    .color(p.text),
            );
            ui.label(
                RichText::new("Offline voice")
                    .font(theme::body(10.5))
                    .color(p.text_faint),
            );
        });
    });

    ui.add_space(22.0);

    // Nav items.
    let items = [
        (Tab::Studio, "Studio", None),
        (
            Tab::History,
            "History",
            if app.history.is_empty() {
                None
            } else {
                Some(app.history.len())
            },
        ),
        (
            Tab::Dictionary,
            "Dictionary",
            if app.dictionary.is_empty() {
                None
            } else {
                Some(app.dictionary.len())
            },
        ),
        (Tab::Settings, "Settings", None),
    ];

    for (tab, label, count) in items {
        let active = app.tab == tab;
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
        let bg = if active {
            p.surface_hover
        } else if resp.hovered() {
            p.surface_hover.gamma_multiply(0.55)
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
        if active {
            let bar = Rect::from_center_size(
                Pos2::new(rect.left() + 3.0, rect.center().y),
                Vec2::new(3.0, 16.0),
            );
            ui.painter()
                .rect_filled(bar, CornerRadius::same(2), p.accent);
        }
        let icon_color = if active { p.accent } else { p.text_faint };
        paint_nav_icon(ui.painter(), Pos2::new(rect.left() + 19.0, rect.center().y), tab, icon_color);
        theme::paint_text(
            ui.painter(),
            Pos2::new(rect.left() + 36.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            if active {
                theme::bold(13.0)
            } else {
                theme::body(13.0)
            },
            if active { p.text } else { p.text_muted },
        );
        if let Some(n) = count {
            theme::paint_text(
                ui.painter(),
                Pos2::new(rect.right() - 10.0, rect.center().y),
                Align2::RIGHT_CENTER,
                n.to_string(),
                theme::mono(10.5),
                p.text_faint,
            );
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            app.tab = tab;
        }
        ui.add_space(2.0);
    }

    // Bottom engine status block.
    ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
        let (card, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.0), Sense::hover());
        ui.painter()
            .rect_filled(card, CornerRadius::same(10), p.surface);
        ui.painter().rect_stroke(
            card.shrink(0.5),
            CornerRadius::same(10),
            Stroke::new(1.0, p.border),
            StrokeKind::Inside,
        );
        let dot_col = if app.model_loading {
            p.amber
        } else {
            match app.status {
                Status::Idle => p.ok,
                Status::Recording => p.live,
                Status::Transcribing => p.amber,
            }
        };
        let dot_pos = Pos2::new(card.left() + 14.0, card.top() + 19.0);
        ui.painter().circle_filled(dot_pos, 3.5, dot_col);
        ui.painter()
            .circle_filled(dot_pos, 7.0, dot_col.gamma_multiply(0.18));
        let engine_label = if app.model_loading {
            "Loading model…"
        } else {
            app.engine_kind.label()
        };
        theme::paint_text(
            ui.painter(),
            Pos2::new(card.left() + 26.0, card.top() + 19.0),
            Align2::LEFT_CENTER,
            engine_label,
            theme::bold(12.0),
            p.text,
        );
        let sub = match (app.has_vad, app.supports_streaming) {
            (true, true) => "Streaming · VAD · Local",
            (true, false) => "Batch · VAD · Local",
            (false, true) => "Streaming · Local",
            (false, false) => "Batch · Local",
        };
        theme::paint_text(
            ui.painter(),
            Pos2::new(card.left() + 14.0, card.top() + 38.0),
            Align2::LEFT_CENTER,
            sub,
            theme::body(10.5),
            p.text_faint,
        );
    });
}

fn paint_nav_icon(painter: &egui::Painter, c: Pos2, tab: Tab, color: Color32) {
    let s = Stroke::new(1.4, color);
    match tab {
        Tab::Studio => {
            theme::paint_mic_icon(painter, c, 14.0, color);
        }
        Tab::History => {
            painter.circle_stroke(c, 5.5, s);
            painter.line_segment([c, c + Vec2::new(0.0, -3.0)], s);
            painter.line_segment([c, c + Vec2::new(2.5, 1.5)], s);
        }
        Tab::Dictionary => {
            let r = Rect::from_center_size(c, Vec2::new(10.0, 11.5));
            painter.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Middle);
            painter.line_segment(
                [Pos2::new(r.left() + 2.5, r.top() + 4.0), Pos2::new(r.right() - 2.5, r.top() + 4.0)],
                s,
            );
            painter.line_segment(
                [Pos2::new(r.left() + 2.5, r.top() + 7.5), Pos2::new(r.right() - 2.5, r.top() + 7.5)],
                s,
            );
        }
        Tab::Settings => {
            painter.line_segment([c + Vec2::new(-5.5, -3.0), c + Vec2::new(5.5, -3.0)], s);
            painter.line_segment([c + Vec2::new(-5.5, 3.0), c + Vec2::new(5.5, 3.0)], s);
            painter.circle_filled(c + Vec2::new(-2.0, -3.0), 2.0, color);
            painter.circle_filled(c + Vec2::new(2.0, 3.0), 2.0, color);
        }
    }
}

// ---------------------------------------------------------------------------
// Error banner
// ---------------------------------------------------------------------------

fn error_banner(ui: &mut Ui, app: &mut DesktopApp, p: &Palette) {
    let Some(msg) = app.error.clone() else {
        return;
    };
    egui::Frame::NONE
        .fill(p.danger_bg)
        .stroke(Stroke::new(1.0, p.danger_border))
        .corner_radius(10)
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("●").color(p.live).font(theme::body(12.0)));
                ui.label(RichText::new(msg).color(p.text).font(theme::body(12.5)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Dismiss").color(p.text_muted).font(theme::body(11.5)))
                                .frame(false),
                        )
                        .clicked()
                    {
                        app.error = None;
                    }
                });
            });
        });
}

// ---------------------------------------------------------------------------
// Tab 1: Studio (Home)
// ---------------------------------------------------------------------------

fn studio_view(ui: &mut Ui, app: &mut DesktopApp, p: &Palette) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Header row.
            ui.horizontal(|ui| {
                ui.label(RichText::new("Studio").font(theme::bold(20.0)).color(p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (status_txt, status_col, status_bg) = if app.model_loading {
                        ("Loading…", p.amber, p.amber_soft)
                    } else {
                        match app.status {
                            Status::Idle => ("Ready", p.ok, p.ok_soft),
                            Status::Recording => ("Listening", p.live, p.live_soft),
                            Status::Transcribing => ("Working", p.amber, p.amber_soft),
                        }
                    };
                    egui::Frame::NONE
                        .fill(status_bg)
                        .stroke(Stroke::new(1.0, status_col.gamma_multiply(0.4)))
                        .corner_radius(12)
                        .inner_margin(Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (d, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                                ui.painter().circle_filled(d.center(), 3.0, status_col);
                                ui.label(
                                    RichText::new(status_txt)
                                        .font(theme::body(11.5))
                                        .color(status_col),
                                );
                            });
                        });
                });
            });

            ui.add_space(16.0);
            voice_stage(ui, app, p);
            ui.add_space(16.0);
            stats_strip(ui, app, p);
            ui.add_space(20.0);

            // Recent transcripts header.
            ui.horizontal(|ui| {
                ui.label(RichText::new("Recent").font(theme::bold(14.5)).color(p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !app.history.is_empty()
                        && ui
                            .add(
                                egui::Button::new(
                                    RichText::new("View all")
                                        .font(theme::body(12.0))
                                        .color(p.accent),
                                )
                                .frame(false),
                            )
                            .clicked()
                    {
                        app.tab = Tab::History;
                    }
                });
            });
            ui.add_space(6.0);

            if app.history.is_empty() {
                empty_card(
                    ui,
                    p,
                    "No dictations yet",
                    &format!(
                        "Tap {} anywhere, click the mic above, or drop a WAV file here.",
                        app.config.hotkey_preset.label()
                    ),
                );
            } else {
                let ids: Vec<u64> = app.history.iter().take(5).map(|i| i.id).collect();
                for id in ids {
                    if let Some(item) = app.history.iter().find(|i| i.id == id).cloned() {
                        transcript_card(ui, app, &item, p, false);
                        ui.add_space(8.0);
                    }
                }
            }
            ui.add_space(10.0);
        });
}

fn voice_stage(ui: &mut Ui, app: &mut DesktopApp, p: &Palette) {
    let time = ui.input(|i| i.time) as f32;
    let recording = app.status == Status::Recording;
    let working = app.status == Status::Transcribing;
    let border_col = if recording {
        p.live.gamma_multiply(0.65)
    } else if working {
        p.amber.gamma_multiply(0.55)
    } else {
        p.stage_border
    };

    egui::Frame::NONE
        .fill(p.stage_bg)
        .stroke(Stroke::new(1.0, border_col))
        .corner_radius(14)
        .inner_margin(Margin::symmetric(20, 18))
        .show(ui, |ui| {
            // Top bar: hotkey caps left, quick toggles right.
            ui.horizontal(|ui| {
                let keys = app.config.hotkey_preset.keys();
                let (krect, _) = ui.allocate_exact_size(Vec2::new(220.0, 24.0), Sense::hover());
                let mut x = krect.left();
                for (i, label) in keys.iter().enumerate() {
                    if i > 0 {
                        theme::paint_text(
                            ui.painter(),
                            Pos2::new(x + 2.0, krect.center().y),
                            Align2::LEFT_CENTER,
                            "+",
                            theme::mono(10.5),
                            p.text_faint,
                        );
                        x += 13.0;
                    }
                    x += theme::paint_keycap(ui.painter(), p, label, x, krect.center().y, recording);
                    x += 4.0;
                }
                let mode_hint = match app.config.trigger_mode {
                    TriggerMode::Toggle => "tap",
                    TriggerMode::Hold => "hold",
                };
                theme::paint_text(
                    ui.painter(),
                    Pos2::new(x + 4.0, krect.center().y),
                    Align2::LEFT_CENTER,
                    mode_hint,
                    theme::body(11.0),
                    p.text_faint,
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::pill_chip(ui, p, "Pill", app.config.show_widget, p.accent).clicked() {
                        app.set_show_widget(!app.config.show_widget);
                    }
                    if theme::pill_chip(ui, p, "Auto-paste", app.config.auto_paste, p.accent).clicked() {
                        app.config.auto_paste = !app.config.auto_paste;
                        app.config.save();
                    }
                });
            });

            ui.add_space(14.0);

            // Live waveform area.
            let wave_h = 46.0;
            let (wave_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), wave_h), Sense::hover());
            draw_waveform(ui.painter(), wave_rect, app, p, time);

            ui.add_space(14.0);

            // Bottom row: headline / live captions + action buttons.
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    let max_w = (ui.available_width() - 130.0).max(120.0);
                    ui.set_max_width(max_w);
                    match app.status {
                        Status::Idle => {
                            ui.label(
                                RichText::new(if app.model_loading {
                                    "Loading speech model…"
                                } else {
                                    "Ready to dictate"
                                })
                                .font(theme::bold(17.5))
                                .color(p.text),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "Press {} anywhere or click the mic. Audio never leaves this PC.",
                                    app.config.hotkey_preset.label()
                                ))
                                .font(theme::body(12.0))
                                .color(p.text_muted),
                            );
                        }
                        Status::Recording => {
                            let secs = app
                                .recording_started
                                .map(|s| s.elapsed().as_secs_f32())
                                .unwrap_or(0.0);
                            ui.label(
                                RichText::new(format_timer(secs))
                                    .font(theme::mono(20.0))
                                    .color(p.live),
                            );
                            let caption = if app.preview_text.trim().is_empty() {
                                "Listening… speak naturally.".to_owned()
                            } else {
                                let t = app.preview_text.trim();
                                let skip = t.chars().count().saturating_sub(140);
                                if skip > 0 {
                                    format!("…{}", t.chars().skip(skip).collect::<String>())
                                } else {
                                    t.to_owned()
                                }
                            };
                            ui.label(RichText::new(caption).font(theme::body(12.5)).color(p.text_muted));
                        }
                        Status::Transcribing => {
                            ui.label(
                                RichText::new("Finalizing transcript…")
                                    .font(theme::bold(17.0))
                                    .color(p.amber),
                            );
                            ui.label(
                                RichText::new("Running offline on your CPU.")
                                    .font(theme::body(12.0))
                                    .color(p.text_muted),
                            );
                        }
                    }
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // Main circular mic / stop button.
                    let (btn_rect, resp) =
                        ui.allocate_exact_size(Vec2::splat(48.0), Sense::click());
                    let bg = if recording {
                        p.live
                    } else if working || app.model_loading {
                        p.surface_hover
                    } else {
                        p.accent
                    };
                    let fill = if resp.hovered() && !working && !app.model_loading {
                        bg.linear_multiply(1.12)
                    } else {
                        bg
                    };
                    if recording {
                        let pulse = (time * 1.4).fract();
                        ui.painter().circle_stroke(
                            btn_rect.center(),
                            24.0 + pulse * 10.0,
                            Stroke::new(1.5, p.live.gamma_multiply(0.45 * (1.0 - pulse))),
                        );
                    }
                    ui.painter().circle_filled(btn_rect.center(), 24.0, fill);
                    if working || app.model_loading {
                        theme::paint_spinner(ui.painter(), btn_rect.center(), 10.0, time, p.amber);
                    } else if recording {
                        ui.painter().rect_filled(
                            Rect::from_center_size(btn_rect.center(), Vec2::splat(14.0)),
                            CornerRadius::same(3),
                            p.on_accent,
                        );
                    } else {
                        theme::paint_mic_icon(ui.painter(), btn_rect.center(), 22.0, p.on_accent);
                    }
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        match app.status {
                            Status::Idle => app.start_recording(false),
                            Status::Recording => app.stop_recording(),
                            Status::Transcribing => {}
                        }
                    }

                    // Cancel button appears cleanly while recording, spaced clear of pulse ring.
                    if recording {
                        ui.add_space(12.0);
                        let (c_rect, c_resp) =
                            ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                        ui.painter().circle_filled(
                            c_rect.center(),
                            17.0,
                            if c_resp.hovered() {
                                p.live_soft
                            } else {
                                p.surface_hover
                            },
                        );
                        ui.painter().circle_stroke(
                            c_rect.center(),
                            16.5,
                            Stroke::new(1.0, p.border_strong),
                        );
                        let arm = 4.5;
                        let st = Stroke::new(
                            1.8,
                            if c_resp.hovered() { p.live } else { p.text_muted },
                        );
                        ui.painter().line_segment(
                            [c_rect.center() + Vec2::new(-arm, -arm), c_rect.center() + Vec2::new(arm, arm)],
                            st,
                        );
                        ui.painter().line_segment(
                            [c_rect.center() + Vec2::new(arm, -arm), c_rect.center() + Vec2::new(-arm, arm)],
                            st,
                        );
                        if c_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if c_resp.on_hover_text("Discard recording").clicked() {
                            app.cancel_recording();
                        }
                    }
                });
            });
        });
}

fn draw_waveform(painter: &egui::Painter, rect: Rect, app: &DesktopApp, p: &Palette, time: f32) {
    let bars = ((rect.width() / 9.0) as usize).clamp(24, 68);
    let gap = 4.0;
    let bw = ((rect.width() - gap * (bars - 1) as f32) / bars as f32).clamp(2.5, 4.0);
    let total = bars as f32 * bw + (bars - 1) as f32 * gap;
    let x0 = rect.center().x - total * 0.5;
    let recording = app.status == Status::Recording;
    let working = app.status == Status::Transcribing;

    for i in 0..bars {
        let phase = i as f32 / bars.max(1) as f32;
        let center_bias = 1.0 - (phase - 0.5).abs() * 0.55;
        let (amp, col) = if recording {
            let idx = ((phase * (app.levels.len().saturating_sub(1)) as f32) as usize)
                .min(app.levels.len().saturating_sub(1));
            let lvl = app.levels.get(idx).copied().unwrap_or(0.0);
            let wobble = 0.78 + 0.22 * (time * 5.0 + i as f32 * 0.55).sin();
            (
                (0.14 + lvl * 0.86) * wobble * center_bias,
                theme::lerp_color(p.text_muted, p.live, (lvl * 1.4).clamp(0.25, 1.0)),
            )
        } else if working {
            let scan = (time * 0.75).fract();
            let dist = (phase - scan).abs();
            let a = (0.16 + 0.65 * (-(dist * dist * 48.0)).exp()) * center_bias;
            (a, theme::lerp_color(p.border_strong, p.amber, a))
        } else {
            // Refined resting acoustic envelope — calm, musical, never flat dots.
            let bell = (phase * std::f32::consts::PI).sin();
            let shape = 0.22 + 0.78 * (phase * 15.0 + 0.4).sin().abs();
            let rest = 0.14 + bell * shape * 0.46;
            (rest, theme::lerp_color(p.border_strong, p.accent.gamma_multiply(0.55), bell * 0.45))
        };
        let h = (amp * rect.height()).clamp(3.0, rect.height());
        let x = x0 + i as f32 * (bw + gap) + bw * 0.5;
        painter.rect_filled(
            Rect::from_center_size(Pos2::new(x, rect.center().y), Vec2::new(bw, h)),
            CornerRadius::same((bw * 0.5).ceil() as u8),
            col,
        );
    }
}

fn stats_strip(ui: &mut Ui, app: &DesktopApp, p: &Palette) {
    let stats = history::today_stats(&app.history);
    let avg = if stats.avg_elapsed > 0.0 {
        format!("{:.1}s", stats.avg_elapsed)
    } else {
        "—".to_owned()
    };
    ui.columns(3, |cols| {
        stat_cell(&mut cols[0], p, "Today", &stats.count.to_string(), "dictations");
        stat_cell(&mut cols[1], p, "Words", &stats.words.to_string(), "spoken today");
        stat_cell(&mut cols[2], p, "Avg speed", &avg, "per take");
    });
}

fn stat_cell(ui: &mut Ui, p: &Palette, label: &str, value: &str, sub: &str) {
    egui::Frame::NONE
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(10)
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(label).font(theme::body(11.0)).color(p.text_faint));
            ui.horizontal(|ui| {
                ui.label(RichText::new(value).font(theme::bold(17.0)).color(p.text));
                ui.label(RichText::new(sub).font(theme::body(11.0)).color(p.text_muted));
            });
        });
}

// ---------------------------------------------------------------------------
// Shared Transcript Card (readable, expandable, copyable, deletable!)
// ---------------------------------------------------------------------------

fn transcript_card(ui: &mut Ui, app: &mut DesktopApp, item: &HistoryItem, p: &Palette, show_clock: bool) {
    let expanded = app.expanded_ids.contains(&item.id);
    let is_long = item.text.len() > 220;
    let just_copied = app
        .copied_id
        .map(|(cid, at)| cid == item.id && at.elapsed().as_secs_f32() < 1.5)
        .unwrap_or(false);

    egui::Frame::NONE
        .fill(p.surface)
        .stroke(Stroke::new(1.0, if just_copied { p.ok.gamma_multiply(0.6) } else { p.border }))
        .corner_radius(10)
        .inner_margin(Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Meta row.
            ui.horizontal(|ui| {
                let time_label = if show_clock {
                    history::format_clock_time(item.at)
                } else {
                    history::relative_time(item.at)
                };
                ui.label(RichText::new(time_label).font(theme::mono(10.5)).color(p.text_faint));
                ui.label(RichText::new("•").font(theme::body(10.0)).color(p.border_strong));
                ui.label(
                    RichText::new(format!("{:.1}s", item.elapsed))
                        .font(theme::mono(10.5))
                        .color(p.text_faint),
                );
                ui.label(RichText::new("•").font(theme::body(10.0)).color(p.border_strong));
                let wc = item.word_count();
                ui.label(
                    RichText::new(format!("{wc} {}", if wc == 1 { "word" } else { "words" }))
                        .font(theme::body(11.0))
                        .color(p.text_faint),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // Delete button.
                    let (d_rect, d_resp) =
                        ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                    if d_resp.hovered() {
                        ui.painter()
                            .rect_filled(d_rect, CornerRadius::same(6), p.live_soft);
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    theme::paint_trash_icon(
                        ui.painter(),
                        d_rect.center(),
                        14.0,
                        if d_resp.hovered() { p.live } else { p.text_faint },
                    );
                    if d_resp.on_hover_text("Delete").clicked() {
                        app.delete_item(item.id);
                    }

                    // Copy button.
                    let (c_rect, c_resp) =
                        ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                    if c_resp.hovered() || just_copied {
                        ui.painter().rect_filled(
                            c_rect,
                            CornerRadius::same(6),
                            if just_copied { p.ok_soft } else { p.surface_hover },
                        );
                    }
                    if c_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if just_copied {
                        theme::paint_check_icon(ui.painter(), c_rect.center(), 13.0, p.ok);
                    } else {
                        theme::paint_copy_icon(
                            ui.painter(),
                            c_rect.center(),
                            15.0,
                            if c_resp.hovered() { p.text } else { p.text_muted },
                            if c_resp.hovered() { p.surface_hover } else { p.surface },
                        );
                    }
                    if c_resp.on_hover_text("Copy transcript").clicked() {
                        app.copy_item(item.id, &item.text);
                    }
                });
            });

            ui.add_space(6.0);

            // Readable wrapped text — never smeared or harshly clipped!
            let display_text = if is_long && !expanded {
                let mut truncated: String = item.text.chars().take(220).collect();
                if let Some(sp) = truncated.rfind(' ') {
                    truncated.truncate(sp);
                }
                truncated.push('…');
                truncated
            } else {
                item.text.clone()
            };
            ui.label(RichText::new(display_text).font(theme::body(13.0)).color(p.text));

            if is_long {
                ui.add_space(2.0);
                let toggle_lbl = if expanded { "Show less" } else { "Show full text" };
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(toggle_lbl)
                                .font(theme::body(11.5))
                                .color(p.accent),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    if expanded {
                        app.expanded_ids.remove(&item.id);
                    } else {
                        app.expanded_ids.insert(item.id);
                    }
                }
            }
        });
}

// ---------------------------------------------------------------------------
// Tab 2: History (Search, Date Groups, Export, Safe Clear)
// ---------------------------------------------------------------------------

fn history_view(ui: &mut Ui, app: &mut DesktopApp, p: &Palette) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("History").font(theme::bold(20.0)).color(p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !app.history.is_empty() {
                if app.confirm_clear_history {
                    if ui
                        .button(RichText::new("Confirm clear").color(p.live))
                        .clicked()
                    {
                        app.clear_history();
                    }
                    if ui.button("Cancel").clicked() {
                        app.confirm_clear_history = false;
                    }
                } else if ui.button("Clear all").clicked() {
                    app.confirm_clear_history = true;
                }
                if ui.button("Export .txt").clicked() {
                    app.export_history();
                }
            }
        });
    });

    ui.add_space(12.0);

    // Search bar.
    ui.add(
        egui::TextEdit::singleline(&mut app.history_search)
            .hint_text("Search transcripts…")
            .desired_width(f32::INFINITY)
            .margin(Margin::symmetric(12, 8)),
    );
    ui.add_space(12.0);

    let query = app.history_search.trim().to_lowercase();
    let filtered: Vec<HistoryItem> = app
        .history
        .iter()
        .filter(|i| query.is_empty() || i.text.to_lowercase().contains(&query))
        .cloned()
        .collect();

    if filtered.is_empty() {
        empty_card(
            ui,
            p,
            if query.is_empty() {
                "No transcripts saved"
            } else {
                "No matches found"
            },
            if query.is_empty() {
                "Your local dictations will appear here automatically."
            } else {
                "Try a different keyword or clear the search box."
            },
        );
        return;
    }

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut last_bucket = "";
            for item in &filtered {
                let b = history::bucket_label(item.at);
                if b != last_bucket {
                    if !last_bucket.is_empty() {
                        ui.add_space(10.0);
                    }
                    ui.label(RichText::new(b).font(theme::bold(12.0)).color(p.text_muted));
                    ui.add_space(4.0);
                    last_bucket = b;
                }
                transcript_card(ui, app, item, p, true);
                ui.add_space(8.0);
            }
            ui.add_space(8.0);
        });
}

// ---------------------------------------------------------------------------
// Tab 3: Personal Dictionary (Live hot-reload!)
// ---------------------------------------------------------------------------

fn dictionary_view(ui: &mut Ui, app: &mut DesktopApp, p: &Palette) {
    ui.label(RichText::new("Dictionary").font(theme::bold(20.0)).color(p.text));
    ui.label(
        RichText::new("Fix names, products, and jargon automatically. Changes apply instantly.")
            .font(theme::body(12.5))
            .color(p.text_muted),
    );
    ui.add_space(14.0);

    // Add new rule card.
    egui::Frame::NONE
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Add replacement rule").font(theme::bold(12.5)).color(p.text));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut app.dict_new_from)
                        .hint_text("Heard (e.g. open code)")
                        .desired_width(180.0),
                );
                ui.label(RichText::new("→").color(p.text_faint));
                ui.add(
                    egui::TextEdit::singleline(&mut app.dict_new_to)
                        .hint_text("Spell as (e.g. OpenCode)")
                        .desired_width(180.0),
                );
                let can_add = !app.dict_new_from.trim().is_empty() && !app.dict_new_to.is_empty();
                let add_btn = egui::Button::new(
                    RichText::new("Add").color(if can_add { p.on_accent } else { p.text_faint }),
                )
                .fill(if can_add { p.accent } else { p.surface_hover });
                if ui.add_enabled(can_add, add_btn).clicked() {
                    let rule = DictionaryRule {
                        from: app.dict_new_from.trim().to_owned(),
                        to: app.dict_new_to.clone(),
                    };
                    app.dictionary.push(rule);
                    app.dict_new_from.clear();
                    app.dict_new_to.clear();
                    app.save_and_reload_dictionary();
                }
            });
        });

    ui.add_space(12.0);

    // Live tester.
    egui::Frame::NONE
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Test rules").font(theme::bold(12.5)).color(p.text));
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.dict_test_input)
                    .hint_text("Type a sample sentence to preview replacements…")
                    .desired_width(f32::INFINITY),
            );
            if !app.dict_test_input.trim().is_empty() {
                ui.add_space(6.0);
                let preview = apply_dictionary(&app.dict_test_input, &app.dictionary);
                ui.label(RichText::new(preview).font(theme::body(13.0)).color(p.accent));
            }
        });

    ui.add_space(14.0);

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if app.dictionary.is_empty() {
                empty_card(
                    ui,
                    p,
                    "No rules yet",
                    "Add terms that get misspelled, like \"wisper\" → \"Wispr\" or \"open code\" → \"OpenCode\".",
                );
                return;
            }
            let mut remove_idx: Option<usize> = None;
            for (i, rule) in app.dictionary.iter().enumerate() {
                egui::Frame::NONE
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(9)
                    .inner_margin(Margin::symmetric(14, 9))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&rule.from).font(theme::mono(12.0)).color(p.text_muted));
                            ui.label(RichText::new("→").color(p.text_faint));
                            ui.label(RichText::new(&rule.to).font(theme::bold(13.0)).color(p.text));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let (r, resp) =
                                    ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                                if resp.hovered() {
                                    ui.painter().rect_filled(r, CornerRadius::same(6), p.live_soft);
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                theme::paint_trash_icon(
                                    ui.painter(),
                                    r.center(),
                                    13.5,
                                    if resp.hovered() { p.live } else { p.text_faint },
                                );
                                if resp.clicked() {
                                    remove_idx = Some(i);
                                }
                            });
                        });
                    });
                ui.add_space(6.0);
            }
            if let Some(i) = remove_idx {
                app.dictionary.remove(i);
                app.save_and_reload_dictionary();
            }
        });
}

// ---------------------------------------------------------------------------
// Tab 4: Settings
// ---------------------------------------------------------------------------

fn settings_view(ui: &mut Ui, app: &mut DesktopApp, p: &Palette) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Settings").font(theme::bold(20.0)).color(p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button("Refresh devices").clicked() {
                app.refresh_devices();
            }
        });
    });
    ui.add_space(12.0);

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Audio section.
            settings_card(ui, p, "Microphone", |ui| {
                ui.horizontal(|ui| {
                    let selected_label = app
                        .config
                        .mic_device
                        .clone()
                        .unwrap_or_else(|| "System default".to_owned());
                    egui::ComboBox::from_id_salt("mic-select")
                        .selected_text(truncate(&selected_label, 38))
                        .width(300.0)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(app.config.mic_device.is_none(), "System default")
                                .clicked()
                            {
                                app.config.mic_device = None;
                                app.config.save();
                            }
                            for dev in &app.devices {
                                let sel = app.config.mic_device.as_deref() == Some(dev.as_str());
                                if ui.selectable_label(sel, truncate(dev, 44)).clicked() {
                                    app.config.mic_device = Some(dev.clone());
                                    app.config.save();
                                }
                            }
                        });
                    let testing = app.is_mic_testing();
                    if ui
                        .button(if testing { "Stop test" } else { "Test mic" })
                        .clicked()
                    {
                        app.toggle_mic_test();
                    }
                });
                if app.is_mic_testing() {
                    ui.add_space(6.0);
                    let (bar, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 8.0),
                        Sense::hover(),
                    );
                    ui.painter().rect_filled(bar, CornerRadius::same(4), p.surface_inset);
                    let fill_w = bar.width() * app.mic_test_level.clamp(0.0, 1.0);
                    if fill_w > 1.0 {
                        let fill = Rect::from_min_size(bar.min, Vec2::new(fill_w, bar.height()));
                        ui.painter().rect_filled(fill, CornerRadius::same(4), p.ok);
                    }
                }
            });

            ui.add_space(10.0);

            // Dictation & Hotkey section.
            settings_card(ui, p, "Dictation & hotkey", |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Global shortcut").font(theme::body(13.0)).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        egui::ComboBox::from_id_salt("hotkey-preset")
                            .selected_text(app.config.hotkey_preset.label())
                            .width(180.0)
                            .show_ui(ui, |ui| {
                                for preset in HotkeyPreset::ALL {
                                    if ui
                                        .selectable_label(
                                            app.config.hotkey_preset == preset,
                                            preset.label(),
                                        )
                                        .clicked()
                                    {
                                        app.set_hotkey(preset, app.config.trigger_mode);
                                    }
                                }
                            });
                    });
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Trigger mode").font(theme::body(13.0)).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        for mode in [TriggerMode::Hold, TriggerMode::Toggle] {
                            if theme::pill_chip(
                                ui,
                                p,
                                mode.label(),
                                app.config.trigger_mode == mode,
                                p.accent,
                            )
                            .clicked()
                            {
                                app.set_hotkey(app.config.hotkey_preset, mode);
                            }
                        }
                    });
                });

                toggle_row(ui, p, "auto-paste", "Insert transcript at cursor", "Paste straight into the focused app", &mut app.config.auto_paste.clone(), |v| {
                    app.config.auto_paste = v;
                    app.config.save();
                });
                toggle_row(ui, p, "fast-paste", "Fast paste (Ctrl+V)", "Instant on long dictations; turn off to type key-by-key", &mut app.config.fast_paste.clone(), |v| {
                    app.config.fast_paste = v;
                    app.config.save();
                });
                toggle_row(ui, p, "copy-clip", "Keep copy in clipboard", "Always save the latest transcript for easy re-pasting", &mut app.config.copy_to_clipboard.clone(), |v| {
                    app.config.copy_to_clipboard = v;
                    app.config.save();
                });
                toggle_row(ui, p, "restore-clip", "Restore previous clipboard", "Put back whatever you copied before pasting", &mut app.config.restore_clipboard.clone(), |v| {
                    app.config.restore_clipboard = v;
                    app.config.save();
                });
                toggle_row(ui, p, "sound-cues", "Subtle sound cues", "Soft chime when recording starts, stops, and finishes", &mut app.config.sound_cues.clone(), |v| {
                    app.config.sound_cues = v;
                    app.config.save();
                });
            });

            ui.add_space(10.0);

            // Floating widget section.
            settings_card(ui, p, "Floating pill", |ui| {
                let mut show = app.config.show_widget;
                if toggle_row_ret(ui, p, "show-pill", "Show floating pill", "Always-on-top native pill that never steals focus", &mut show) {
                    app.set_show_widget(show);
                }
                let mut w_ins = app.config.widget_inserts;
                if toggle_row_ret(ui, p, "pill-insert", "Pill click inserts at cursor", "Type directly into whichever app you were using", &mut w_ins) {
                    app.config.widget_inserts = w_ins;
                    app.config.save();
                }
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Lost the pill off-screen?")
                            .font(theme::body(12.5))
                            .color(p.text_muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Reset position").clicked() {
                            app.reset_widget_pos();
                        }
                    });
                });
            });

            ui.add_space(10.0);

            // Model & Appearance section.
            settings_card(ui, p, "Model & appearance", |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Theme").font(theme::body(13.0)).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        for (mode, label) in [(ThemeMode::Light, "Light"), (ThemeMode::Dark, "Dark")] {
                            if theme::pill_chip(ui, p, label, app.config.theme == mode, p.accent).clicked() {
                                app.set_theme(mode);
                            }
                        }
                    });
                });

                ui.horizontal(|ui| {
                    ui.label(RichText::new("Active model").font(theme::body(13.0)).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let models = app.available_models.clone();
                        egui::ComboBox::from_id_salt("model-select")
                            .selected_text(truncate(&app.model_name, 34))
                            .width(260.0)
                            .show_ui(ui, |ui| {
                                for m in models {
                                    let is_cur = m.name == app.model_name;
                                    let label = format!("{} · {} · {} MB", m.name, m.engine.label(), m.size_mb);
                                    if ui.selectable_label(is_cur, label).clicked() && !is_cur {
                                        app.switch_model(m.path);
                                    }
                                }
                            });
                    });
                });

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Engine: {} · VAD silence gate: {}",
                            app.engine_kind.backend_label(),
                            if app.has_vad { "Active" } else { "Not found" }
                        ))
                        .font(theme::mono(11.0))
                        .color(p.text_faint),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Open data folder").clicked() {
                            app.open_data_folder();
                        }
                    });
                });
            });

            ui.add_space(12.0);
        });
}

fn settings_card(ui: &mut Ui, p: &Palette, title: &str, body_fn: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).font(theme::bold(13.5)).color(p.text));
            ui.add_space(8.0);
            body_fn(ui);
        });
}

fn toggle_row(
    ui: &mut Ui,
    p: &Palette,
    id: &'static str,
    title: &str,
    desc: &str,
    val: &mut bool,
    on_change: impl FnOnce(bool),
) {
    if toggle_row_ret(ui, p, id, title, desc, val) {
        on_change(*val);
    }
}

fn toggle_row_ret(
    ui: &mut Ui,
    p: &Palette,
    id: &'static str,
    title: &str,
    desc: &str,
    val: &mut bool,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(title).font(theme::body(13.0)).color(p.text));
            ui.label(RichText::new(desc).font(theme::body(11.0)).color(p.text_faint));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed = theme::toggle_switch(ui, id, val, p);
        });
    });
    changed
}

fn empty_card(ui: &mut Ui, p: &Palette, title: &str, subtitle: &str) {
    egui::Frame::NONE
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(20, 26))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(title).font(theme::bold(14.0)).color(p.text));
                ui.add_space(4.0);
                ui.label(RichText::new(subtitle).font(theme::body(12.0)).color(p.text_muted));
            });
        });
}

fn toast(ctx: &egui::Context, app: &DesktopApp, p: &Palette) {
    let Some((msg, at)) = &app.toast else {
        return;
    };
    let rem = 2.6 - at.elapsed().as_secs_f32();
    if rem <= 0.0 {
        return;
    }
    let alpha = (rem * 3.0).clamp(0.0, 1.0);
    egui::Area::new(egui::Id::unique("wispr-toast"))
        .anchor(Align2::CENTER_BOTTOM, Vec2::new(84.0, -20.0))
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            ui.set_opacity(alpha);
            egui::Frame::NONE
                .fill(p.surface_hover)
                .stroke(Stroke::new(1.0, p.border_strong))
                .corner_radius(16)
                .inner_margin(Margin::symmetric(14, 7))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (d, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
                        ui.painter().circle_filled(d.center(), 3.0, p.ok);
                        ui.label(RichText::new(msg).font(theme::body(12.0)).color(p.text));
                    });
                });
        });
}

fn drop_overlay(ctx: &egui::Context, p: &Palette) {
    if ctx.input(|i| i.raw.hovered_files.is_empty()) {
        return;
    }
    let rect = ctx
        .input(|i| i.viewport().inner_rect)
        .unwrap_or_else(|| Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 620.0)));
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("wispr-drop-overlay"),
    ));
    painter.rect_filled(rect, 0, p.bg.gamma_multiply(0.90));
    painter.rect_stroke(
        rect.shrink(18.0),
        CornerRadius::same(16),
        Stroke::new(2.0, p.accent),
        StrokeKind::Inside,
    );
    theme::paint_text(
        &painter,
        rect.center() - Vec2::new(0.0, 10.0),
        Align2::CENTER_CENTER,
        "Drop WAV file to transcribe",
        theme::bold(18.0),
        p.text,
    );
    theme::paint_text(
        &painter,
        rect.center() + Vec2::new(0.0, 16.0),
        Align2::CENTER_CENTER,
        "Processed completely offline on this PC",
        theme::body(12.5),
        p.text_muted,
    );
}

fn format_timer(seconds: f32) -> String {
    let s = seconds.max(0.0);
    let m = (s / 60.0) as u32;
    let rem = s % 60.0;
    format!("{m:02}:{rem:04.1}")
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

#[allow(dead_code)]
fn _keep_instant_used(_: Instant) {}
