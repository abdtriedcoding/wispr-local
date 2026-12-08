use std::{
    sync::{Arc, Mutex},
    time::{Instant, SystemTime},
};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Margin, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use super::{DesktopApp, Status};

// ---------------------------------------------------------------------------
// Design system — paper studio
//
// A light "page" the dashboard sits on, white cards for content, and one dark
// instrument panel for the live recording stage (echoed by the floating
// widget and the toast). A single international-orange signal color marks
// everything that is live or actionable. Surfaces are separated by clear
// value steps so the layout reads at a glance, and every text color clears
// 4.5:1 contrast on the surface it sits on.
// ---------------------------------------------------------------------------

pub mod theme {
    use egui::Color32;

    /// Light page the dashboard is printed on.
    pub const PAGE: Color32 = Color32::from_rgb(233, 237, 240);
    /// White content cards.
    pub const CARD: Color32 = Color32::from_rgb(255, 255, 255);
    /// Hovered card fill.
    pub const CARD_HOVER: Color32 = Color32::from_rgb(242, 245, 248);
    /// Hairlines on the light page.
    pub const LINE_L: Color32 = Color32::from_rgb(205, 214, 222);
    /// Primary text on light surfaces.
    pub const INK: Color32 = Color32::from_rgb(19, 26, 33);
    /// Secondary text on light surfaces.
    pub const MUTED_L: Color32 = Color32::from_rgb(74, 94, 113);
    /// Tertiary text on light surfaces (small labels only).
    pub const FAINT_L: Color32 = Color32::from_rgb(100, 118, 134);

    /// Dark instrument panel — the recording stage, widget and toast.
    pub const STAGE: Color32 = Color32::from_rgb(21, 29, 38);
    /// Raised surface inside the stage (keycaps, pressed states).
    pub const STAGE_2: Color32 = Color32::from_rgb(32, 43, 55);
    /// Borders and idle waveform bars inside the stage.
    pub const STAGE_LINE: Color32 = Color32::from_rgb(52, 68, 84);
    /// Primary text on dark surfaces.
    pub const STAGE_TEXT: Color32 = Color32::from_rgb(237, 243, 248);
    /// Secondary text on dark surfaces.
    pub const STAGE_MUTED: Color32 = Color32::from_rgb(157, 180, 200);
    /// Tertiary text on dark surfaces.
    pub const STAGE_FAINT: Color32 = Color32::from_rgb(130, 152, 172);

    /// Signal orange — recording, live and primary actions.
    pub const SIGNAL: Color32 = Color32::from_rgb(240, 78, 20);
    /// Brighter signal for use on the dark stage.
    pub const SIGNAL_D: Color32 = Color32::from_rgb(255, 122, 61);
    /// Soft orange wash for hovers on the light page.
    pub const SIGNAL_SOFT: Color32 = Color32::from_rgb(255, 232, 219);
    /// Amber — working / transcribing, on light surfaces.
    pub const AMBER_L: Color32 = Color32::from_rgb(180, 105, 6);
    /// Amber — working / transcribing, on dark surfaces.
    pub const AMBER_D: Color32 = Color32::from_rgb(245, 181, 68);
    /// Green — done / ready, on light surfaces.
    pub const GREEN_L: Color32 = Color32::from_rgb(20, 130, 74);
    /// Green — done / ready, on dark surfaces.
    pub const GREEN_D: Color32 = Color32::from_rgb(76, 195, 138);
    /// Red — errors, on light surfaces.
    pub const RED_L: Color32 = Color32::from_rgb(205, 42, 28);
    /// Red — errors, on dark surfaces.
    pub const RED_D: Color32 = Color32::from_rgb(255, 122, 107);
    /// Error banner fill/border on the light page.
    pub const RED_BG: Color32 = Color32::from_rgb(253, 236, 234);
    pub const RED_LINE: Color32 = Color32::from_rgb(240, 183, 176);
}

const TAU: f32 = std::f32::consts::TAU;

fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum WidgetPhase {
    #[default]
    Idle,
    Recording,
    Processing,
    Done,
    Error,
}

#[derive(Default)]
pub struct WidgetState {
    pub phase: WidgetPhase,
    pub level: f32,
    pub started: Option<Instant>,
    pub toggle_requested: bool,
    /// A native window drag is in flight (the rim was grabbed).
    pub dragging: bool,
    /// The OS move loop has been asked to start for this drag.
    pub drag_native: bool,
    /// When the drag was armed - the move starts a beat later so the close
    /// target window has time to paint before the event loop freezes.
    pub drag_armed_at: Option<Instant>,
    /// The widget was dropped on the close target - the app should quit.
    pub close_requested: bool,
}

/// Edge of the floating widget window, in points.
pub const WIDGET_SIZE: f32 = 104.0;

fn install_font(
    fonts: &mut egui::FontDefinitions,
    key: &str,
    path: &str,
    family: egui::FontFamily,
) {
    if let Ok(bytes) = std::fs::read(path) {
        fonts
            .font_data
            .insert(key.to_owned(), egui::FontData::from_owned(bytes).into());
        fonts.families.entry(family).or_default().insert(0, key.to_owned());
    }
}

pub fn configure(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    install_font(
        &mut fonts,
        "segoe",
        r"C:\Windows\Fonts\segoeui.ttf",
        egui::FontFamily::Proportional,
    );
    install_font(
        &mut fonts,
        "segoe-bold",
        r"C:\Windows\Fonts\segoeuib.ttf",
        FontFamily::Name("bold".into()),
    );
    install_font(
        &mut fonts,
        "bahnschrift",
        r"C:\Windows\Fonts\bahnschrift.ttf",
        FontFamily::Name("display".into()),
    );
    install_font(
        &mut fonts,
        "consolas",
        r"C:\Windows\Fonts\consola.ttf",
        egui::FontFamily::Monospace,
    );
    let fallback = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for name in ["display", "bold"] {
        fonts
            .families
            .entry(FontFamily::Name(name.into()))
            .or_insert_with(|| fallback.clone());
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::ThemePreference::Light);

    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = theme::PAGE;
    visuals.window_fill = theme::CARD;
    visuals.extreme_bg_color = theme::CARD_HOVER;
    visuals.faint_bg_color = theme::PAGE;
    visuals.override_text_color = Some(theme::INK);
    visuals.hyperlink_color = theme::SIGNAL;
    visuals.selection.bg_fill = theme::SIGNAL_SOFT;
    visuals.selection.stroke = Stroke::new(1.0, theme::SIGNAL);

    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = theme::CARD;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, theme::LINE_L);
    widgets.noninteractive.corner_radius = CornerRadius::same(12);
    widgets.inactive.bg_fill = Color32::TRANSPARENT;
    widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    widgets.inactive.bg_stroke = Stroke::NONE;
    widgets.inactive.corner_radius = CornerRadius::same(12);
    widgets.hovered.bg_fill = theme::CARD_HOVER;
    widgets.hovered.bg_stroke = Stroke::new(1.0, theme::LINE_L);
    widgets.hovered.corner_radius = CornerRadius::same(12);
    widgets.active.bg_fill = theme::SIGNAL_SOFT;
    widgets.active.bg_stroke = Stroke::new(1.0, theme::SIGNAL);
    widgets.active.corner_radius = CornerRadius::same(12);
    ctx.set_visuals(visuals);

    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (egui::TextStyle::Heading, display(22.0)),
            (egui::TextStyle::Body, body(13.5)),
            (egui::TextStyle::Monospace, mono(11.0)),
            (egui::TextStyle::Button, body(13.0)),
            (egui::TextStyle::Small, body(11.0)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(10.0, 10.0);
        style.spacing.button_padding = egui::vec2(14.0, 8.0);
    });
}

// ---------------------------------------------------------------------------
// Paint helpers
// ---------------------------------------------------------------------------

