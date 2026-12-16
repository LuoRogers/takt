use eframe::egui::{
    self, Align, Button, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Pos2, Rect,
    RichText, Sense, Shadow, Stroke, StrokeKind, TextEdit, Vec2,
};

use crate::ui::theme::{
    BG_BAR, BG_CANVAS, BG_HOVER, BORDER_FOCUS, BORDER_INPUT, BORDER_POPOVER, BORDER_SUBTLE,
    SURFACE_ELEVATED, TEXT_MUTED, TEXT_PRIMARY,
};

pub const FIELD_TRAILING_WIDTH: f32 = 36.0;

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

/// Width left for an input after reserving a shared trailing accessory column.
pub fn field_width(ui: &egui::Ui) -> f32 {
    (ui.available_width() - FIELD_TRAILING_WIDTH).max(80.0)
}

/// A label + body row shared by settings, command and connection forms.
pub struct FormRow<'a> {
    label: &'a str,
    label_width: f32,
    right_align: bool,
    stack_below: Option<f32>,
    spacing: f32,
}

impl<'a> FormRow<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            label_width: 96.0,
            right_align: false,
            stack_below: None,
            spacing: 8.0,
        }
    }

    pub fn label_width(mut self, width: f32) -> Self {
        self.label_width = width;
        self
    }

    pub fn align_right(mut self) -> Self {
        self.right_align = true;
        self
    }

    pub fn stack_below(mut self, width: f32) -> Self {
        self.stack_below = Some(width);
        self
    }

    pub fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
        self
    }

    pub fn show<R>(self, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
        let stacked = self
            .stack_below
            .is_some_and(|threshold| ui.available_width() < threshold);
        if stacked {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                ui.label(RichText::new(self.label).color(TEXT_MUTED).size(12.0));
                ui.horizontal(add).inner
            })
            .inner
        } else {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = self.spacing;
                let label = RichText::new(self.label).color(TEXT_MUTED).size(12.0);
                if self.right_align {
                    ui.allocate_ui_with_layout(
                        Vec2::new(self.label_width, 26.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.label(label);
                        },
                    );
                } else {
                    ui.add_sized(Vec2::new(self.label_width, 26.0), egui::Label::new(label));
                }
                add(ui)
            })
            .inner
        }
    }
}

/// Single-line charcoal input. `width` is the outer width including the frame
/// margin, so callers can align fields that have trailing accessory buttons.
pub struct TextField<'a> {
    id: Id,
    value: &'a mut String,
    hint: &'a str,
    width: f32,
    password: bool,
    font: egui::FontId,
    hint_size: f32,
    hint_color: Color32,
    margin: Margin,
}

impl<'a> TextField<'a> {
    pub fn new(id: Id, value: &'a mut String) -> Self {
        Self {
            id,
            value,
            hint: "",
            width: 200.0,
            password: false,
            font: egui::FontId::monospace(12.0),
            hint_size: 12.0,
            hint_color: TEXT_MUTED,
            margin: Margin::symmetric(8, 5),
        }
    }

    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = hint;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub fn password(mut self, password: bool) -> Self {
        self.password = password;
        self
    }

    pub fn font(mut self, font: egui::FontId) -> Self {
        self.font = font;
        self
    }

    pub fn hint_size(mut self, size: f32) -> Self {
        self.hint_size = size;
        self
    }

    pub fn hint_color(mut self, color: Color32) -> Self {
        self.hint_color = color;
        self
    }

    pub fn margin(mut self, margin: Margin) -> Self {
        self.margin = margin;
        self
    }

    pub fn show(self, ui: &mut egui::Ui) -> egui::Response {
        let focused = ui.ctx().memory(|m| m.has_focus(self.id));
        let frame = input_frame(BG_CANVAS, focused, 4, self.margin);
        let inner_width = (self.width - frame.total_margin().sum().x).max(0.0);
        frame
            .show(ui, |ui| {
                ui.add(
                    TextEdit::singleline(self.value)
                        .id(self.id)
                        .password(self.password)
                        .frame(Frame::NONE)
                        .margin(Margin::ZERO)
                        .desired_width(inner_width)
                        .min_size(Vec2::ZERO)
                        .hint_text(
                            RichText::new(self.hint)
                                .color(self.hint_color)
                                .size(self.hint_size),
                        )
                        .font(self.font)
                        .text_color(TEXT_PRIMARY),
                )
            })
            .inner
    }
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

/// Neutral charcoal text button with caller-selected text color/size.
pub fn flat_button(
    ui: &mut egui::Ui,
    label: &str,
    fg: Color32,
    bg: Color32,
    size: f32,
    min_size: [f32; 2],
) -> egui::Response {
    ui.add(
        Button::new(RichText::new(label).color(fg).size(size))
            .fill(bg)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(4))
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

#[cfg(test)]
mod tests {
    use eframe::egui::{self, CentralPanel, Id, Pos2, RawInput, Rect, Sense, Vec2};

    use super::{FormRow, TextField, field_width};

    #[test]
    fn form_rows_align_fields_with_and_without_trailing_accessory() {
        let ctx = egui::Context::default();
        let mut plain = String::new();
        let mut with_icon = String::new();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(520.0, 220.0))),
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |ui| {
            CentralPanel::default().show(ui, |ui| {
                ui.set_width(448.0);
                FormRow::new("密码")
                    .label_width(72.0)
                    .align_right()
                    .show(ui, |ui| {
                        let width = field_width(ui);
                        TextField::new(Id::new("takt_test_plain"), &mut plain)
                            .width(width)
                            .show(ui);
                    });
                FormRow::new("私钥文件")
                    .label_width(72.0)
                    .align_right()
                    .show(ui, |ui| {
                        let width = field_width(ui);
                        TextField::new(Id::new("takt_test_with_icon"), &mut with_icon)
                            .width(width)
                            .show(ui);
                        ui.allocate_exact_size(Vec2::new(28.0, 26.0), Sense::hover());
                    });
            });
        });
        let plain = ctx
            .read_response(Id::new("takt_test_plain"))
            .expect("plain field response");
        let trailing = ctx
            .read_response(Id::new("takt_test_with_icon"))
            .expect("trailing field response");
        assert!((plain.rect.left() - trailing.rect.left()).abs() < 0.5);
        assert!((plain.rect.right() - trailing.rect.right()).abs() < 0.5);
    }
}
