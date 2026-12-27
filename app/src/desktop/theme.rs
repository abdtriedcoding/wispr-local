use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Stroke, StrokeKind,
    Ui, Vec2,
};

use crate::config::ThemeMode;

#[derive(Clone, Copy)]
pub struct Palette {
    pub is_dark: bool,
    pub bg: Color32,
    pub sidebar: Color32,
    pub surface: Color32,
    pub surface_hover: Color32,
    pub surface_inset: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub text_faint: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub live: Color32,
    pub live_soft: Color32,
    pub amber: Color32,
    pub amber_soft: Color32,
    pub ok: Color32,
    pub ok_soft: Color32,
    pub danger_bg: Color32,
    pub danger_border: Color32,
    pub stage_bg: Color32,
    pub stage_border: Color32,
    pub on_accent: Color32,
}

impl Palette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        }
    }

    pub const fn dark() -> Self {
        Self {
            is_dark: true,
            bg: Color32::from_rgb(15, 17, 21),            // #0F1115
            sidebar: Color32::from_rgb(19, 22, 28),       // #13161C
            surface: Color32::from_rgb(24, 27, 34),       // #181B22
            surface_hover: Color32::from_rgb(31, 35, 45), // #1F232D
            surface_inset: Color32::from_rgb(13, 15, 19), // #0D0F13
            border: Color32::from_rgb(39, 44, 56),        // #272C38
            border_strong: Color32::from_rgb(56, 63, 79), // #383F4F
            text: Color32::from_rgb(242, 244, 248),       // #F2F4F8
            text_muted: Color32::from_rgb(156, 165, 180), // #9CA5B4
            text_faint: Color32::from_rgb(122, 132, 149), // #7A8495
            accent: Color32::from_rgb(79, 140, 255),      // #4F8CFF
            accent_soft: Color32::from_rgba_premultiplied(20, 34, 62, 255),
            live: Color32::from_rgb(255, 90, 95),         // #FF5A5F
            live_soft: Color32::from_rgba_premultiplied(56, 22, 25, 255),
            amber: Color32::from_rgb(245, 183, 66),       // #F5B742
            amber_soft: Color32::from_rgba_premultiplied(52, 40, 18, 255),
            ok: Color32::from_rgb(56, 201, 138),          // #38C98A
            ok_soft: Color32::from_rgba_premultiplied(18, 45, 34, 255),
            danger_bg: Color32::from_rgb(48, 22, 24),
            danger_border: Color32::from_rgb(120, 44, 48),
            stage_bg: Color32::from_rgb(21, 24, 31),
            stage_border: Color32::from_rgb(44, 50, 64),
            on_accent: Color32::from_rgb(255, 255, 255),
        }
    }

    pub const fn light() -> Self {
        Self {
            is_dark: false,
            bg: Color32::from_rgb(246, 247, 250),           // #F6F7FA
            sidebar: Color32::from_rgb(239, 241, 246),      // #EFF1F6
            surface: Color32::from_rgb(255, 255, 255),      // #FFFFFF
            surface_hover: Color32::from_rgb(242, 244, 249),// #F2F4F9
            surface_inset: Color32::from_rgb(235, 238, 244),// #EBEEF4
            border: Color32::from_rgb(220, 225, 234),       // #DCE1EA
            border_strong: Color32::from_rgb(190, 198, 212),// #BEC6D4
            text: Color32::from_rgb(18, 22, 30),            // #12161E
            text_muted: Color32::from_rgb(84, 94, 112),     // #545E70
            text_faint: Color32::from_rgb(112, 122, 140),   // #707A8C
            accent: Color32::from_rgb(37, 99, 235),         // #2563EB
            accent_soft: Color32::from_rgb(224, 235, 255),
            live: Color32::from_rgb(225, 58, 66),           // #E13A42
            live_soft: Color32::from_rgb(254, 232, 233),
            amber: Color32::from_rgb(180, 112, 8),
            amber_soft: Color32::from_rgb(254, 243, 214),
            ok: Color32::from_rgb(20, 140, 88),
            ok_soft: Color32::from_rgb(222, 247, 235),
            danger_bg: Color32::from_rgb(254, 235, 236),
            danger_border: Color32::from_rgb(242, 180, 184),
            stage_bg: Color32::from_rgb(255, 255, 255),
            stage_border: Color32::from_rgb(214, 220, 232),
            on_accent: Color32::from_rgb(255, 255, 255),
        }
    }
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

