//! Takt palette for terminal rendering + GPUI Kit Dark theme refinement.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Hsla, SharedString, rgb};

pub fn bg_canvas() -> Hsla {
    rgb(0x111317).into()
}

pub fn color_online() -> Hsla {
    rgb(0x4EC994).into()
}

pub fn color_connecting() -> Hsla {
    rgb(0xE5B567).into()
}

pub fn color_error() -> Hsla {
    rgb(0xE06C75).into()
}

pub fn color_cyan() -> Hsla {
    rgb(0x61AFEF).into()
}

pub fn color_idle() -> Hsla {
    rgb(0x5C6370).into()
}

pub fn fg_terminal() -> Hsla {
    rgb(0xD8DEE9).into()
}

pub fn selection_bg() -> Hsla {
    rgb(0x264F78).into()
}

pub fn cursor_bg() -> Hsla {
    rgb(0xD8DEE9).into()
}

pub fn search_match_bg() -> Hsla {
    rgb(0x4A3D22).into()
}

pub fn apply_takt_theme(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.font_family = SharedString::new_static("Microsoft YaHei UI");
        theme.mono_font_family = SharedString::new_static("Cascadia Mono");

        // Soften primary accent so dark-mode primary buttons blend smoothly instead of stark white
        let c = &mut theme.colors;
        c.primary = rgb(0x2F74B5).into();
        c.primary_hover = rgb(0x3B86CC).into();
        c.primary_active = rgb(0x26629B).into();
        c.primary_foreground = rgb(0xF0F4F8).into();
        c.button_primary = c.primary;
        c.button_primary_hover = c.primary_hover;
        c.button_primary_active = c.primary_active;
        c.button_primary_foreground = c.primary_foreground;
        c.ring = rgb(0x4686BA).into();
    });
}