pub fn dashboard(ui: &mut Ui, app: &mut DesktopApp) {
    paint_backdrop(ui);
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(20, 0))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                // Reserve the scrollbar's lane so right-aligned content
                // (status pill, stage edge) is never painted underneath it.
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .show(ui, |ui| {
                    ui.add_space(14.0);
                    header(ui, app);
                    if app.error.is_some() {
                        ui.add_space(12.0);
                        error_banner(ui, app);
                    }
                    ui.add_space(16.0);
                    stage(ui, app);
                    ui.add_space(16.0);
                    recent(ui, app);
                    ui.add_space(12.0);
                    settings_row(ui, app);
                    ui.add_space(10.0);
                    footer(ui, app);
                    ui.add_space(10.0);
                });
        });

    let ctx = ui.ctx().clone();
    toast(&ctx, app);
    drop_overlay(&ctx);

    let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
        i.raw
            .dropped_files
            .iter()
            .map(|file| file.path().to_path_buf())
            .collect()
    });
    for path in dropped {
        app.transcribe_file(&path, &ctx);
    }
}

/// Errors used to be recorded on the app and never shown anywhere. This
/// banner is their home: it sits under the header, wraps long messages, and
/// dismisses on its × (starting a recording also clears it).
fn error_banner(ui: &mut Ui, app: &mut DesktopApp) {
    let Some(message) = app.error.clone() else {
        return;
    };
    let width = ui.available_width();
    let galley = ui
        .painter()
        .layout(message.clone(), body(12.5), theme::INK, width - 76.0);
    let height = (galley.size().y + 22.0).max(38.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), theme::RED_BG);
    painter.rect_stroke(
        rect.shrink(0.5),
        CornerRadius::same(12),
        Stroke::new(1.0, theme::RED_LINE),
        StrokeKind::Inside,
    );
    // Alert dot with a paper exclamation.
    let dot = egui::pos2(rect.left() + 19.0, rect.top() + 19.0);
    painter.circle_filled(dot, 8.0, theme::RED_L);
    painter.rect_filled(
        Rect::from_center_size(dot + Vec2::new(0.0, -1.5), Vec2::new(2.0, 6.0)),
        1,
        theme::CARD,
    );
    painter.circle_filled(dot + Vec2::new(0.0, 4.0), 1.2, theme::CARD);
    painter.galley(
        egui::pos2(rect.left() + 38.0, rect.top() + 11.0),
        galley,
        theme::INK,
    );

    let dismiss_rect = Rect::from_center_size(
        egui::pos2(rect.right() - 20.0, rect.top() + 19.0),
        Vec2::splat(24.0),
    );
    let dismiss = ui.interact(
        dismiss_rect,
        egui::Id::unique("error-dismiss"),
        Sense::click(),
    );
    if dismiss.hovered() {
        painter.rect_filled(dismiss_rect, CornerRadius::same(7), theme::RED_LINE.gamma_multiply(0.45));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let c = dismiss_rect.center();
    let arm = 4.5;
    let stroke = Stroke::new(1.6, theme::RED_L);
    painter.line_segment(
        [c + Vec2::new(-arm, -arm), c + Vec2::new(arm, arm)],
        stroke,
    );
    painter.line_segment(
        [c + Vec2::new(arm, -arm), c + Vec2::new(-arm, arm)],
        stroke,
    );
    if dismiss.clicked() {
        app.error = None;
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Smooth radial falloff built from a triangle fan.
fn radial_glow(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let segments = 48u32;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, color);
    for i in 0..=segments {
        let angle = i as f32 / segments as f32 * TAU;
        mesh.colored_vertex(
            center + Vec2::new(angle.cos(), angle.sin()) * radius,
            Color32::TRANSPARENT,
        );
    }
    for i in 0..segments {
        mesh.add_triangle(0, 1 + i, 2 + i);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn text(
    painter: &egui::Painter,
    pos: Pos2,
    align: Align2,
    value: impl Into<String>,
    font: FontId,
    color: Color32,
) {
    let galley = painter.layout_no_wrap(value.into(), font, color);
    let rect = align.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, color);
}

fn wrapped_text(
    painter: &egui::Painter,
    pos: Pos2,
    max_width: f32,
    value: impl Into<String>,
    font: FontId,
    color: Color32,
) {
    let galley = painter.layout(value.into(), font, color, max_width);
    painter.galley(pos, galley, color);
}

fn hairline(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0, color);
}

fn bezier(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, steps: usize) -> Vec<Pos2> {
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let u = 1.0 - t;
            let x = u * u * u * p0.x
                + 3.0 * u * u * t * p1.x
                + 3.0 * u * t * t * p2.x
                + t * t * t * p3.x;
            let y = u * u * u * p0.y
                + 3.0 * u * u * t * p1.y
                + 3.0 * u * t * t * p2.y
                + t * t * t * p3.y;
            egui::pos2(x, y)
        })
        .collect()
}

fn polyline(painter: &egui::Painter, points: &[Pos2], stroke: Stroke) {
    for pair in points.windows(2) {
        painter.line_segment([pair[0], pair[1]], stroke);
    }
}

/// The brand mark: a voice waveform that reads as a lowercase "w", ending in a
/// signal dot. Deliberately drawn, not a generic equalizer.
fn wave_mark(painter: &egui::Painter, rect: Rect, color: Color32, dot: Color32) {
    let w = rect.width();
    let h = rect.height();
    let at = |x: f32, y: f32| rect.min + Vec2::new(w * x, h * y);

    let start = at(0.06, 0.30);
    let mid = at(0.50, 0.50);
    let end = at(0.94, 0.30);
    let mut points = bezier(
        start,
        at(0.24, 0.86),
        at(0.34, 0.86),
        mid,
        26,
    );
    points.extend(bezier(
        mid,
        at(0.66, 0.86),
        at(0.76, 0.86),
        end,
        26,
    ));

    let stroke = Stroke::new((w * 0.09).max(1.5), color);
    polyline(painter, &points, stroke);
    painter.circle_filled(end, (w * 0.06).max(1.3), dot);
}

/// Minimal line-art microphone: an outlined capsule over a slim cradle arc.
fn mic_icon(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let stroke = Stroke::new((size * 0.055).clamp(1.1, 1.7), color);

    let capsule_w = size * 0.24;
    let capsule_h = size * 0.38;
    let capsule = Rect::from_center_size(
        center - Vec2::new(0.0, size * 0.12),
        Vec2::new(capsule_w, capsule_h),
    );
    painter.rect_stroke(
        capsule,
        CornerRadius::same((capsule_w / 2.0) as u8),
        stroke,
        StrokeKind::Middle,
    );

    let arc_center = center + Vec2::new(0.0, size * 0.02);
    let radius = size * 0.19;
    let mut previous: Option<Pos2> = None;
    for i in 0..=20 {
        let angle = std::f32::consts::PI * i as f32 / 20.0;
        let point = arc_center + Vec2::new(angle.cos() * radius, angle.sin() * radius);
        if let Some(prev) = previous {
            painter.line_segment([prev, point], stroke);
        }
        previous = Some(point);
    }
    painter.line_segment(
        [
            arc_center + Vec2::new(0.0, radius),
            arc_center + Vec2::new(0.0, radius + size * 0.10),
        ],
        stroke,
    );
}

fn check_icon(painter: &egui::Painter, center: Pos2, size: f32, color: Color32, progress: f32) {
    let a = center + Vec2::new(-size * 0.30, 0.0);
    let b = center + Vec2::new(-size * 0.04, size * 0.24);
    let c = center + Vec2::new(size * 0.32, -size * 0.26);
    let first = (b - a).length();
    let total = first + (c - b).length();
    let drawn = (progress.clamp(0.0, 1.0)) * total;
    let stroke = Stroke::new(2.5, color);

    if drawn <= 0.0 {
        return;
    }
    if drawn <= first {
        let t = drawn / first;
        painter.line_segment([a, a + (b - a) * t], stroke);
    } else {
        painter.line_segment([a, b], stroke);
        let t = ((drawn - first) / (c - b).length()).min(1.0);
        painter.line_segment([b, b + (c - b) * t], stroke);
    }
}