fn install_font(
    fonts: &mut egui::FontDefinitions,
    key: &str,
    path: &str,
    family: FontFamily,
) {
    if let Ok(bytes) = std::fs::read(path) {
        fonts
            .font_data
            .insert(key.to_owned(), egui::FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, key.to_owned());
    }
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    install_font(
        &mut fonts,
        "segoe",
        r"C:\Windows\Fonts\segoeui.ttf",
        FontFamily::Proportional,
    );
    install_font(
        &mut fonts,
        "segoe-bold",
        r"C:\Windows\Fonts\segoeuib.ttf",
        FontFamily::Name("bold".into()),
    );
    install_font(
        &mut fonts,
        "consolas",
        r"C:\Windows\Fonts\consola.ttf",
        FontFamily::Monospace,
    );
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    fonts
        .families
        .entry(FontFamily::Name("bold".into()))
        .or_insert_with(|| fallback.clone());
    ctx.set_fonts(fonts);
}

pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) {
    let p = Palette::for_mode(mode);
    ctx.set_theme(if p.is_dark {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    });
    let mut visuals = if p.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.surface;
    visuals.extreme_bg_color = p.surface_inset;
    visuals.faint_bg_color = p.sidebar;
    visuals.override_text_color = Some(p.text);
    visuals.hyperlink_color = p.accent;
    visuals.selection.bg_fill = p.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0, p.accent);

    let w = &mut visuals.widgets;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.corner_radius = CornerRadius::same(10);

    w.inactive.bg_fill = p.surface;
    w.inactive.weak_bg_fill = p.surface_hover;
    w.inactive.bg_stroke = Stroke::new(1.0, p.border);
    w.inactive.corner_radius = CornerRadius::same(8);
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);

    w.hovered.bg_fill = p.surface_hover;
    w.hovered.weak_bg_fill = p.surface_hover;
    w.hovered.bg_stroke = Stroke::new(1.0, p.border_strong);
    w.hovered.corner_radius = CornerRadius::same(8);
    w.hovered.fg_stroke = Stroke::new(1.0, p.text);

    w.active.bg_fill = p.accent_soft;
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    w.active.corner_radius = CornerRadius::same(8);
    w.active.fg_stroke = Stroke::new(1.0, p.accent);

    ctx.set_visuals(visuals);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (egui::TextStyle::Heading, bold(19.0)),
            (egui::TextStyle::Body, body(13.5)),
            (egui::TextStyle::Monospace, mono(11.5)),
            (egui::TextStyle::Button, body(13.0)),
            (egui::TextStyle::Small, body(11.5)),
        ]
        .into();
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 6.0);
    });
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

pub fn paint_text(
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

pub fn paint_brand_mark(painter: &egui::Painter, rect: Rect, accent: Color32) {
    painter.rect_filled(rect, CornerRadius::same((rect.width() * 0.28) as u8), Color32::from_rgb(20, 25, 36));
    painter.rect_stroke(
        rect.shrink(0.5),
        CornerRadius::same((rect.width() * 0.28) as u8),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 28)),
        StrokeKind::Inside,
    );
    // Crisp symmetric acoustic waveform icon (5 bars).
    let cx = rect.center().x;
    let cy = rect.center().y;
    let heights = [0.22f32, 0.44, 0.56, 0.38, 0.20];
    let step = rect.width() * 0.145;
    let bw = (rect.width() * 0.085).max(1.8);
    for (i, hf) in heights.iter().enumerate() {
        let x = cx + (i as f32 - 2.0) * step;
        let h = rect.height() * hf;
        let col = if i == 2 {
            accent
        } else {
            Color32::from_rgb(238, 242, 248)
        };
        painter.rect_filled(
            Rect::from_center_size(Pos2::new(x, cy), Vec2::new(bw, h)),
            CornerRadius::same((bw * 0.5).ceil() as u8),
            col,
        );
    }
}

pub fn paint_mic_icon(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let stroke = Stroke::new((size * 0.075).clamp(1.2, 2.0), color);
    let cap_w = size * 0.30;
    let cap_h = size * 0.44;
    let cap = Rect::from_center_size(center - Vec2::new(0.0, size * 0.12), Vec2::new(cap_w, cap_h));
    painter.rect_filled(cap, CornerRadius::same((cap_w * 0.5) as u8), color);

    let arc_c = center + Vec2::new(0.0, size * 0.02);
    let r = size * 0.25;
    let mut prev = None;
    for i in 0..=16 {
        let a = std::f32::consts::PI * i as f32 / 16.0;
        let pt = arc_c + Vec2::new(a.cos() * r, a.sin() * r);
        if let Some(p) = prev {
            painter.line_segment([p, pt], stroke);
        }
        prev = Some(pt);
    }
    painter.line_segment(
        [arc_c + Vec2::new(0.0, r), arc_c + Vec2::new(0.0, r + size * 0.12)],
        stroke,
    );
}

pub fn paint_copy_icon(painter: &egui::Painter, center: Pos2, size: f32, color: Color32, bg: Color32) {
    let s = size * 0.54;
    let back = Rect::from_center_size(center + Vec2::new(s * 0.28, -s * 0.28), Vec2::splat(s));
    let front = Rect::from_center_size(center - Vec2::new(s * 0.14, -s * 0.14), Vec2::splat(s));
    let stroke = Stroke::new(1.4, color);
    painter.rect_stroke(back, CornerRadius::same(2), stroke, StrokeKind::Middle);
    painter.rect_filled(front, CornerRadius::same(2), bg);
    painter.rect_stroke(front, CornerRadius::same(2), stroke, StrokeKind::Middle);
}

