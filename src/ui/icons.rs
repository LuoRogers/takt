use std::f32::consts::{FRAC_PI_2, PI, TAU};

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};

use crate::ui::window::top_bar::{BG_HOVER, TEXT_MUTED, TEXT_PRIMARY};

pub fn icon_btn(
    ui: &mut egui::Ui,
    size: Vec2,
    active: bool,
    fg_idle: Color32,
    fg_active: Color32,
    paint: impl FnOnce(&egui::Painter, Pos2, Color32),
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = resp.hovered();
    if active {
        let active_bg = Color32::from_rgba_unmultiplied(
            fg_active.r(),
            fg_active.g(),
            fg_active.b(),
            if hovered { 38 } else { 26 },
        );
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), active_bg);
    } else if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), BG_HOVER);
    }
    let color = if active {
        fg_active
    } else if hovered {
        TEXT_PRIMARY
    } else {
        fg_idle
    };
    paint(ui.painter(), rect.center(), color);
    resp
}

pub fn paint_plus(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.4, color);
    p.line_segment([Pos2::new(c.x - 4.0, c.y), Pos2::new(c.x + 4.0, c.y)], s);
    p.line_segment([Pos2::new(c.x, c.y - 4.0), Pos2::new(c.x, c.y + 4.0)], s);
}

pub fn paint_cross(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.3, color);
    let d = 3.2;
    p.line_segment(
        [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
        s,
    );
    p.line_segment(
        [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
        s,
    );
}

pub fn paint_chevron_up(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.3, color);
    p.line_segment(
        [Pos2::new(c.x - 3.2, c.y + 1.4), Pos2::new(c.x, c.y - 1.8)],
        s,
    );
    p.line_segment(
        [Pos2::new(c.x, c.y - 1.8), Pos2::new(c.x + 3.2, c.y + 1.4)],
        s,
    );
}

pub fn paint_chevron_down(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.3, color);
    p.line_segment(
        [Pos2::new(c.x - 3.2, c.y - 1.4), Pos2::new(c.x, c.y + 1.8)],
        s,
    );
    p.line_segment(
        [Pos2::new(c.x, c.y + 1.8), Pos2::new(c.x + 3.2, c.y - 1.4)],
        s,
    );
}

pub fn paint_chevron_left(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.3, color);
    p.line_segment(
        [Pos2::new(c.x + 1.6, c.y - 3.2), Pos2::new(c.x - 1.6, c.y)],
        s,
    );
    p.line_segment(
        [Pos2::new(c.x - 1.6, c.y), Pos2::new(c.x + 1.6, c.y + 3.2)],
        s,
    );
}

pub fn paint_chevron_right(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.3, color);
    p.line_segment(
        [Pos2::new(c.x - 1.6, c.y - 3.2), Pos2::new(c.x + 1.6, c.y)],
        s,
    );
    p.line_segment(
        [Pos2::new(c.x + 1.6, c.y), Pos2::new(c.x - 1.6, c.y + 3.2)],
        s,
    );
}

pub fn paint_grid(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.15, color);
    let cell = 4.6_f32;
    let gap = 2.0_f32;
    let half = cell * 0.5 + gap * 0.5;
    for dx in [-half, half] {
        for dy in [-half, half] {
            let r = Rect::from_center_size(Pos2::new(c.x + dx, c.y + dy), Vec2::splat(cell));
            p.rect_stroke(r, CornerRadius::same(1), s, StrokeKind::Inside);
        }
    }
}

pub fn paint_expand(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.2, color);
    let d = 3.6_f32;
    // Top-right arrow
    p.line_segment(
        [Pos2::new(c.x + 0.5, c.y - d), Pos2::new(c.x + d, c.y - d)],
        s,
    );
    p.line_segment(
        [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x + d, c.y - 0.5)],
        s,
    );
    p.line_segment(
        [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x + 0.6, c.y - 0.6)],
        s,
    );
    // Bottom-left arrow
    p.line_segment(
        [Pos2::new(c.x - 0.5, c.y + d), Pos2::new(c.x - d, c.y + d)],
        s,
    );
    p.line_segment(
        [Pos2::new(c.x - d, c.y + d), Pos2::new(c.x - d, c.y + 0.5)],
        s,
    );
    p.line_segment(
        [Pos2::new(c.x - d, c.y + d), Pos2::new(c.x - 0.6, c.y + 0.6)],
        s,
    );
}

pub fn paint_transfer(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.25, color);
    // Up arrow left
    p.line_segment(
        [
            Pos2::new(c.x - 2.6, c.y + 4.0),
            Pos2::new(c.x - 2.6, c.y - 4.0),
        ],
        s,
    );
    p.line_segment(
        [
            Pos2::new(c.x - 4.8, c.y - 1.8),
            Pos2::new(c.x - 2.6, c.y - 4.0),
        ],
        s,
    );
    p.line_segment(
        [
            Pos2::new(c.x - 0.4, c.y - 1.8),
            Pos2::new(c.x - 2.6, c.y - 4.0),
        ],
        s,
    );
    // Down arrow right
    p.line_segment(
        [
            Pos2::new(c.x + 2.6, c.y - 4.0),
            Pos2::new(c.x + 2.6, c.y + 4.0),
        ],
        s,
    );
    p.line_segment(
        [
            Pos2::new(c.x + 0.4, c.y + 1.8),
            Pos2::new(c.x + 2.6, c.y + 4.0),
        ],
        s,
    );
    p.line_segment(
        [
            Pos2::new(c.x + 4.8, c.y + 1.8),
            Pos2::new(c.x + 2.6, c.y + 4.0),
        ],
        s,
    );
}