fn cross_icon(painter: &egui::Painter, center: Pos2, size: f32, color: Color32, progress: f32) {
    let progress = progress.clamp(0.0, 1.0);
    let arm = size * 0.5;
    let stroke = Stroke::new(2.5, color);
    let a = center + Vec2::new(-arm, -arm);
    let b = center + Vec2::new(arm, arm);
    let c = center + Vec2::new(arm, -arm);
    let d = center + Vec2::new(-arm, arm);
    let t1 = (progress * 2.0).clamp(0.0, 1.0);
    let t2 = (progress * 2.0 - 1.0).clamp(0.0, 1.0);
    painter.line_segment([a, a + (b - a) * t1], stroke);
    painter.line_segment([c, c + (d - c) * t2], stroke);
}

fn copy_icon(painter: &egui::Painter, center: Pos2, size: f32, color: Color32, bg: Color32) {
    let s = size * 0.58;
    let back = Rect::from_center_size(center + Vec2::new(s * 0.30, -s * 0.30), Vec2::splat(s));
    let front = Rect::from_center_size(center - Vec2::new(s * 0.16, s * 0.16), Vec2::splat(s));
    let stroke = Stroke::new(1.5, color);
    painter.rect_stroke(back, CornerRadius::same(3), stroke, StrokeKind::Middle);
    painter.rect_filled(front, CornerRadius::same(3), bg);
    painter.rect_stroke(front, CornerRadius::same(3), stroke, StrokeKind::Middle);
}

/// A small five-bar voice wave that breathes with the mic level.
fn wave_bars(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    time: f32,
    level: f32,
    strength: f32,
) {
    let bars = 5;
    let bar_w = 3.0;
    let gap = 4.5;
    let total = bars as f32 * bar_w + (bars as f32 - 1.0) * gap;
    let live = (level * 6.0).clamp(0.0, 1.0);
    for i in 0..bars {
        let wobble = (time * 5.0 - i as f32 * 0.9).sin() * 0.5 + 0.5;
        let height = (radius * (0.22 + 0.34 * live) * (0.30 + 0.70 * wobble)).max(3.0);
        let x = center.x - total / 2.0 + i as f32 * (bar_w + gap) + bar_w / 2.0;
        painter.rect_filled(
            Rect::from_center_size(egui::pos2(x, center.y), Vec2::new(bar_w, height)),
            CornerRadius::same(2),
            theme::SIGNAL_D.gamma_multiply(strength),
        );
    }
}

fn spinner_arc(painter: &egui::Painter, center: Pos2, radius: f32, time: f32, color: Color32) {
    let segments = 30;
    let span = TAU * 0.72;
    let rotation = time * 3.4;
    for i in 0..segments {
        let t = i as f32 / segments as f32;
        let a = rotation + t * span;
        let step = span / segments as f32 * 0.72;
        painter.line_segment(
            [
                center + Vec2::new(a.cos(), a.sin()) * radius,
                center + Vec2::new((a + step).cos(), (a + step).sin()) * radius,
            ],
            Stroke::new(2.2, color.gamma_multiply(t.powf(1.4))),
        );
    }
}

fn keycap(painter: &egui::Painter, rect: Rect, label: &str, active: bool) {
    let depth = if active { 2.0 } else { 1.0 };
    painter.rect_filled(
        rect.translate(Vec2::new(0.0, depth)),
        CornerRadius::same(6),
        theme::STAGE,
    );
    painter.rect_filled(
        rect,
        CornerRadius::same(6),
        if active { theme::STAGE_2 } else { theme::STAGE_2.gamma_multiply(0.72) },
    );
    painter.rect_stroke(
        rect.shrink(0.5),
        CornerRadius::same(6),
        Stroke::new(
            1.0,
            if active { theme::SIGNAL_D } else { theme::STAGE_LINE },
        ),
        StrokeKind::Inside,
    );
    text(
        painter,
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        mono(10.5),
        if active { theme::SIGNAL_D } else { theme::STAGE_MUTED },
    );
}

fn keycap_width(painter: &egui::Painter, label: &str) -> f32 {
    painter
        .layout_no_wrap(label.to_owned(), mono(10.5), theme::STAGE_MUTED)
        .size()
        .x
        + 16.0
}

fn dashed_circle(painter: &egui::Painter, center: Pos2, radius: f32, stroke: Stroke) {
    let segments = 36;
    for i in 0..segments {
        if i % 2 == 1 {
            continue;
        }
        let a0 = TAU * i as f32 / segments as f32;
        let a1 = TAU * (i as f32 + 0.72) / segments as f32;
        polyline(
            painter,
            &[
                center + Vec2::new(a0.cos(), a0.sin()) * radius,
                center + Vec2::new(((a0 + a1) / 2.0).cos(), ((a0 + a1) / 2.0).sin()) * radius,
                center + Vec2::new(a1.cos(), a1.sin()) * radius,
            ],
            stroke,
        );
    }
}

fn dashes(painter: &egui::Painter, a: Pos2, b: Pos2, dash: f32, gap: f32, stroke: Stroke) {
    let length = (b - a).length();
    if length <= 0.0 {
        return;
    }
    let dir = (b - a) / length;
    let mut t = 0.0;
    while t < length {
        let end = (t + dash).min(length);
        painter.line_segment([a + dir * t, a + dir * end], stroke);
        t += dash + gap;
    }
}

fn dashed_rect(painter: &egui::Painter, rect: Rect, radius: f32, stroke: Stroke) {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    dashes(
        painter,
        egui::pos2(rect.left() + r, rect.top()),
        egui::pos2(rect.right() - r, rect.top()),
        7.0,
        4.0,
        stroke,
    );
    dashes(
        painter,
        egui::pos2(rect.right(), rect.top() + r),
        egui::pos2(rect.right(), rect.bottom() - r),
        7.0,
        4.0,
        stroke,
    );
    dashes(
        painter,
        egui::pos2(rect.right() - r, rect.bottom()),
        egui::pos2(rect.left() + r, rect.bottom()),
        7.0,
        4.0,
        stroke,
    );
    dashes(
        painter,
        egui::pos2(rect.left(), rect.bottom() - r),
        egui::pos2(rect.left(), rect.top() + r),
        7.0,
        4.0,
        stroke,
    );
    for (center, start) in [
        (egui::pos2(rect.left() + r, rect.top() + r), std::f32::consts::PI),
        (
            egui::pos2(rect.right() - r, rect.top() + r),
            std::f32::consts::PI * 1.5,
        ),
        (
            egui::pos2(rect.right() - r, rect.bottom() - r),
            0.0,
        ),
        (
            egui::pos2(rect.left() + r, rect.bottom() - r),
            std::f32::consts::PI * 0.5,
        ),
    ] {
        let mut points = Vec::new();
        for i in 0..=6 {
            let angle = start + std::f32::consts::FRAC_PI_2 * i as f32 / 6.0;
            points.push(center + Vec2::new(angle.cos(), angle.sin()) * r);
        }
        dashes_along(painter, &points, 7.0, 4.0, stroke);
    }
}