pub fn paint_check_icon(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let stroke = Stroke::new((size * 0.14).clamp(1.6, 2.4), color);
    let a = center + Vec2::new(-size * 0.30, size * 0.02);
    let b = center + Vec2::new(-size * 0.06, size * 0.26);
    let c = center + Vec2::new(size * 0.32, -size * 0.26);
    painter.line_segment([a, b], stroke);
    painter.line_segment([b, c], stroke);
}

pub fn paint_trash_icon(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let stroke = Stroke::new(1.35, color);
    let w = size * 0.52;
    let top_y = center.y - size * 0.22;
    painter.line_segment(
        [Pos2::new(center.x - w * 0.65, top_y), Pos2::new(center.x + w * 0.65, top_y)],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(center.x - w * 0.25, top_y - size * 0.12),
            Pos2::new(center.x + w * 0.25, top_y - size * 0.12),
        ],
        stroke,
    );
    let body_r = Rect::from_min_max(
        Pos2::new(center.x - w * 0.48, top_y + 1.0),
        Pos2::new(center.x + w * 0.48, center.y + size * 0.34),
    );
    painter.rect_stroke(body_r, CornerRadius::same(2), stroke, StrokeKind::Middle);
}

pub fn paint_spinner(painter: &egui::Painter, center: Pos2, radius: f32, time: f32, color: Color32) {
    let segs = 22;
    let span = std::f32::consts::TAU * 0.72;
    let rot = time * 4.2;
    for i in 0..segs {
        let t = i as f32 / segs as f32;
        let a0 = rot + t * span;
        let a1 = a0 + span / segs as f32 * 0.85;
        painter.line_segment(
            [
                center + Vec2::new(a0.cos(), a0.sin()) * radius,
                center + Vec2::new(a1.cos(), a1.sin()) * radius,
            ],
            Stroke::new(2.2, color.gamma_multiply(t.powf(1.3))),
        );
    }
}

pub fn paint_keycap(painter: &egui::Painter, p: &Palette, label: &str, left_x: f32, center_y: f32, active: bool) -> f32 {
    let galley = painter.layout_no_wrap(
        label.to_owned(),
        mono(10.5),
        if active { p.live } else { p.text_muted },
    );
    let w = galley.size().x + 14.0;
    let h = 21.0;
    let rect = Rect::from_min_size(Pos2::new(left_x, center_y - h * 0.5), Vec2::new(w, h));
    painter.rect_filled(
        rect,
        CornerRadius::same(5),
        if active { p.live_soft } else { p.surface_inset },
    );
    painter.rect_stroke(
        rect.shrink(0.5),
        CornerRadius::same(5),
        Stroke::new(1.0, if active { p.live.gamma_multiply(0.65) } else { p.border_strong }),
        StrokeKind::Inside,
    );
    painter.galley(rect.center() - galley.size() * 0.5, galley, if active { p.live } else { p.text_muted });
    w
}

pub fn toggle_switch(ui: &mut Ui, id: &'static str, on: &mut bool, p: &Palette) -> bool {
    let size = Vec2::new(36.0, 20.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let mut changed = false;
    if resp.clicked() {
        *on = !*on;
        changed = true;
    }
    let t = ui.ctx().animate_bool_with_time(egui::Id::unique(id), *on, 0.14);
    let track_off = if p.is_dark {
        Color32::from_rgb(52, 58, 72)
    } else {
        Color32::from_rgb(200, 208, 222)
    };
    let track = lerp_color(track_off, p.accent, t);
    ui.painter().rect_filled(rect, CornerRadius::same(10), track);
    let knob_x = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), t);
    ui.painter().circle_filled(Pos2::new(knob_x, rect.center().y), 7.0, Color32::WHITE);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    changed
}

pub fn pill_chip(ui: &mut Ui, p: &Palette, label: &str, active: bool, active_color: Color32) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        body(11.5),
        if active { active_color } else { p.text_muted },
    );
    let size = galley.size() + Vec2::new(18.0, 10.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let bg = if active {
        active_color.gamma_multiply(if p.is_dark { 0.16 } else { 0.12 })
    } else if resp.hovered() {
        p.surface_hover
    } else {
        Color32::TRANSPARENT
    };
    let border = if active {
        active_color.gamma_multiply(0.55)
    } else {
        p.border
    };
    ui.painter().rect_filled(rect, CornerRadius::same(12), bg);
    ui.painter()
        .rect_stroke(rect.shrink(0.5), CornerRadius::same(12), Stroke::new(1.0, border), StrokeKind::Inside);
    ui.painter().galley(
        rect.center() - galley.size() * 0.5,
        galley,
        if active { active_color } else { p.text_muted },
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}
