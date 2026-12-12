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
    /// A manual drag is in flight (the window follows the pointer).
    pub dragging: bool,
    /// Outer top-left when the drag started.
    pub drag_target_pos: Option<Pos2>,
    /// Pointer position in monitor space when the drag started. Egui pointer
    /// coordinates are window-local, so screen space must be reconstructed
    /// per frame (outer.min + local) - local deltas/totals saturate once the
    /// window follows the cursor.
    pub drag_press_screen: Option<Pos2>,
    pub drag_current_pos: Option<Pos2>,
    /// The widget was dropped on the close target - the app should quit.
    pub close_requested: bool,
    /// The ✕ button on the recording bar - discard the take.
    pub cancel_requested: bool,
    /// Window centre (monitor points) that shape changes grow/shrink around.
    pub anchor_center: Option<Pos2>,
    /// Last window size/position sent via viewport commands.
    pub last_sent_size: Option<Vec2>,
    pub last_sent_pos: Option<Pos2>,
    /// Shape kind at the last anchor: 0 pill, 1 mic circle, 2 recording bar.
    pub last_size_kind: u8,
    pub was_dragging: bool,
    /// Hover hysteresis latch: entered over the pill, only released when the
    /// pointer leaves a zone that fully contains both pill and mic shapes.
    /// (Without it, a cursor near the pill's wide ends expands the widget,
    /// the narrower mic window shrinks out from under the cursor, and the
    /// widget strobes pill↔mic forever.)
    pub hover_active: bool,
}

/// Floating widget window sizes (points), per shape. The window itself
/// resizes centre-anchored so the idle pill never blocks clicks meant for
/// the apps underneath it. Each size includes a little padding for the
/// shadow/glow around the painted shape.
pub const WIDGET_PILL_WINDOW: Vec2 = Vec2::new(60.0, 24.0);
pub const WIDGET_MIC_WINDOW: Vec2 = Vec2::new(44.0, 44.0);
pub const WIDGET_BAR_WINDOW: Vec2 = Vec2::new(200.0, 48.0);
/// Painted shapes, centred in their windows.
pub const WIDGET_PILL_RECT: Vec2 = Vec2::new(52.0, 16.0);
pub const WIDGET_BAR_RECT: Vec2 = Vec2::new(196.0, 44.0);
pub const WIDGET_MIC_DIAMETER: f32 = 40.0;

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