fn dashes_along(painter: &egui::Painter, points: &[Pos2], dash: f32, gap: f32, stroke: Stroke) {
    let mut carry = 0.0f32;
    let mut drawing = true;
    for pair in points.windows(2) {
        let length = (pair[1] - pair[0]).length();
        if length <= 0.0 {
            continue;
        }
        let dir = (pair[1] - pair[0]) / length;
        let mut t = 0.0;
        while t < length {
            let target = if drawing { dash } else { gap };
            let remaining = target - carry;
            let step = remaining.min(length - t);
            if drawing {
                painter.line_segment([pair[0] + dir * t, pair[0] + dir * (t + step)], stroke);
            }
            t += step;
            carry += step;
            if carry >= target {
                carry = 0.0;
                drawing = !drawing;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Dashboard
// ---------------------------------------------------------------------------

fn paint_backdrop(ui: &Ui) {
    let rect = ui.max_rect();
    let painter = ui.painter();
    painter.rect_filled(rect, 0, theme::PAGE);
    radial_glow(
        painter,
        egui::pos2(rect.right() - 40.0, rect.top() - 50.0),
        420.0,
        Color32::from_rgba_unmultiplied(240, 78, 20, 12),
    );
    radial_glow(
        painter,
        egui::pos2(rect.left() - 70.0, rect.bottom() + 40.0),
        380.0,
        Color32::from_rgba_unmultiplied(96, 128, 164, 10),
    );
}

fn header(ui: &mut Ui, app: &DesktopApp) {
    ui.horizontal(|ui| {
        logo_mark(ui, 36.0);
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.add_space(1.0);
            ui.label(
                RichText::new("Wispr Local")
                    .font(display(18.0))
                    .color(theme::INK),
            );
            ui.label(
                RichText::new("Private, offline dictation")
                    .font(body(11.5))
                    .color(theme::MUTED_L),
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            status_badge(ui, app);
        });
    });
}

fn logo_mark(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        CornerRadius::same((size * 0.30) as u8),
        theme::STAGE,
    );
    painter.rect_stroke(
        rect.shrink(0.5),
        CornerRadius::same((size * 0.30) as u8),
        Stroke::new(1.0, theme::STAGE_LINE),
        StrokeKind::Inside,
    );
    // Inner gloss
    let gloss = Rect::from_min_max(
        egui::pos2(rect.left() + 6.0, rect.top() + 1.0),
        egui::pos2(rect.right() - 6.0, rect.top() + 2.0),
    );
    painter.rect_filled(gloss, 1, Color32::from_white_alpha(14));
    wave_mark(painter, rect.shrink(size * 0.22), theme::STAGE_TEXT, theme::SIGNAL_D);
}

fn status_badge(ui: &mut Ui, app: &DesktopApp) {
    let (label, color) = match app.status {
        Status::Idle => ("ready", theme::GREEN_L),
        Status::Recording => ("recording", theme::SIGNAL),
        Status::Transcribing => ("working", theme::AMBER_L),
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), body(11.5), theme::MUTED_L);
    let size = galley.size() + Vec2::new(26.0, 12.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    let hover = ui
        .ctx()
        .animate_bool_with_time(egui::Id::unique("status-hover"), response.hovered(), 0.14);
    painter.rect_filled(
        rect,
        CornerRadius::same(10),
        lerp_color(theme::CARD, theme::CARD_HOVER, hover),
    );
    painter.rect_stroke(
        rect.shrink(0.5),
        CornerRadius::same(10),
        Stroke::new(1.0, theme::LINE_L),
        StrokeKind::Inside,
    );
    let led = egui::pos2(rect.left() + 12.0, rect.center().y);
    let pulse = if app.status == Status::Recording {
        let p = (ui.input(|i| i.time) as f32 * 2.0).fract();
        1.0 - p
    } else {
        1.0
    };
    painter.circle_filled(led, 3.0, color);
    painter.circle_filled(
        led,
        6.5,
        match app.status {
            Status::Recording => color.gamma_multiply(0.18 * pulse),
            _ => color.gamma_multiply(0.12),
        },
    );
    painter.galley(
        egui::pos2(led.x + 10.0, rect.center().y - galley.size().y / 2.0),
        galley,
        theme::MUTED_L,
    );
    let _ = response;
}

fn stage(ui: &mut Ui, app: &mut DesktopApp) {
    let width = ui.available_width();
    let height = 232.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    let time = ui.input(|i| i.time) as f32;

    // Stage surface — the dark instrument panel on the light page.
    painter.rect_filled(rect, CornerRadius::same(20), theme::STAGE);
    painter.rect_stroke(
        rect.shrink(0.5),
        CornerRadius::same(20),
        Stroke::new(
            1.0,
            if app.status == Status::Recording {
                theme::SIGNAL_D.gamma_multiply(0.55)
            } else {
                theme::STAGE_LINE
            },
        ),
        StrokeKind::Inside,
    );
    // Top gloss
    let gloss = Rect::from_min_max(
        egui::pos2(rect.left() + 24.0, rect.top() + 0.75),
        egui::pos2(rect.right() - 24.0, rect.top() + 1.75),
    );
    painter.rect_filled(gloss, 1, Color32::from_white_alpha(12));
    // Ambient glow
    radial_glow(
        &painter,
        egui::pos2(rect.right() - 72.0, rect.top() + 186.0),
        190.0,
        Color32::from_rgba_unmultiplied(255, 122, 61, 16),
    );

    // Hover lift
    let hover = ui
        .ctx()
        .animate_bool_with_time(egui::Id::unique("stage-hover"), response.hovered(), 0.2);

    // Status row — spec
    let recording = app.status == Status::Recording;
    let spec_color = if recording { theme::SIGNAL_D } else { theme::STAGE_FAINT };
    let spec_pos = egui::pos2(rect.left() + 24.0, rect.top() + 24.0);
    text(
        &painter,
        spec_pos,
        Align2::LEFT_CENTER,
        "16 kHz · mono",
        mono(10.0),
        spec_color,
    );

    // Hotkey caps, right aligned: Ctrl + Alt.
    let y = rect.top() + 24.0;
    let mut x = rect.right() - 24.0;
    for label in ["Alt", "Ctrl"] {
        let w = keycap_width(&painter, label);
        x -= w;
        keycap(
            &painter,
            Rect::from_center_size(egui::pos2(x + w / 2.0, y), Vec2::new(w, 20.0)),
            label,
            recording,
        );
        if label == "Alt" {
            x -= 6.0;
            text(
                &painter,
                egui::pos2(x - 3.0, y),
                Align2::CENTER_CENTER,
                "+",
                mono(10.5),
                if recording { theme::SIGNAL_D } else { theme::STAGE_FAINT },
            );
            x -= 6.0;
        }
    }

    // Waveform.
    let wave = Rect::from_min_max(
        egui::pos2(rect.left() + 24.0, rect.top() + 46.0),
        egui::pos2(rect.right() - 24.0, rect.top() + 118.0),
    );
    waveform(&painter, wave, app, time);

    // Headline + subtitle.
    let seconds = app
        .recording_started
        .map(|started| started.elapsed().as_secs_f32())
        .unwrap_or(0.0);
    let (headline, headline_font, headline_color, subtitle) = match app.status {
        Status::Idle => (
            "Ready to listen".to_owned(),
            display(27.0),
            theme::STAGE_TEXT,
            "Tap Ctrl+Alt anywhere, or press the button below.",
        ),
        Status::Recording => (
            format_timer(seconds),
            mono(27.0),
            theme::SIGNAL_D,
            "Listening — tap Ctrl+Alt or the button to stop.",
        ),
        Status::Transcribing => {
            let dots = 1 + (time * 2.4) as usize % 4;
            (
                format!("Working{}", ".".repeat(dots)),
                display(27.0),
                theme::AMBER_D,
                "Turning speech into text on this device.",
            )
        }
    };
    text(
        &painter,
        egui::pos2(rect.left() + 24.0, rect.top() + 130.0),
        Align2::LEFT_TOP,
        headline,
        headline_font,
        headline_color,
    );
    wrapped_text(
        &painter,
        egui::pos2(rect.left() + 24.0, rect.top() + 176.0),
        rect.width() - 48.0 - 124.0,
        subtitle,
        body(12.5),
        theme::STAGE_MUTED,
    );

    record_button(
        ui,
        &painter,
        app,
        egui::pos2(rect.right() - 62.0, rect.top() + 170.0),
        30.0,
        time,
        hover,
    );
}

fn format_timer(seconds: f32) -> String {
    let seconds = seconds.max(0.0);
    let minutes = (seconds / 60.0) as u32;
    let rest = seconds % 60.0;
    format!("{minutes}:{rest:04.1}")
}

fn waveform(painter: &egui::Painter, rect: Rect, app: &DesktopApp, time: f32) {
    let bars = ((rect.width() / 9.0) as usize).clamp(30, 72);
    let gap = 5.0;
    let bar_width = ((rect.width() - gap * (bars - 1) as f32) / bars as f32).clamp(2.0, 3.5);
    let total = bars as f32 * bar_width + (bars - 1) as f32 * gap;
    let x0 = rect.center().x - total / 2.0;
    let max_height = rect.height();
    let recording = app.status == Status::Recording;
    let transcribing = app.status == Status::Transcribing;
    let levels = &app.levels;

    for i in 0..bars {
        let phase = i as f32 / bars as f32;
        let breath = (time * 1.2 + i as f32 * 0.45).sin() * 0.5 + 0.5;
        let live = if recording && !levels.is_empty() {
            let idx = ((phase * (levels.len() - 1) as f32) as usize).min(levels.len() - 1);
            levels[idx]
        } else {
            0.0
        };
        let amplitude = if recording {
            live.max(0.08)
        } else if transcribing {
            let scan = (time * 0.6).fract();
            let distance = (phase - scan).abs();
            (0.14 + 0.62 * (-(distance * distance * 45.0)).exp()) * (0.70 + 0.30 * breath)
        } else {
            // Idle bars sit at a visible resting height so the panel reads
            // as a listening surface, not a dead dotted line.
            0.16 + 0.20 * breath
        };
        let height = (amplitude.powf(0.7) * max_height).clamp(3.0, max_height);
        let x = x0 + i as f32 * (bar_width + gap);
        let color = if recording {
            lerp_color(theme::AMBER_D, theme::SIGNAL_D, (live * 3.0).clamp(0.0, 1.0))
        } else if transcribing {
            lerp_color(
                theme::SIGNAL_D.gamma_multiply(0.35),
                theme::AMBER_D,
                amplitude,
            )
        } else {
            lerp_color(theme::STAGE_LINE, theme::STAGE_FAINT, breath * 0.8)
        };
        painter.rect_filled(
            Rect::from_center_size(
                egui::pos2(x + bar_width / 2.0, rect.center().y),
                Vec2::new(bar_width, height),
            ),
            CornerRadius::same((bar_width / 2.0).ceil() as u8),
            color,
        );
    }
}

fn record_button(
    ui: &mut Ui,
    painter: &egui::Painter,
    app: &mut DesktopApp,
    center: Pos2,
    radius: f32,
    time: f32,
    stage_hover: f32,
) {
    let hit = Rect::from_center_size(center, Vec2::splat(radius * 2.0 + 10.0));
    let response = ui.interact(hit, egui::Id::unique("record-button"), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(egui::Id::unique("record-hover"), response.hovered(), 0.16);
    let press = ui.ctx().animate_bool_with_time(
        egui::Id::unique("record-press"),
        response.is_pointer_button_down_on(),
        0.08,
    );
    let recording = app.status == Status::Recording;
    let processing = app.status == Status::Transcribing;
    let r = radius * (1.0 + hover * 0.04 - press * 0.08);

    // Outer pulse ring when recording
    if recording {
        let pulse = (time * 1.25).fract();
        painter.circle_stroke(
            center,
            r + 4.0 + pulse * 14.0,
            Stroke::new(1.4, theme::SIGNAL_D.gamma_multiply(0.50 * (1.0 - pulse))),
        );
    }

    // Main button fill — a paper disc at idle so the one action on the
    // panel is unmistakable; signal orange while live.
    let fill = if recording {
        theme::SIGNAL
    } else if processing {
        theme::STAGE_2
    } else {
        theme::STAGE_TEXT
    };
    painter.circle_filled(center, r, fill);
    painter.circle_stroke(
        center,
        r,
        Stroke::new(
            1.0,
            if recording {
                theme::SIGNAL_D
            } else {
                theme::STAGE_LINE
            },
        ),
    );
    // Outer accent glow on hover
    painter.circle_stroke(
        center,
        r + 4.0,
        Stroke::new(1.0, theme::SIGNAL_D.gamma_multiply((hover + stage_hover * 0.5) * 0.45)),
    );

    if processing {
        spinner_arc(painter, center, r * 0.55, time, theme::AMBER_D);
    } else if recording {
        let side = r * 0.46;
        painter.rect_filled(
            Rect::from_center_size(center, Vec2::splat(side)),
            CornerRadius::same((side * 0.22) as u8),
            theme::STAGE_TEXT,
        );
    } else {
        mic_icon(painter, center, r * 0.75, theme::STAGE);
    }

    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clone().on_hover_text(match app.status {
        Status::Idle => "Start recording",
        Status::Recording => "Stop and transcribe",
        Status::Transcribing => "Working…",
    });
    if response.clicked() {
        match app.status {
            Status::Idle => app.start_recording(false),
            Status::Recording => app.stop_recording(ui.ctx()),
            Status::Transcribing => {}
        }
    }
}

fn recent(ui: &mut Ui, app: &mut DesktopApp) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Recent").font(display(16.0)).color(theme::INK));
        if !app.history.is_empty() {
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("{}", app.history.len()))
                    .font(mono(11.0))
                    .color(theme::FAINT_L),
            );
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !app.history.is_empty() && link_button(ui, "Clear all").clicked() {
                app.clear_history();
            }
        });
    });
    ui.add_space(8.0);
    hairline(ui, theme::LINE_L);
    ui.add_space(6.0);

    if app.history.is_empty() {
        empty_state(ui);
        return;
    }

    let mut copy: Option<String> = None;
    for (index, item) in app.history.iter().enumerate() {
        if history_row(ui, index, item) {
            copy = Some(item.text.clone());
        }
    }
    if let Some(text) = copy {
        match crate::inject::copy_to_clipboard(&text) {
            Ok(()) => app.toast = Some(("Copied to clipboard".into(), Instant::now())),
            Err(err) => app.error = Some(format!("copy failed: {err:#}")),
        }
    }
}

