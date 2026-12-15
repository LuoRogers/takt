use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Id, LayerId, Order, Pos2, Rect, ResizeDirection,
    Sense, Stroke, StrokeKind, Vec2, ViewportCommand,
};

use crate::ui::top_bar::{BG_HOVER, TEXT_MUTED, TEXT_PRIMARY};

const EDGE_THICKNESS: f32 = 5.0;
const CORNER_SIZE: f32 = 10.0;
const WINDOW_BORDER_COLOR: Color32 = Color32::from_rgb(0x2A, 0x30, 0x3C);
const CLOSE_HOVER_BG: Color32 = Color32::from_rgb(0xC4, 0x2B, 0x1C);

pub fn is_window_maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

pub fn is_window_fullscreen(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
}

pub fn handle_window_resize(ctx: &egui::Context, overlay_open: bool) {
    if overlay_open || is_window_maximized(ctx) || is_window_fullscreen(ctx) {
        return;
    }
    if ctx.dragged_id().is_some() {
        return;
    }

    let rect = ctx.content_rect();
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let Some(dir) = detect_resize_direction(rect, pos) else {
        return;
    };

    let cursor = match dir {
        ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
        ResizeDirection::East | ResizeDirection::West => CursorIcon::ResizeHorizontal,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::ResizeNeSw,
    };
    ctx.set_cursor_icon(cursor);

    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}

pub fn paint_window_border(ctx: &egui::Context) {
    if is_window_maximized(ctx) || is_window_fullscreen(ctx) {
        return;
    }
    let rect = ctx.content_rect();
    let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("takt_win_border")));
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, WINDOW_BORDER_COLOR),
        StrokeKind::Inside,
    );
}

pub fn handle_titlebar_drag(ui: &mut egui::Ui, rect: Rect, id_salt: &str, is_maximized: bool) {
    if rect.width() <= 2.0 || rect.height() <= 2.0 {
        return;
    }
    let resp = ui.interact(
        rect,
        Id::new(("takt_titlebar_drag", id_salt)),
        Sense::click_and_drag(),
    );
    if resp.double_clicked() {
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
    } else if resp.is_pointer_button_down_on()
        && ui.input(|i| i.pointer.primary_pressed())
        && !resp.double_clicked()
    {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

/// Renders Windows-style Minimize / Maximize-Restore / Close buttons inside a right-to-left layout.
pub fn show_window_controls_rtl(ui: &mut egui::Ui, is_maximized: bool) {
    // Drawn right-to-left: Close -> Maximize/Restore -> Minimize
    let close_resp = window_ctrl_btn(
        ui,
        Vec2::new(36.0, 26.0),
        CLOSE_HOVER_BG,
        TEXT_MUTED,
        Color32::WHITE,
        paint_win_close,
    )
    .on_hover_text("关闭");
    if close_resp.clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
    }

    let max_tip = if is_maximized {
        "向下还原"
    } else {
        "最大化"
    };
    let max_resp = window_ctrl_btn(
        ui,
        Vec2::new(34.0, 26.0),
        BG_HOVER,
        TEXT_MUTED,
        TEXT_PRIMARY,
        |p, c, col| {
            if is_maximized {
                paint_win_restore(p, c, col);
            } else {
                paint_win_maximize(p, c, col);
            }
        },
    )
    .on_hover_text(max_tip);
    if max_resp.clicked() {
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
    }

    let min_resp = window_ctrl_btn(
        ui,
        Vec2::new(34.0, 26.0),
        BG_HOVER,
        TEXT_MUTED,
        TEXT_PRIMARY,
        paint_win_minimize,
    )
    .on_hover_text("最小化");
    if min_resp.clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
    }
}

fn window_ctrl_btn(
    ui: &mut egui::Ui,
    size: Vec2,
    hover_bg: Color32,
    fg_idle: Color32,
    fg_hover: Color32,
    paint: impl FnOnce(&egui::Painter, Pos2, Color32),
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = resp.hovered();
    if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), hover_bg);
    }
    let color = if hovered { fg_hover } else { fg_idle };
    paint(ui.painter(), rect.center(), color);
    resp
}

fn paint_win_minimize(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.2, color);
    p.line_segment(
        [
            Pos2::new(c.x - 4.5, c.y + 0.5),
            Pos2::new(c.x + 4.5, c.y + 0.5),
        ],
        s,
    );
}

fn paint_win_maximize(p: &egui::Painter, c: Pos2, color: Color32) {
    let r = Rect::from_center_size(c, Vec2::splat(9.0));
    p.rect_stroke(
        r,
        CornerRadius::same(1),
        Stroke::new(1.15, color),
        StrokeKind::Inside,
    );
}

fn paint_win_restore(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.1, color);
    let front = Rect::from_center_size(Pos2::new(c.x - 1.0, c.y + 1.0), Vec2::splat(7.5));
    p.rect_stroke(front, CornerRadius::same(1), s, StrokeKind::Inside);
    let back_min = Pos2::new(front.min.x + 2.2, front.min.y - 2.2);
    let back_max = Pos2::new(front.max.x + 2.2, front.max.y - 2.2);
    p.line_segment([Pos2::new(back_min.x, front.min.y), back_min], s);
    p.line_segment([back_min, Pos2::new(back_max.x, back_min.y)], s);
    p.line_segment([Pos2::new(back_max.x, back_min.y), back_max], s);
    p.line_segment([back_max, Pos2::new(front.max.x, back_max.y)], s);
}

fn paint_win_close(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.25, color);
    let d = 4.2;
    p.line_segment(
        [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
        s,
    );
    p.line_segment(
        [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
        s,
    );
}

fn detect_resize_direction(rect: Rect, pos: Pos2) -> Option<ResizeDirection> {
    let left = pos.x <= rect.min.x + EDGE_THICKNESS;
    let right = pos.x >= rect.max.x - EDGE_THICKNESS;
    let top = pos.y <= rect.min.y + EDGE_THICKNESS;
    let bottom = pos.y >= rect.max.y - EDGE_THICKNESS;

    let near_left = pos.x <= rect.min.x + CORNER_SIZE;
    let near_right = pos.x >= rect.max.x - CORNER_SIZE;
    let near_top = pos.y <= rect.min.y + CORNER_SIZE;
    let near_bottom = pos.y >= rect.max.y - CORNER_SIZE;

    if (left && near_top) || (top && near_left) {
        Some(ResizeDirection::NorthWest)
    } else if (right && near_top) || (top && near_right) {
        Some(ResizeDirection::NorthEast)
    } else if (left && near_bottom) || (bottom && near_left) {
        Some(ResizeDirection::SouthWest)
    } else if (right && near_bottom) || (bottom && near_right) {
        Some(ResizeDirection::SouthEast)
    } else if left {
        Some(ResizeDirection::West)
    } else if right {
        Some(ResizeDirection::East)
    } else if top {
        Some(ResizeDirection::North)
    } else if bottom {
        Some(ResizeDirection::South)
    } else {
        None
    }
}