fn lerp_vec2(a: Vec2, b: Vec2, t: f32) -> Vec2 {
    a + (b - a) * t.clamp(0.0, 1.0)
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

/// A row of voice bars filling `rect`, breathing with the mic level. The
/// middle bars run taller so the wave reads as one gesture, not a metronome.
fn wave_bars(
    painter: &egui::Painter,
    rect: Rect,
    time: f32,
    level: f32,
    strength: f32,
) {
    let bars = ((rect.width() / 11.0) as usize).clamp(5, 15);
    let bar_w = 3.0;
    let gap = if bars > 1 {
        (rect.width() - bars as f32 * bar_w) / (bars as f32 - 1.0)
    } else {
        0.0
    };
    let total = bars as f32 * bar_w + (bars as f32 - 1.0) * gap;
    let x0 = rect.center().x - total / 2.0;
    let live = (level * 6.0).clamp(0.0, 1.0);
    let color = lerp_color(theme::AMBER_D, theme::SIGNAL_D, live);
    for i in 0..bars {
        let wobble = (time * 5.0 - i as f32 * 0.9).sin() * 0.5 + 0.5;
        let phase = if bars > 1 {
            i as f32 / (bars as f32 - 1.0)
        } else {
            0.5
        };
        let center_bias = 1.0 - (phase - 0.5).abs() * 0.6;
        let height = (rect.height()
            * (0.28 + 0.52 * live)
            * (0.35 + 0.65 * wobble)
            * center_bias)
            .clamp(3.0, rect.height());
        let x = x0 + i as f32 * (bar_w + gap) + bar_w / 2.0;
        painter.rect_filled(
            Rect::from_center_size(egui::pos2(x, rect.center().y), Vec2::new(bar_w, height)),
            CornerRadius::same(2),
            color.gamma_multiply(strength),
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
            "Tap Ctrl+Alt anywhere, or press the button below.".to_owned(),
        ),
        Status::Recording => (
            format_timer(seconds),
            mono(27.0),
            theme::SIGNAL_D,
            // Live captions (streaming Parakeet): show the newest words in
            // place of the hint while they arrive. Tail-capped so long
            // dictation stays inside the fixed stage box.
            if app.preview_text.trim().is_empty() {
                "Listening — tap Ctrl+Alt or the button to stop.".to_owned()
            } else {
                let text = app.preview_text.trim();
                let skip = text.chars().count().saturating_sub(160);
                text.chars().skip(skip).collect()
            },
        ),
        Status::Transcribing => {
            let dots = 1 + (time * 2.4) as usize % 4;
            (
                format!("Working{}", ".".repeat(dots)),
                display(27.0),
                theme::AMBER_D,
                "Turning speech into text on this device.".to_owned(),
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

/// The floating dictation widget.
///
/// Idle it is just a small pill. Hovering the pill grows it into a small
/// mic button; clicking the mic starts recording and grows it into a bar:
/// [✕] [live wave] [✓] — ✕ discards the take, ✓ transcribes it. While
/// transcribing the bar shows a spinner, then flashes a check and shrinks
/// back to the pill. The window itself resizes (centre-anchored) to fit
/// each shape, so the idle pill never blocks clicks for other apps.
///
/// Dragging still works from anywhere that is not a button; dropping the
/// widget on the close target at the bottom of the screen quits the app.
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

    // Install the shadow-removing subclass from this (window-owning) thread.
    suppress_window_shadow("Wispr Local widget");

    // --- Shape factors ----------------------------------------------------
    // hover_t: pill -> mic circle (also drives the done/error circle).
    // rec_t:   mic circle -> recording bar.
    let pointer = ui.input(|i| i.pointer.interact_pos());
    // Hover hysteresis: latch on when the pointer enters the (pill-sized)
    // window, release only when it leaves a zone covering BOTH shapes. The
    // pill window is wider than the mic window, so a plain over-window test
    // would oscillate at the pill's left/right ends.
    let expanded_zone = Rect::from_center_size(
        center,
        Vec2::new(
            WIDGET_PILL_WINDOW.x.max(WIDGET_MIC_WINDOW.x),
            WIDGET_PILL_WINDOW.y.max(WIDGET_MIC_WINDOW.y),
        ),
    );
    let hover_active = {
        let mut active = state.lock().unwrap().hover_active;
        if phase != WidgetPhase::Idle {
            active = false;
        } else if active {
            active = pointer.map(|pos| expanded_zone.contains(pos)).unwrap_or(false);
        } else {
            active = pointer
                .map(|pos| full.shrink(3.0).contains(pos))
                .unwrap_or(false);
        }
        state.lock().unwrap().hover_active = active;
        active
    };
    let hover_target = hover_active
        || matches!(phase, WidgetPhase::Done | WidgetPhase::Error);
    let hover_t = ctx.animate_bool_with_time(egui::Id::unique("widget-hover"), hover_target, 0.16);
    let rec_t = ctx.animate_bool_with_time(
        egui::Id::unique("widget-rec"),
        matches!(phase, WidgetPhase::Recording | WidgetPhase::Processing),
        0.20,
    );
    let done_t = ctx.animate_bool_with_time(
        egui::Id::unique("widget-done"),
        phase == WidgetPhase::Done,
        0.18,
    );
    let err_t = ctx.animate_bool_with_time(
        egui::Id::unique("widget-err"),
        phase == WidgetPhase::Error,
        0.18,
    );
    let e_hover = ease_out_cubic(hover_t);
    let e_rec = ease_out_cubic(rec_t);
    // During a drag the widget stays in its pill shape: no hover morph
    // mid-drag (the window is frozen at pill size for the whole gesture).
    let e_hover = if dragging { 0.0 } else { e_hover };

    let content_size = lerp_vec2(
        lerp_vec2(WIDGET_PILL_RECT, Vec2::splat(WIDGET_MIC_DIAMETER), e_hover),
        WIDGET_BAR_RECT,
        e_rec,
    );
    let desired_size = lerp_vec2(
        lerp_vec2(WIDGET_PILL_WINDOW, WIDGET_MIC_WINDOW, e_hover),
        WIDGET_BAR_WINDOW,
        e_rec,
    );
    let content_rect = Rect::from_center_size(center, content_size);
    let corner = CornerRadius::same((content_size.y / 2.0) as u8);

    // Action hit rects for the current shape.
    let mic_hit = Rect::from_center_size(
        center,
        Vec2::new(
            56.0 + (44.0 - 56.0) * e_hover,
            20.0 + (44.0 - 20.0) * e_hover,
        ),
    );
    let btn_d = 32.0 * (0.6 + 0.4 * e_rec);
    let cancel_center = egui::pos2(content_rect.left() + 6.0 + btn_d / 2.0, center.y);
    let confirm_center = egui::pos2(content_rect.right() - 6.0 - btn_d / 2.0, center.y);
    let cancel_rect = Rect::from_center_size(cancel_center, Vec2::splat(btn_d));
    let confirm_rect = Rect::from_center_size(confirm_center, Vec2::splat(btn_d));
    let buttons_live = phase == WidgetPhase::Recording && rec_t > 0.6;
    // Dragging arms from anywhere except the ✕/✓ buttons. The mic/pill do
    // not suppress it: egui's drag threshold means a clean click (press and
    // release without moving) still clicks the mic, while press-and-move
    // drags the window — which is how the pill gets repositioned.
    let pointer_over_button = buttons_live
        && pointer
            .map(|pos| cancel_rect.contains(pos) || confirm_rect.contains(pos))
            .unwrap_or(false);

    // --- Dragging + mic tap ----------------------------------------------
    // One combined widget over the whole window: a tap clicks the mic, a
    // press-and-move drags. (Separate click/drag widgets stacked would make
    // the topmost win the press, so centre-presses could never drag.)
    let drag = ui.interact(full, egui::Id::unique("widget-drag"), Sense::click_and_drag());
    if drag.drag_started() && !pointer_over_button {
        let mut st = state.lock().unwrap();
        st.dragging = true;
        // Shrink to the pill for the drag itself (idle shapes only): a
        // steady small handle instead of a hover-morphing mic circle that
        // would overlap the drop target in a muddle.
        if phase == WidgetPhase::Idle {
            if let Some(rect) = ctx.input(|i| i.viewport().outer_rect) {
                let monitor = ctx.input(|i| i.viewport().monitor_size);
                let mut pos = rect.center() - WIDGET_PILL_WINDOW / 2.0;
                if let Some(monitor) = monitor {
                    pos.x = pos.x.clamp(0.0, (monitor.x - WIDGET_PILL_WINDOW.x).max(0.0));
                    pos.y = pos.y.clamp(0.0, (monitor.y - WIDGET_PILL_WINDOW.y).max(0.0));
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(WIDGET_PILL_WINDOW));
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
                st.drag_target_pos = Some(pos);
                st.drag_current_pos = Some(pos);
                st.drag_press_screen = pointer.map(|p| rect.min + p.to_vec2());
            }
        }
    }

    // Dragging moves the window manually (OuterPosition per frame) instead
    // of the native StartDrag move loop: that loop is modal and freezes
    // every viewport, so the close target could never repaint or turn red
    // while you drag over it. Manual dragging keeps both windows live, the
    // target tracks the widget in real time, and the drop is judged live.
    let dragging = dragging || state.lock().unwrap().dragging;
    if dragging {
        let target = close_target_rect(&ctx);
        let outer = ctx.input(|i| i.viewport().outer_rect);
        let monitor = ctx.input(|i| i.viewport().monitor_size);
        let win_size = outer.map(|rect| rect.size()).unwrap_or(desired_size);
        let mut st = state.lock().unwrap();
        if st.drag_target_pos.is_none() {
            st.drag_target_pos = outer.map(|rect| rect.min);
            st.drag_current_pos = st.drag_target_pos;
            st.drag_press_screen = match (outer, pointer) {
                (Some(rect), Some(local)) => Some(rect.min + local.to_vec2()),
                _ => None,
            };
        }
        if drag.dragged() {
            if let (Some(start), Some(press_screen), Some(rect), Some(local)) = (
                st.drag_target_pos,
                st.drag_press_screen,
                outer,
                pointer,
            ) {
                // Pointer in monitor space: window-local pos plus the
                // window's current outer top-left (same frame's input, so
                // the pair is consistent even as the window moves).
                let screen_now = rect.min + local.to_vec2();
                let mut next = start + (screen_now - press_screen);
                if let Some(monitor) = monitor {
                    next.x = next.x.clamp(0.0, (monitor.x - win_size.x).max(0.0));
                    next.y = next.y.clamp(0.0, (monitor.y - win_size.y).max(0.0));
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(next));
                st.drag_current_pos = Some(next);
            }
        }
        let win_rect = st
            .drag_current_pos
            .map(|pos| Rect::from_min_size(pos, win_size));
        let hot = win_rect.map(|rect| close_hit(target, rect)).unwrap_or(false);
        drop(st);
        show_close_target(&ctx, target, hot);
        if drag.drag_stopped() {
            if hot {
                state.lock().unwrap().close_requested = true;
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
            let mut st = state.lock().unwrap();
            st.dragging = false;
            st.drag_target_pos = None;
            st.drag_press_screen = None;
            st.drag_current_pos = None;
        }
    }

    // --- Resize the window to the current shape (centre-anchored) -------
    let kind: u8 = if matches!(
        phase,
        WidgetPhase::Recording | WidgetPhase::Processing
    ) {
        2
    } else if hover_target {
        1
    } else {
        0
    };
    apply_widget_size(&ctx, state, desired_size, kind, dragging);

    // --- Buttons ---------------------------------------------------------
    let mic_hovered = phase == WidgetPhase::Idle
        && pointer.map(|pos| mic_hit.contains(pos)).unwrap_or(false);
    let cancel_resp = if buttons_live {
        Some(ui.interact(
            cancel_rect,
            egui::Id::unique("widget-cancel"),
            Sense::click(),
        ))
    } else {
        None
    };
    let confirm_resp = if buttons_live {
        Some(ui.interact(
            confirm_rect,
            egui::Id::unique("widget-confirm"),
            Sense::click(),
        ))
    } else {
        None
    };
    let cancel_hover = ctx.animate_bool_with_time(
        egui::Id::unique("widget-cancel-hover"),
        cancel_resp.as_ref().map(|r| r.hovered()).unwrap_or(false),
        0.12,
    );
    let confirm_hover = ctx.animate_bool_with_time(
        egui::Id::unique("widget-confirm-hover"),
        confirm_resp.as_ref().map(|r| r.hovered()).unwrap_or(false),
        0.12,
    );

    // --- Paint ------------------------------------------------------------
    let painter = ui.painter().clone();

    // Soft shadow under the shape.
    painter.rect_filled(
        content_rect.translate(Vec2::new(0.0, 2.0)),
        corner,
        Color32::from_black_alpha(64),
    );
    if rec_t > 0.01 {
        radial_glow(
            &painter,
            center,
            content_rect.width() * 0.55,
            Color32::from_rgba_unmultiplied(240, 78, 20, (20.0 * rec_t) as u8),
        );
    }
    painter.rect_filled(content_rect, corner, theme::STAGE);
    painter.rect_stroke(
        content_rect.shrink(0.5),
        corner,
        Stroke::new(
            1.0,
            lerp_color(
                theme::STAGE_LINE,
                theme::SIGNAL_D,
                (rec_t * 0.85 + if dragging { 0.3 } else { 0.0 }).min(1.0),
            ),
        ),
        StrokeKind::Inside,
    );

    // Expanding pulse outline while recording.
    if rec_t > 0.01 && phase == WidgetPhase::Recording {
        let pulse = (time * 1.25).fract();
        let grow = 1.0 + pulse * 2.5;
        painter.rect_stroke(
            content_rect.expand(grow),
            CornerRadius::same((content_size.y / 2.0 + grow) as u8),
            Stroke::new(
                1.4,
                theme::SIGNAL_D.gamma_multiply((1.0 - pulse) * 0.45 * rec_t),
            ),
            StrokeKind::Middle,
        );
    }

    // Idle pill dot, fading out as the shape grows into the mic circle.
    let dot_alpha = (1.0 - e_hover) * (1.0 - e_rec);
    if dot_alpha > 0.01 {
        painter.circle_filled(
            center,
            3.0,
            theme::SIGNAL_D.gamma_multiply(dot_alpha * 0.9),
        );
    }
    // Mic icon while growing into / sitting in the hover circle.
    let mic_alpha = e_hover * (1.0 - e_rec);
    if mic_alpha > 0.01 {
        let size = 14.0 + (24.0 - 14.0) * e_hover;
        mic_icon(
            &painter,
            center,
            size,
            theme::STAGE_TEXT.gamma_multiply(mic_alpha),
        );
    }

    // Recording bar contents: [✕] [wave] [✓]. Processing keeps the bar,
    // dims the buttons and spins where the wave was.
    if rec_t > 0.01 {
        let processing = phase == WidgetPhase::Processing;
        let btn_alpha = rec_t * if processing { 0.35 } else { 1.0 };

        let cancel_fill = lerp_color(
            theme::STAGE_2,
            Color32::from_rgb(80, 38, 32),
            cancel_hover,
        );
        painter.circle_filled(
            cancel_center,
            btn_d / 2.0,
            cancel_fill.gamma_multiply(btn_alpha),
        );
        cross_icon(
            &painter,
            cancel_center,
            12.0,
            theme::RED_D.gamma_multiply(btn_alpha * (0.75 + 0.25 * cancel_hover)),
            1.0,
        );

        let confirm_fill = lerp_color(theme::SIGNAL, theme::SIGNAL_D, confirm_hover);
        painter.circle_filled(
            confirm_center,
            btn_d / 2.0 * (1.0 + 0.05 * confirm_hover),
            confirm_fill.gamma_multiply(btn_alpha),
        );
        check_icon(
            &painter,
            confirm_center,
            16.0,
            theme::STAGE_TEXT.gamma_multiply(btn_alpha),
            1.0,
        );

        let wave_rect = Rect::from_min_max(
            egui::pos2(
                cancel_rect.right() + 8.0,
                center.y - (content_size.y - 18.0) / 2.0,
            ),
            egui::pos2(
                confirm_rect.left() - 8.0,
                center.y + (content_size.y - 18.0) / 2.0,
            ),
        );
        if processing {
            spinner_arc(
                &painter,
                wave_rect.center(),
                11.0,
                time,
                theme::AMBER_D.gamma_multiply(rec_t),
            );
        } else {
            wave_bars(&painter, wave_rect, time, level, rec_t);
        }
    }

    if phase == WidgetPhase::Done || done_t > 0.01 {
        let progress = ((elapsed - 0.05) / 0.35).clamp(0.0, 1.0);
        let alpha = if phase == WidgetPhase::Done { 1.0 } else { done_t };
        check_icon(
            &painter,
            center,
            17.0,
            theme::GREEN_D.gamma_multiply(alpha),
            progress.max(if phase == WidgetPhase::Done { 0.0 } else { 1.0 }),
        );
    }
    if phase == WidgetPhase::Error || err_t > 0.01 {
        let alpha = if phase == WidgetPhase::Error { 1.0 } else { err_t };
        let progress = if phase == WidgetPhase::Error {
            ((elapsed - 0.05) / 0.30).clamp(0.0, 1.0)
        } else {
            1.0
        };
        cross_icon(
            &painter,
            center,
            15.0,
            theme::RED_D.gamma_multiply(alpha),
            progress,
        );
    }

    // --- Cursors and clicks ----------------------------------------------
    let action_hovered = mic_hovered
        || cancel_resp.as_ref().map(|r| r.hovered()).unwrap_or(false)
        || confirm_resp.as_ref().map(|r| r.hovered()).unwrap_or(false);
    if action_hovered {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    // The requests are handled by the root viewport's logic pass - make sure
    // it ticks even when the dashboard is hidden in the tray.
    if phase == WidgetPhase::Idle && drag.clicked() {
        state.lock().unwrap().toggle_requested = true;
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
    if confirm_resp.map(|r| r.clicked()).unwrap_or(false) {
        // ✓ - stop and transcribe (same path as a mic click while recording).
        state.lock().unwrap().toggle_requested = true;
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
    if cancel_resp.map(|r| r.clicked()).unwrap_or(false) {
        // ✕ - throw the take away.
        state.lock().unwrap().cancel_requested = true;
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
    if drag.hovered() && !action_hovered {
        ctx.set_cursor_icon(egui::CursorIcon::Grab);
    }
}

/// Resizes the widget window to `desired`, growing/shrinking around a fixed
/// anchor centre so the shape never jumps around on screen. The anchor is
/// re-taken from the real window position whenever the shape kind changes
/// (pill ↔ mic ↔ bar) or a drag ends; while dragging, no resize is sent.
fn apply_widget_size(
    ctx: &egui::Context,
    state: &Arc<Mutex<WidgetState>>,
    desired: Vec2,
    kind: u8,
    dragging: bool,
) {
    let outer = ctx.input(|i| i.viewport().outer_rect);
    let monitor = ctx.input(|i| i.viewport().monitor_size);
    let mut state = state.lock().unwrap();
    if state.was_dragging && !dragging {
        state.anchor_center = outer.map(|rect| rect.center());
        state.last_sent_size = None;
        state.last_sent_pos = None;
    }
    if state.anchor_center.is_none() || state.last_size_kind != kind {
        if let Some(rect) = outer {
            state.anchor_center = Some(rect.center());
        }
        state.last_sent_size = None;
        state.last_sent_pos = None;
        state.last_size_kind = kind;
    }
    state.was_dragging = dragging;
    if dragging {
        return;
    }
    let Some(anchor) = state.anchor_center else {
        return;
    };
    let mut pos = anchor - desired / 2.0;
    if let Some(monitor) = monitor {
        pos.x = pos.x.clamp(0.0, (monitor.x - desired.x).max(0.0));
        pos.y = pos.y.clamp(0.0, (monitor.y - desired.y).max(0.0));
    }
    let size_changed = state
        .last_sent_size
        .map(|size| (size - desired).length() > 1.0)
        .unwrap_or(true);
    let pos_changed = state
        .last_sent_pos
        .map(|sent| (sent - pos).length() > 1.0)
        .unwrap_or(true);
    if size_changed || pos_changed {
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(desired));
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
        state.last_sent_size = Some(desired);
        state.last_sent_pos = Some(pos);
    }
}

// ---------------------------------------------------------------------------
// Drag-to-close
// ---------------------------------------------------------------------------

/// Edge of the "drop to close" target window, in points. Kept small to
/// match the pill widget - it is a modest circle, not a giant square.
const CLOSE_TARGET_SIZE: f32 = 84.0;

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
            monitor.bottom() - 40.0 - CLOSE_TARGET_SIZE / 2.0,
        ),
        Vec2::splat(CLOSE_TARGET_SIZE),
    )
}

/// Whether a widget dropped at `widget_rect` should close the app.
fn close_hit(target: Rect, widget_rect: Rect) -> bool {
    target.expand(14.0).contains(widget_rect.center())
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
            .with_has_shadow(false)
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
    suppress_window_shadow("Wispr Local close target");
    let rect = ui.max_rect();
    let center = rect.center();
    let painter = ui.painter();
    let t = ui
        .ctx()
        .animate_bool_with_time(egui::Id::unique("close-target-hot"), hot, 0.12);
    // Same visual language as the widget: dark disc, hairline stroke, one
    // signal dot. Hovering/dropping over it warms the disc to dark red, the
    // stroke goes red, a ring appears and the dot grows.
    let radius = rect.width().min(rect.height()) * 0.33 * (1.0 + 0.10 * t);

    radial_glow(
        painter,
        center,
        radius + 18.0,
        Color32::from_rgba_unmultiplied(255, 122, 107, (10.0 + 24.0 * t) as u8),
    );
    painter.circle_filled(
        center,
        radius,
        lerp_color(
            Color32::from_rgba_unmultiplied(21, 29, 38, 205),
            Color32::from_rgba_unmultiplied(66, 32, 28, 235),
            t,
        ),
    );
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(1.0, lerp_color(theme::STAGE_LINE, theme::RED_D, t)),
    );
    if t > 0.01 {
        painter.circle_stroke(
            center,
            radius + 5.0,
            Stroke::new(1.0, theme::RED_D.gamma_multiply(0.5 * t)),
        );
    }
    // The dot fades out as the target heats up: by then the dragged pill
    // covers the centre, and a dot bleeding through it looks like a smudge.
    painter.circle_filled(
        center,
        3.0 * (1.0 - 0.6 * t),
        theme::RED_D.gamma_multiply(0.55 * (1.0 - t)),
    );
}

#[cfg(windows)]
fn widget_hwnd() -> Option<windows::Win32::Foundation::HWND> {
    window_hwnd("Wispr Local widget")
}

/// Finds this process's window with the given title, if it exists yet.
#[cfg(windows)]
fn window_hwnd(title: &str) -> Option<windows::Win32::Foundation::HWND> {
    use windows::{
        core::BOOL,
        Win32::{
            Foundation::{HWND, LPARAM},
            UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, GetWindowThreadProcessId},
        },
    };

    struct FindWindow<'a> {
        title: &'a str,
        found: Option<HWND>,
    }

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            let state = &mut *(lparam.0 as *mut FindWindow);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == std::process::id() {
                let mut buffer = [0u16; 64];
                let len = GetWindowTextW(hwnd, &mut buffer);
                if len > 0 {
                    let title = String::from_utf16_lossy(&buffer[..len as usize]);
                    if title == state.title {
                        state.found = Some(hwnd);
                        return false.into();
                    }
                }
            }
            true.into()
        }
    }

    unsafe {
        let mut state = FindWindow {
            title,
            found: None,
        };
        let _ = EnumWindows(
            Some(callback),
            LPARAM(&mut state as *mut FindWindow as isize),
        );
        state.found
    }
}