/// Returns true when the copy button of this row was clicked.
fn history_row(ui: &mut Ui, index: usize, item: &super::HistoryItem) -> bool {
    let row_height = 78.0;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), row_height), Sense::hover());
    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered(), 0.14);
    let press = ui.ctx().animate_bool_with_time(
        egui::Id::unique(("history-press", index)),
        response.is_pointer_button_down_on(),
        0.08,
    );
    let copy_rect = Rect::from_center_size(
        egui::pos2(rect.right() - 24.0, rect.center().y),
        Vec2::splat(34.0),
    );
    let copy_response = ui.interact(
        copy_rect,
        egui::Id::unique(("copy-transcript", index)),
        Sense::click(),
    );
    let copy_hover = ui.ctx().animate_bool_with_time(
        egui::Id::unique(("copy-hover", index)),
        copy_response.hovered(),
        0.12,
    );

    let painter = ui.painter();
    // Row surface with hover lift
    let surface = lerp_color(theme::CARD, theme::CARD_HOVER, hover);
    painter.rect_filled(
        rect.shrink2(Vec2::new(0.0, 3.0)),
        CornerRadius::same(12),
        surface,
    );
    painter.rect_stroke(
        rect.shrink2(Vec2::new(0.0, 3.0)).shrink(0.5),
        CornerRadius::same(12),
        Stroke::new(1.0, theme::LINE_L),
        StrokeKind::Inside,
    );
    if press > 0.0 {
        painter.rect_filled(
            rect.shrink2(Vec2::new(0.0, 3.0)),
            CornerRadius::same(12),
            theme::SIGNAL.gamma_multiply(press * 0.07),
        );
    }
    // The newest transcript carries a small signal bar on its left edge.
    if index == 0 {
        let bar = Rect::from_center_size(
            egui::pos2(rect.left() + 7.0, rect.center().y),
            Vec2::new(3.0, row_height - 30.0),
        );
        painter.rect_filled(bar, CornerRadius::same(2), theme::SIGNAL.gamma_multiply(0.75));
    }

    // Left rail — time and duration
    let rail_x = rect.left() + 18.0;
    text(
        painter,
        egui::pos2(rail_x, rect.center().y - 8.0),
        Align2::LEFT_BOTTOM,
        relative_time(item.at),
        mono(10.5),
        theme::MUTED_L,
    );
    text(
        painter,
        egui::pos2(rail_x, rect.center().y + 6.0),
        Align2::LEFT_TOP,
        format!("{:.1}s", item.elapsed),
        mono(10.5),
        theme::FAINT_L,
    );

    // Transcript text
    let text_left = rect.left() + 68.0;
    let text_width = (copy_rect.left() - 14.0 - text_left).max(44.0);
    let text_rect = Rect::from_min_size(
        egui::pos2(text_left, rect.top() + 13.0),
        Vec2::new(text_width, row_height - 24.0),
    );
    let clipped = painter.with_clip_rect(text_rect);
    wrapped_text(
        &clipped,
        text_rect.min,
        text_width,
        &item.text,
        body(13.0),
        theme::INK,
    );
    // Soften the clip: fade the last few pixels of text into the card.
    for i in 0..5 {
        let strip_top = text_rect.bottom() - 15.0 + i as f32 * 3.0;
        let strip = Rect::from_min_size(
            egui::pos2(text_rect.left(), strip_top),
            Vec2::new(text_width, 3.0),
        );
        painter.rect_filled(
            strip,
            0,
            surface.gamma_multiply(i as f32 / 5.0 * 0.85),
        );
    }

    // Copy button
    if copy_hover > 0.0 {
        painter.circle_filled(
            copy_rect.center(),
            15.0,
            lerp_color(theme::CARD, theme::LINE_L, copy_hover),
        );
    }
    copy_icon(
        painter,
        copy_rect.center(),
        19.0,
        lerp_color(theme::MUTED_L, theme::INK, copy_hover.max(hover * 0.4)),
        surface,
    );
    if copy_response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    copy_response.clicked()
}

