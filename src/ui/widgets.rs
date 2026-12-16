use eframe::egui::{
    self, Align, Button, Color32, CornerRadius, CursorIcon, Frame, Layout, Margin, Pos2, Rect,
    RichText, Sense, Shadow, Stroke, StrokeKind, Vec2,
};

use crate::ui::terminal::BG_CANVAS;
use crate::ui::window::top_bar::{BG_BAR, BG_HOVER, TEXT_MUTED, TEXT_PRIMARY};

pub const SURFACE_ELEVATED: Color32 = Color32::from_rgb(0x1C, 0x20, 0x27);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x22, 0x26, 0x2E);
pub const BORDER_INPUT: Color32 = Color32::from_rgb(0x2B, 0x31, 0x3C);
pub const BORDER_POPOVER: Color32 = Color32::from_rgb(0x30, 0x37, 0x44);
pub const BORDER_FOCUS: Color32 = Color32::from_rgb(0x46, 0x86, 0xBA);
pub const DANGER_BG: Color32 = Color32::from_rgb(0x3B, 0x1E, 0x22);

pub fn popover_frame(margin: i8) -> Frame {
    Frame::NONE
        .fill(SURFACE_ELEVATED)
        .stroke(Stroke::new(1.0, BORDER_POPOVER))
        .corner_radius(CornerRadius::same(7))
        .shadow(Shadow {
            offset: [0, 8],
            blur: 22,
            spread: 0,
            color: Color32::from_black_alpha(150),
        })
        .inner_margin(Margin::same(margin))
}

pub fn input_frame(bg: Color32, focused: bool, radius: u8, margin: Margin) -> Frame {
    let border = if focused { BORDER_FOCUS } else { BORDER_INPUT };
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(radius))
        .inner_margin(margin)
}

pub fn hairline_h(ui: &mut egui::Ui) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(rect.min.x, rect.center().y),
            Pos2::new(rect.max.x, rect.center().y),
        ],
        Stroke::new(1.0, BORDER_SUBTLE),
    );
}

pub fn hairline_v(ui: &mut egui::Ui, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, height), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(rect.center().x, rect.min.y),
            Pos2::new(rect.center().x, rect.max.y),
        ],
        Stroke::new(1.0, BORDER_SUBTLE),
    );
}

pub fn primary_btn(ui: &mut egui::Ui, label: &str, min_size: [f32; 2]) -> egui::Response {
    let size = Vec2::from(min_size);
    let font_id = egui::FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_id, Color32::WHITE);
    let final_size = Vec2::new(
        size.x.max(galley.size().x + 22.0).min(ui.available_width()),
        size.y,
    );
    let (rect, resp) = ui.allocate_exact_size(final_size, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let bg = if resp.hovered() && ui.is_enabled() {
        SURFACE_ELEVATED
    } else {
        BG_HOVER
    };
    ui.painter().rect_filled(rect, CornerRadius::same(5), bg);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(12.0),
        if ui.is_enabled() {
            TEXT_PRIMARY
        } else {
            TEXT_MUTED
        },
    );
    resp
}

pub fn ghost_btn(
    ui: &mut egui::Ui,
    label: &str,
    fg: Color32,
    min_size: [f32; 2],
) -> egui::Response {
    ui.add(
        Button::new(RichText::new(label).color(fg).size(12.0))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(5))
            .min_size(Vec2::from(min_size)),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
}

pub fn toggle_switch(ui: &mut egui::Ui, value: &mut bool, label: &str, accent: Color32) {
    let avail_w = ui.available_width();
    let (row_rect, resp) = ui.allocate_exact_size(Vec2::new(avail_w, 24.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        *value = !*value;
    }

    let mut row_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(row_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    row_ui
        .add_sized(
            Vec2::new((avail_w - 38.0).max(0.0), 24.0),
            egui::Label::new(
                RichText::new(label)
                    .color(if *value { TEXT_PRIMARY } else { TEXT_MUTED })
                    .size(12.0),
            )
            .truncate(),
        )
        .on_hover_text(label);

    let track_size = Vec2::new(30.0, 16.0);
    let track_rect = Rect::from_min_size(
        Pos2::new(
            row_rect.max.x - track_size.x,
            row_rect.center().y - track_size.y * 0.5,
        ),
        track_size,
    );
    let track_bg = if *value {
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 190)
    } else if resp.hovered() {
        BG_HOVER
    } else {
        BG_CANVAS
    };
    ui.painter()
        .rect_filled(track_rect, CornerRadius::same(8), track_bg);
    if !*value {
        ui.painter().rect_stroke(
            track_rect,
            CornerRadius::same(8),
            Stroke::new(1.0, BORDER_INPUT),
            StrokeKind::Inside,
        );
    }

    let knob_x = if *value {
        track_rect.max.x - 8.0
    } else {
        track_rect.min.x + 8.0
    };
    let knob_color = if *value {
        Color32::WHITE
    } else {
        Color32::from_rgb(0x98, 0xA2, 0xB3)
    };
    ui.painter()
        .circle_filled(Pos2::new(knob_x, track_rect.center().y), 5.5, knob_color);
}

pub fn segmented_two(ui: &mut egui::Ui, left: &str, right: &str, is_right: &mut bool) {
    let item_width = ((ui.available_width() - 6.0) * 0.5).clamp(0.0, 54.0);
    Frame::NONE
        .fill(BG_BAR)
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if seg_item(ui, left, !*is_right, item_width).clicked() {
                    *is_right = false;
                }
                if seg_item(ui, right, *is_right, item_width).clicked() {
                    *is_right = true;
                }
            });
        });
}

fn seg_item(ui: &mut egui::Ui, label: &str, active: bool, width: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 20.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(3), BG_HOVER);
    } else if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(3),
            Color32::from_rgba_unmultiplied(0x23, 0x28, 0x30, 120),
        );
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(11.5),
        if active { TEXT_PRIMARY } else { TEXT_MUTED },
    );
    resp
}

pub fn menu_item(ui: &mut egui::Ui, label: &str, color: Color32, min_w: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(min_w, 24.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), BG_HOVER);
    }
    ui.painter().text(
        Pos2::new(rect.min.x + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.0),
        color,
    );
    resp
}

pub fn kbd_chip(ui: &mut egui::Ui, keys: &str, desc: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        Frame::NONE
            .fill(BG_BAR)
            .stroke(Stroke::new(1.0, BORDER_INPUT))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(6, 2))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(keys)
                        .color(Color32::from_rgb(0x98, 0xA2, 0xB3))
                        .monospace()
                        .size(10.5),
                );
            });
        ui.label(RichText::new(desc).color(TEXT_MUTED).size(11.0));
    });
}

pub fn badge_pill(ui: &mut egui::Ui, text: &str, accent: Color32) {
    let bg = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 28);
    let border = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 80);
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(accent).monospace().size(10.5));
        });
}

pub fn pulse_alpha(ctx: &egui::Context, period_secs: f64) -> f32 {
    let t = ctx.input(|i| i.time);
    ctx.request_repaint_after(std::time::Duration::from_millis(60));
    let phase = ((t / period_secs) * std::f64::consts::TAU).sin() as f32;
    0.45 + 0.55 * (phase * 0.5 + 0.5)
}
