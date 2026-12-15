use std::f32::consts::TAU;

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};

use crate::ui::top_bar::{BG_HOVER, TEXT_MUTED, TEXT_PRIMARY};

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
    if hovered || active {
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
        paint_arc(
            p,
            c,
            r,
            std::f32::consts::PI - 0.75,
            std::f32::consts::PI + 0.75,
            s,
        );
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
    paint_arc(p, c, 4.3, -0.95, std::f32::consts::PI * 1.3, s);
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