fn relative_time(at: SystemTime) -> String {
    let secs = SystemTime::now()
        .duration_since(at)
        .map(|since| since.as_secs())
        .unwrap_or(0);
    match secs {
        0..=9 => "now".to_owned(),
        10..=59 => format!("{secs}s"),
        60..=3599 => format!("{}m", secs / 60),
        _ => format!("{}h", secs / 3600),
    }
}

fn empty_state(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 124.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let center = egui::pos2(rect.center().x, rect.top() + 34.0);
    dashed_circle(
        &painter,
        center,
        21.0,
        Stroke::new(1.0, theme::FAINT_L.gamma_multiply(0.7)),
    );
    mic_icon(&painter, center, 20.0, theme::FAINT_L);
    text(
        &painter,
        egui::pos2(rect.center().x, rect.top() + 68.0),
        Align2::CENTER_CENTER,
        "Nothing here yet",
        body(13.0),
        theme::INK,
    );
    text(
        &painter,
        egui::pos2(rect.center().x, rect.top() + 86.0),
        Align2::CENTER_CENTER,
        "Press Ctrl+Alt or drop a WAV file to get started",
        body(11.5),
        theme::MUTED_L,
    );
}

fn link_button(ui: &mut Ui, label: &str) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), body(11.5), theme::MUTED_L);
    let size = galley.size() + Vec2::new(14.0, 6.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(response.id, response.hovered(), 0.12);
    if hover > 0.0 {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(7), theme::SIGNAL_SOFT.gamma_multiply(hover));
    }
    let color = lerp_color(theme::MUTED_L, theme::SIGNAL, hover);
    ui.painter().galley(
        rect.center() - galley.size() / 2.0,
        galley,
        color,
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

fn settings_row(ui: &mut Ui, app: &mut DesktopApp) {
    ui.horizontal(|ui| {
        let label = RichText::new("Insert at cursor")
            .font(body(12.5))
            .color(theme::INK);
        ui.label(label);
        ui.add_space(10.0);
        toggle(ui, &mut app.auto_paste);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(8.0);
            ui.label(
                RichText::new("Ctrl+Alt to dictate anywhere")
                    .font(mono(10.5))
                    .color(theme::FAINT_L),
            );
        });
    });
}

fn toggle(ui: &mut Ui, on: &mut bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(38.0, 20.0), Sense::click());
    if response.clicked() {
        *on = !*on;
    }
    let t = ui
        .ctx()
        .animate_bool_with_time(response.id, *on, 0.20);
    let painter = ui.painter();
    let track = Rect::from_center_size(rect.center(), Vec2::new(38.0, 20.0));
    painter.rect_filled(
        track,
        CornerRadius::same(10),
        lerp_color(Color32::from_rgb(198, 210, 221), theme::SIGNAL, t),
    );
    let knob_x = egui::lerp((track.left() + 10.0)..=(track.right() - 10.0), t);
    painter.circle_filled(
        egui::pos2(knob_x, track.center().y),
        7.0,
        theme::CARD,
    );
    painter.circle_stroke(
        egui::pos2(knob_x, track.center().y),
        7.0,
        Stroke::new(1.0, theme::LINE_L),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

fn footer(ui: &mut Ui, app: &DesktopApp) {
    hairline(ui, theme::LINE_L);
    ui.add_space(12.0);
    ui.horizontal_wrapped(|ui| {
        ui.add_space(4.0);
        meta(ui, &app.model_name);
        meta_sep(ui);
        if let Some(device) = app.devices.first() {
            // Device names can be long enough to push the footer onto a
            // second line; keep the meta row to one tidy line.
            meta(ui, &truncate(device, 36));
            meta_sep(ui);
        }
        meta(ui, "local only");
    });
}

fn meta(ui: &mut Ui, value: &str) {
    ui.label(RichText::new(value).font(mono(10.5)).color(theme::FAINT_L));
}

fn truncate(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        value.to_owned()
    } else {
        let kept: String = value.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{kept}…")
    }
}

fn meta_sep(ui: &mut Ui) {
    ui.label(RichText::new("·").font(mono(10.5)).color(theme::FAINT_L.gamma_multiply(0.6)));
}

fn toast(ctx: &egui::Context, app: &DesktopApp) {
    let Some((message, at)) = &app.toast else {
        return;
    };
    let visible = at.elapsed().as_secs_f32() < 3.0;
    let t = ctx.animate_bool_with_time(egui::Id::unique("toast"), visible, 0.22);
    if t <= 0.001 {
        return;
    }
    let offset = (1.0 - ease_out_cubic(t)) * 14.0;
    egui::Area::new(egui::Id::unique("toast-area"))
        .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -24.0 + offset))
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            ui.set_opacity(t);
            egui::Frame::NONE
                .fill(theme::STAGE)
                .stroke(Stroke::new(1.0, theme::STAGE_LINE))
                .corner_radius(14)
                .inner_margin(Margin::symmetric(16, 10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (dot, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                        ui.painter().circle_filled(dot.center(), 3.0, theme::SIGNAL_D);
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(message)
                                .font(body(12.5))
                                .color(theme::STAGE_TEXT),
                        );
                    });
                });
        });
}