/// Removes the DWM frame/shadow from one of our undecorated windows.
///
/// egui-winit always requests winit's "undecorated shadow" for undecorated
/// windows (it ignores the builder's has_shadow), which draws a faint
/// rectangular outline at the window edge. The widget window is mostly
/// transparent padding around the pill, so that outline reads as an ugly
/// box around it.
///
/// winit implements that shadow by growing the proposed client rect by 1px
/// top/bottom in WM_NCCALCSIZE, leaving a 1px non-client strip for DWM to
/// draw the frame in. The subclass below runs after winit's handler and
/// takes those 1px back, leaving no non-client area - and no shadow.
/// Installed once per window handle. MUST be called from the thread that
/// owns the window (the egui UI thread): SetWindowSubclass silently fails
/// from other threads. Callers therefore invoke it from the widget/close
/// target paint paths; it is a cheap atomic check once installed.
#[cfg(windows)]
pub fn suppress_window_shadow(title: &str) {
    use std::sync::atomic::{AtomicIsize, Ordering};

    use windows::Win32::UI::Shell::SetWindowSubclass;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, SWP_FRAMECHANGED, SWP_NOZORDER, SWP_NOMOVE, SWP_NOSIZE,
    };

    static WIDGET_INSTALLED: AtomicIsize = AtomicIsize::new(0);
    static CLOSE_TARGET_INSTALLED: AtomicIsize = AtomicIsize::new(0);
    let installed = if title == "Wispr Local widget" {
        &WIDGET_INSTALLED
    } else {
        &CLOSE_TARGET_INSTALLED
    };
    let known = installed.load(Ordering::SeqCst);
    // The widget window lives for the whole session: fast-path once done.
    // The close target is destroyed/recreated every drag, so its handle
    // must be re-resolved (and re-subclassed) whenever it changes.
    if title == "Wispr Local widget" && known != 0 {
        return;
    }

    let Some(hwnd) = window_hwnd(title) else {
        return;
    };
    if known == hwnd.0 as isize {
        return;
    }
    unsafe {
        let ok = SetWindowSubclass(hwnd, Some(no_shadow_subclass_proc), 0x5749_5350, 0);
        if !ok.as_bool() {
            return;
        }
        installed.store(hwnd.0 as isize, Ordering::SeqCst);
        // Force a non-client recalc so the shadow tweak is re-evaluated
        // (and undone by the subclass) right away, not at the next resize.
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
        );
    }
}