pub fn paint_keyboard(p: &egui::Painter, c: Pos2, color: Color32) {
    let r = Rect::from_center_size(c, Vec2::new(13.0, 9.0));
    let s = Stroke::new(1.15, color);
    p.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Inside);
    for dx in [-3.4, -1.1, 1.1, 3.4] {
        p.circle_filled(Pos2::new(c.x + dx, c.y - 1.4), 0.75, color);
    }
    p.line_segment(
        [
            Pos2::new(c.x - 3.2, c.y + 1.8),
            Pos2::new(c.x + 3.2, c.y + 1.8),
        ],
        s,
    );
}

pub fn paint_dots_h(p: &egui::Painter, c: Pos2, color: Color32) {
    for dx in [-3.6, 0.0, 3.6] {
        p.circle_filled(Pos2::new(c.x + dx, c.y), 1.15, color);
    }
}

pub fn paint_search(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.25, color);
    let center = Pos2::new(c.x - 1.2, c.y - 1.2);
    p.circle_stroke(center, 3.6, s);
    p.line_segment(
        [
            Pos2::new(center.x + 2.6, center.y + 2.6),
            Pos2::new(c.x + 4.4, c.y + 4.4),
        ],
        s,
    );
}

pub fn paint_broadcast(p: &egui::Painter, c: Pos2, color: Color32) {
    p.circle_filled(c, 1.8, color);
    let s = Stroke::new(1.2, color);
    for r in [4.2_f32, 6.6_f32] {
        paint_arc(p, c, r, -0.75, 0.75, s);
        paint_arc(p, c, r, PI - 0.75, PI + 0.75, s);
    }
}

pub fn paint_sliders(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.2, color);
    let ys = [-3.5_f32, 0.0, 3.5];
    let knobs = [-2.0_f32, 2.2, -1.0];
    for (dy, kx) in ys.into_iter().zip(knobs) {
        let y = c.y + dy;
        p.line_segment([Pos2::new(c.x - 5.5, y), Pos2::new(c.x + 5.5, y)], s);
        p.circle_filled(Pos2::new(c.x + kx, y), 1.7, color);
    }
}

pub fn paint_power(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.3, color);
    paint_arc(p, c, 4.3, -0.95, PI * 1.3, s);
    p.line_segment([Pos2::new(c.x, c.y - 5.2), Pos2::new(c.x, c.y - 0.8)], s);
}

pub fn paint_refresh(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.3, color);
    paint_arc(p, c, 4.2, -0.4, TAU - 1.1, s);
    let tip = Pos2::new(c.x + 4.2 * (-0.4_f32).cos(), c.y + 4.2 * (-0.4_f32).sin());
    p.line_segment([tip, Pos2::new(tip.x - 3.0, tip.y - 0.6)], s);
    p.line_segment([tip, Pos2::new(tip.x + 0.4, tip.y - 3.0)], s);
}

pub fn paint_record(p: &egui::Painter, c: Pos2, color: Color32, active: bool) {
    p.circle_stroke(c, 4.4, Stroke::new(1.15, color));
    if active {
        p.circle_filled(c, 2.4, color);
    } else {
        p.circle_filled(c, 1.8, TEXT_MUTED);
    }
}

pub fn paint_stop_square(p: &egui::Painter, c: Pos2, color: Color32) {
    let r = Rect::from_center_size(c, Vec2::splat(6.5));
    p.rect_filled(r, CornerRadius::same(1), color);
}

pub fn paint_sidebar(p: &egui::Painter, c: Pos2, color: Color32) {
    let icon = Rect::from_center_size(c, Vec2::new(13.0, 11.0));
    let stroke = Stroke::new(1.2, color);
    p.rect_stroke(icon, CornerRadius::same(2), stroke, StrokeKind::Inside);
    let split_x = icon.max.x - 4.0;
    p.line_segment(
        [
            Pos2::new(split_x, icon.min.y + 1.0),
            Pos2::new(split_x, icon.max.y - 1.0),
        ],
        stroke,
    );
}