fn drop_overlay(ctx: &egui::Context) {
    let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
    let t = ctx.animate_bool_with_time(egui::Id::unique("drop-overlay"), hovering, 0.16);
    if t <= 0.001 {
        return;
    }
    let screen = ctx
        .input(|i| i.viewport().inner_rect)
        .unwrap_or_else(|| Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0)));
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("drop-overlay-layer"),
    ));
    painter.rect_filled(screen, 0, theme::PAGE.gamma_multiply(0.92 * t));
    dashed_rect(
        &painter,
        screen.shrink(20.0),
        20.0,
        Stroke::new(1.4, theme::SIGNAL.gamma_multiply(t)),
    );
    let center = screen.center();
    radial_glow(
        &painter,
        center,
        150.0,
        Color32::from_rgba_unmultiplied(240, 78, 20, (20.0 * t) as u8),
    );
    mic_icon(
        &painter,
        center - Vec2::new(0.0, 18.0),
        34.0,
        theme::SIGNAL.gamma_multiply(t),
    );
    text(
        &painter,
        center + Vec2::new(0.0, 34.0),
        Align2::CENTER_CENTER,
        "Drop audio to transcribe",
        display(18.0),
        theme::INK.gamma_multiply(t),
    );
    text(
        &painter,
        center + Vec2::new(0.0, 58.0),
        Align2::CENTER_CENTER,
        "or press Ctrl+Alt to record",
        body(11.5),
        theme::MUTED_L.gamma_multiply(t),
    );
}

// ---------------------------------------------------------------------------
// Floating widget
// ---------------------------------------------------------------------------

/// The floating, draggable dictation widget.
pub fn widget(ui: &mut Ui, state: &Arc<Mutex<WidgetState>>) {
    let (phase, level, elapsed, dragging) = {
        let state = state.lock().unwrap();
        (
            state.phase,
            state.level,
            state
                .started
                .map(|t| t.elapsed().as_secs_f32())
                .unwrap_or(0.0),
            state.dragging,
        )
    };

    let full = ui.max_rect();
    let center = full.center();
    let time = ui.input(|i| i.time) as f32;
    let ctx = ui.ctx().clone();

    // Settle the "done"/"error" flash here as well, so it can never get stuck
    // (and swallow clicks) when the dashboard viewport isn't repainting.
    if matches!(phase, WidgetPhase::Done | WidgetPhase::Error) && elapsed > 1.6 {
        let mut state = state.lock().unwrap();
        if matches!(state.phase, WidgetPhase::Done | WidgetPhase::Error) {
            state.phase = WidgetPhase::Idle;
            state.started = None;
        }
    }

    // The rim drags the window; the centre button is a pure click target, so a
    // tap can never be swallowed by a window drag.
    let drag = ui.interact(full, egui::Id::unique("widget-drag"), Sense::drag());
    let base = (full.width().min(full.height()) - 14.0).max(64.0);
    let disc_rect = Rect::from_center_size(center, Vec2::splat(base * 0.66));
    let pointer_over_disc = ui
        .input(|i| i.pointer.interact_pos())
        .map(|pos| disc_rect.contains(pos))
        .unwrap_or(false);
    if drag.drag_started() && !pointer_over_disc {
        let mut widget = state.lock().unwrap();
        if !widget.dragging {
            widget.dragging = true;
            widget.drag_native = false;
            widget.drag_armed_at = Some(Instant::now());
        }
    }

    // Drag-to-close. The OS move loop can freeze this viewport's frame loop
    // while the window is dragged, so the target window is created and painted
    // *before* the native move starts, and the drop is judged from the window's
    // real position once the button comes back up.
    let dragging = dragging || state.lock().unwrap().dragging;
    if dragging {
        let target = close_target_rect(&ctx);
        let widget_rect = widget_window_rect(&ctx);
        let hot = widget_rect
            .map(|rect| close_hit(target, rect))
            .unwrap_or(false);
        show_close_target(&ctx, target, hot);

        // The OS move loop swallows the button-up, so egui's pointer state can
        // stay stale after a native drag; the real button state settles it,
        // once the gesture has had a moment to settle.
        let egui_down = ui.input(|i| i.pointer.any_down());
        let settled = state
            .lock()
            .unwrap()
            .drag_armed_at
            .map(|at| at.elapsed().as_millis() > 150)
            .unwrap_or(true);
        let button_held = egui_down && (left_button_down() || !settled);
        if !button_held || drag.drag_stopped() {
            let native = state.lock().unwrap().drag_native;
            if hot && native {
                state.lock().unwrap().close_requested = true;
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
            let mut widget = state.lock().unwrap();
            widget.dragging = false;
            widget.drag_native = false;
            widget.drag_armed_at = None;
        } else {
            // Give the target window a beat to paint itself before the OS
            // move loop freezes the event loop.
            let ready = {
                let widget = state.lock().unwrap();
                !widget.drag_native
                    && widget
                        .drag_armed_at
                        .map(|at| at.elapsed().as_millis() >= 40)
                        .unwrap_or(true)
            };
            if ready {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                state.lock().unwrap().drag_native = true;
            }
        }
    }
    let mic = ui.interact(disc_rect, egui::Id::unique("widget-mic"), Sense::click());

    let hover = ctx.animate_bool_with_time(egui::Id::unique("widget-hover"), mic.hovered(), 0.16);
    let press = ctx.animate_bool_with_time(
        egui::Id::unique("widget-press"),
        mic.is_pointer_button_down_on(),
        0.08,
    );
    let rec = ctx.animate_bool_with_time(
        egui::Id::unique("widget-rec"),
        phase == WidgetPhase::Recording,
        0.20,
    );
    let proc = ctx.animate_bool_with_time(
        egui::Id::unique("widget-proc"),
        phase == WidgetPhase::Processing,
        0.22,
    );
    let done = ctx.animate_bool_with_time(
        egui::Id::unique("widget-done"),
        phase == WidgetPhase::Done,
        0.18,
    );
    let err = ctx.animate_bool_with_time(
        egui::Id::unique("widget-err"),
        phase == WidgetPhase::Error,
        0.18,
    );

    let scale = 1.0 + hover * 0.025 - press * 0.05;
    let radius = base * scale * 0.5;
    let painter = ui.painter().clone();

    radial_glow(
        &painter,
        center,
        radius * 1.45,
        Color32::from_rgba_unmultiplied(240, 78, 20, (24.0 * rec) as u8),
    );

    // One dark disc — the same instrument panel as the dashboard stage.
    painter.circle_filled(center, radius, theme::STAGE);
    painter.circle_stroke(
        center,
        radius - 0.5,
        Stroke::new(
            1.0,
            lerp_color(
                theme::STAGE_LINE,
                theme::SIGNAL_D,
                (rec * 0.8 + if dragging { 0.35 } else { 0.0 }).min(1.0),
            ),
        ),
    );
    // Faint inner ring, like a machined bezel.
    painter.circle_stroke(
        center,
        radius - 7.0,
        Stroke::new(1.0, theme::STAGE_LINE.gamma_multiply(0.45)),
    );
    painter.circle_stroke(
        center,
        radius + 3.0,
        Stroke::new(1.0, theme::SIGNAL_D.gamma_multiply(hover * 0.35)),
    );

    if rec > 0.01 {
        let pulse = (time * 1.25).fract();
        // Keep the expanding ring inside the widget window (half of
        // WIDGET_SIZE is 52pt; the disc radius is ~45pt).
        painter.circle_stroke(
            center,
            radius + 1.5 + pulse * 4.5,
            Stroke::new(1.4, theme::SIGNAL_D.gamma_multiply((1.0 - pulse) * 0.50 * rec)),
        );
    }

    if proc > 0.01 {
        spinner_arc(&painter, center, radius * 0.42, time, theme::AMBER_D.gamma_multiply(proc));
    }
    if rec > 0.01 {
        // A live wave so it is obvious the voice is being captured.
        wave_bars(&painter, center, radius, time, level, rec);
    }
    if rec < 0.99 && proc < 0.99 && done < 0.01 && err < 0.01 {
        mic_icon(&painter, center, radius * 1.05, theme::STAGE_TEXT.gamma_multiply(1.0 - rec));
    }
    if done > 0.01 {
        let progress = ((elapsed - 0.05) / 0.35).clamp(0.0, 1.0);
        check_icon(&painter, center, radius * 0.42, theme::GREEN_D.gamma_multiply(done), progress);
    }
    if err > 0.01 {
        cross_icon(
            &painter,
            center,
            radius * 0.38,
            theme::RED_D.gamma_multiply(err),
            ((elapsed - 0.05) / 0.30).clamp(0.0, 1.0),
        );
    }

    if mic.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if mic.clicked() && phase != WidgetPhase::Processing {
        state.lock().unwrap().toggle_requested = true;
        // The request is handled by the root viewport's logic pass - make
        // sure it ticks even when the dashboard is hidden in the tray.
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
    if drag.hovered() && !mic.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::Grab);
    }
}