#[cfg(windows)]
unsafe extern "system" fn no_shadow_subclass_proc(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
    _uid_subclass: usize,
    _ref_data: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::Shell::DefSubclassProc;
    use windows::Win32::UI::WindowsAndMessaging::{
        IsZoomed, NCCALCSIZE_PARAMS, WM_NCCALCSIZE,
    };

    let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
    if msg == WM_NCCALCSIZE && wparam.0 != 0 && !unsafe { IsZoomed(hwnd) }.as_bool() {
        let params = lparam.0 as *mut NCCALCSIZE_PARAMS;
        if !params.is_null() {
            unsafe {
                (*params).rgrc[0].top -= 1;
                (*params).rgrc[0].bottom -= 1;
            }
        }
    }
    result
}

#[cfg(not(windows))]
pub fn suppress_window_shadow(_title: &str) {}

/// The widget window's physical rect (left, top, right, bottom), in pixels.
#[cfg(windows)]
pub fn widget_window_physical_rect() -> Option<(f32, f32, f32, f32)> {
    use windows::Win32::{Foundation::RECT, UI::WindowsAndMessaging::GetWindowRect};

    unsafe {
        let hwnd = widget_hwnd()?;
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).ok()?;
        Some((
            rect.left as f32,
            rect.top as f32,
            rect.right as f32,
            rect.bottom as f32,
        ))
    }
}

#[cfg(not(windows))]
pub fn widget_window_physical_rect() -> Option<(f32, f32, f32, f32)> {
    None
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
        let target =
            Rect::from_center_size(egui::pos2(960.0, 990.0), Vec2::splat(CLOSE_TARGET_SIZE));
        let on_target =
            Rect::from_min_size(egui::pos2(928.0, 976.0), Vec2::new(60.0, 24.0));
        let away = Rect::from_min_size(egui::pos2(200.0, 200.0), Vec2::new(64.0, 28.0));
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