pub fn paint_star(p: &egui::Painter, c: Pos2, color: Color32, filled: bool) {
    let outer = 4.9_f32;
    let inner = 2.2_f32;
    let mut pts = Vec::with_capacity(10);
    for i in 0..10 {
        let r = if i % 2 == 0 { outer } else { inner };
        let a = -FRAC_PI_2 + (i as f32) * (TAU / 10.0);
        pts.push(Pos2::new(c.x + r * a.cos(), c.y + r * a.sin()));
    }
    if filled {
        p.add(egui::Shape::convex_polygon(
            vec![pts[0], pts[2], pts[4], pts[6], pts[8]],
            color,
            Stroke::NONE,
        ));
        for i in 0..5 {
            let tip = pts[i * 2];
            let prev = pts[(i * 2 + 9) % 10];
            let next = pts[(i * 2 + 1) % 10];
            p.add(egui::Shape::convex_polygon(
                vec![prev, tip, next],
                color,
                Stroke::NONE,
            ));
        }
    } else {
        p.add(egui::Shape::closed_line(pts, Stroke::new(1.1, color)));
    }
}

pub fn paint_eye(p: &egui::Painter, c: Pos2, color: Color32, visible: bool) {
    let s = Stroke::new(1.2, color);
    let mut top = Vec::with_capacity(9);
    let mut bot = Vec::with_capacity(9);
    for i in 0..=8 {
        let t = (i as f32 / 8.0) * 2.0 - 1.0;
        let x = c.x + t * 5.6;
        let arch = (1.0 - t * t) * 3.4;
        top.push(Pos2::new(x, c.y - arch));
        bot.push(Pos2::new(x, c.y + arch));
    }
    p.add(egui::Shape::line(top, s));
    p.add(egui::Shape::line(bot, s));
    p.circle_filled(c, 1.5, color);
    if !visible {
        p.line_segment(
            [
                Pos2::new(c.x - 4.5, c.y + 4.0),
                Pos2::new(c.x + 4.5, c.y - 4.0),
            ],
            Stroke::new(1.3, color),
        );
    }
}

pub fn paint_folder(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.2, color);
    let pts = vec![
        Pos2::new(c.x - 5.5, c.y - 4.0),
        Pos2::new(c.x - 1.2, c.y - 4.0),
        Pos2::new(c.x + 0.3, c.y - 2.3),
        Pos2::new(c.x + 5.5, c.y - 2.3),
        Pos2::new(c.x + 5.5, c.y + 4.2),
        Pos2::new(c.x - 5.5, c.y + 4.2),
    ];
    p.add(egui::Shape::closed_line(pts, s));
}

pub fn paint_arrow_right(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.35, color);
    p.line_segment([Pos2::new(c.x - 4.0, c.y), Pos2::new(c.x + 3.6, c.y)], s);
    p.line_segment(
        [Pos2::new(c.x + 0.6, c.y - 3.2), Pos2::new(c.x + 3.8, c.y)],
        s,
    );
    p.line_segment(
        [Pos2::new(c.x + 0.6, c.y + 3.2), Pos2::new(c.x + 3.8, c.y)],
        s,
    );
}

pub fn paint_arrow_down(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.35, color);
    p.line_segment([Pos2::new(c.x, c.y - 3.8), Pos2::new(c.x, c.y + 3.4)], s);
    p.line_segment(
        [Pos2::new(c.x - 3.0, c.y + 0.6), Pos2::new(c.x, c.y + 3.6)],
        s,
    );
    p.line_segment(
        [Pos2::new(c.x + 3.0, c.y + 0.6), Pos2::new(c.x, c.y + 3.6)],
        s,
    );
}

pub fn paint_terminal_badge(p: &egui::Painter, c: Pos2, size: f32, accent: Color32) {
    let box_rect = Rect::from_center_size(c, Vec2::splat(size));
    let r = (size * 0.24).round().clamp(3.0, 8.0) as u8;
    p.rect_filled(
        box_rect,
        CornerRadius::same(r),
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 28),
    );
    p.rect_stroke(
        box_rect,
        CornerRadius::same(r),
        Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 110),
        ),
        StrokeKind::Inside,
    );
    let k = size / 18.0;
    let s = Stroke::new((1.5 * k).clamp(1.2, 2.4), accent);
    p.line_segment(
        [
            Pos2::new(c.x - 4.4 * k, c.y - 2.6 * k),
            Pos2::new(c.x - 1.2 * k, c.y),
        ],
        s,
    );
    p.line_segment(
        [
            Pos2::new(c.x - 1.2 * k, c.y),
            Pos2::new(c.x - 4.4 * k, c.y + 2.6 * k),
        ],
        s,
    );
    p.line_segment(
        [
            Pos2::new(c.x + 0.4 * k, c.y + 2.6 * k),
            Pos2::new(c.x + 4.4 * k, c.y + 2.6 * k),
        ],
        s,
    );
}

pub fn paint_clock(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.15, color);
    p.circle_stroke(c, 4.4, s);
    p.line_segment([c, Pos2::new(c.x, c.y - 2.6)], s);
    p.line_segment([c, Pos2::new(c.x + 2.2, c.y + 1.0)], s);
}

fn paint_arc(
    p: &egui::Painter,
    c: Pos2,
    radius: f32,
    start_rad: f32,
    end_rad: f32,
    stroke: Stroke,
) {
    let steps = 10;
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let a = start_rad + (end_rad - start_rad) * t;
            Pos2::new(c.x + radius * a.cos(), c.y + radius * a.sin())
        })
        .collect();
    p.add(egui::Shape::line(pts, stroke));
}