// ---------------------------------------------------------------------------
// Drag-to-close
// ---------------------------------------------------------------------------

/// Edge of the "drop to close" target window, in points.
const CLOSE_TARGET_SIZE: f32 = 148.0;

/// Where the close target sits: bottom centre of the widget's monitor.
fn close_target_rect(ctx: &egui::Context) -> Rect {
    let ppp = ctx.pixels_per_point();
    let fallback = || {
        Rect::from_min_size(
            Pos2::ZERO,
            ctx.input(|i| i.viewport().monitor_size)
                .unwrap_or(egui::vec2(1920.0, 1080.0)),
        )
    };
    let monitor = monitor_rect()
        .map(|rect| {
            Rect::from_min_max(
                Pos2::new(rect.left as f32 / ppp, rect.top as f32 / ppp),
                Pos2::new(rect.right as f32 / ppp, rect.bottom as f32 / ppp),
            )
        })
        .unwrap_or_else(fallback);
    Rect::from_center_size(
        egui::pos2(
            monitor.center().x,
            monitor.bottom() - 48.0 - CLOSE_TARGET_SIZE / 2.0,
        ),
        Vec2::splat(CLOSE_TARGET_SIZE),
    )
}

/// Whether a widget dropped at `widget_rect` should close the app.
fn close_hit(target: Rect, widget_rect: Rect) -> bool {
    target.expand(16.0).contains(widget_rect.center())
}

/// The widget window's rect, in egui points.
#[cfg(windows)]
fn widget_window_rect(ctx: &egui::Context) -> Option<Rect> {
    let physical = widget_window_position()?;
    let ppp = ctx.pixels_per_point();
    Some(Rect::from_min_size(
        Pos2::new(physical.x / ppp, physical.y / ppp),
        Vec2::splat(WIDGET_SIZE),
    ))
}

#[cfg(not(windows))]
fn widget_window_rect(_: &egui::Context) -> Option<Rect> {
    None
}

/// Shows the drop-to-close target in its own small, click-through,
/// always-on-top window.
fn show_close_target(ctx: &egui::Context, target: Rect, hot: bool) {
    ctx.show_viewport_deferred(
        egui::ViewportId::from_hash_of("wispr-close-target"),
        egui::ViewportBuilder::default()
            .with_title("Wispr Local close target")
            .with_inner_size(target.size())
            .with_position(target.min)
            .with_decorations(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_active(false)
            .with_transparent(true)
            .with_mouse_passthrough(true),
        move |ctx, _class| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| paint_close_target(ui, hot));
        },
    );
}

fn paint_close_target(ui: &mut Ui, hot: bool) {
    let rect = ui.max_rect();
    let center = rect.center();
    let painter = ui.painter();
    let t = ui
        .ctx()
        .animate_bool_with_time(egui::Id::unique("close-target-hot"), hot, 0.10);
    let radius = rect.width().min(rect.height()) * 0.30;

    radial_glow(
        painter,
        center,
        radius + 22.0,
        Color32::from_rgba_unmultiplied(255, 122, 107, (10.0 + 26.0 * t) as u8),
    );
    painter.circle_filled(
        center,
        radius + 6.0,
        Color32::from_rgba_unmultiplied(21, 29, 38, 165),
    );
    painter.circle_stroke(
        center,
        radius + 6.0,
        Stroke::new(1.0, lerp_color(theme::STAGE_LINE, theme::RED_D, t)),
    );
    // Just a red dot in the middle of the circle.
    painter.circle_filled(
        center,
        4.0 + 2.0 * t,
        lerp_color(theme::RED_D.gamma_multiply(0.8), theme::RED_D, t),
    );
}

/// Right-now state of the physical left mouse button. The OS move loop
/// swallows the button-up, so egui's pointer state can go stale mid-drag.
#[cfg(windows)]
fn left_button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 }
}

#[cfg(not(windows))]
fn left_button_down() -> bool {
    true
}

#[cfg(windows)]
fn widget_hwnd() -> Option<windows::Win32::Foundation::HWND> {
    use windows::{
        core::BOOL,
        Win32::{
            Foundation::{HWND, LPARAM},
            UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, GetWindowThreadProcessId},
        },
    };

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            let slot = &mut *(lparam.0 as *mut Option<HWND>);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == std::process::id() {
                let mut buffer = [0u16; 64];
                let len = GetWindowTextW(hwnd, &mut buffer);
                if len > 0 {
                    let title = String::from_utf16_lossy(&buffer[..len as usize]);
                    if title == "Wispr Local widget" {
                        *slot = Some(hwnd);
                        return false.into();
                    }
                }
            }
            true.into()
        }
    }

    unsafe {
        let mut found: Option<HWND> = None;
        let _ = EnumWindows(Some(callback), LPARAM(&mut found as *mut _ as isize));
        found
    }
}

#[cfg(windows)]
pub fn widget_window_position() -> Option<egui::Pos2> {
    use windows::Win32::{Foundation::RECT, UI::WindowsAndMessaging::GetWindowRect};

    unsafe {
        let hwnd = widget_hwnd()?;
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).ok()?;
        Some(egui::pos2(rect.left as f32, rect.top as f32))
    }
}

#[cfg(windows)]
fn monitor_rect() -> Option<windows::Win32::Foundation::RECT> {
    use windows::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        },
    };

    unsafe {
        let hwnd = widget_hwnd()?;
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT::default(),
            rcWork: RECT::default(),
            dwFlags: 0,
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        Some(info.rcMonitor)
    }
}

#[cfg(not(windows))]
fn monitor_rect() -> Option<windows::Win32::Foundation::RECT> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_target_hit_test_follows_the_widget_center() {
        let target = Rect::from_center_size(egui::pos2(960.0, 990.0), Vec2::splat(148.0));
        let on_target = Rect::from_min_size(egui::pos2(908.0, 938.0), Vec2::splat(WIDGET_SIZE));
        let away = Rect::from_min_size(egui::pos2(200.0, 200.0), Vec2::splat(WIDGET_SIZE));
        assert!(close_hit(target, on_target));
        assert!(!close_hit(target, away));
    }

    fn run_widget(ctx: &egui::Context, state: &Arc<Mutex<WidgetState>>) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(104.0, 104.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| widget(ui, state));
        })
    }

    #[test]
    fn widget_done_state_paints_a_check() {
        let ctx = egui::Context::default();
        configure(&ctx);
        let state = Arc::new(Mutex::new(WidgetState::default()));

        // A first idle pass gives the state animations a zero baseline.
        let mut baseline = run_widget(&ctx, &state);
        baseline.textures_delta.clear();

        {
            let mut widget = state.lock().unwrap();
            widget.phase = WidgetPhase::Done;
            widget.started = Some(Instant::now() - std::time::Duration::from_millis(300));
        }
        let mut output = run_widget(&ctx, &state);
        output.textures_delta.clear();

        let segments = output
            .shapes
            .iter()
            .filter(|clipped| matches!(&clipped.shape, egui::Shape::LineSegment { .. }))
            .count();
        assert!(
            segments >= 2,
            "expected the check mark, found {segments} segments"
        );
    }
}
