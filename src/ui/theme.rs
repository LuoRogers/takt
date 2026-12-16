//! Shared charcoal palette. UI primitives and views import colors from here
//! instead of from a concrete feature module.

use eframe::egui::Color32;

pub const BG_CANVAS: Color32 = Color32::from_rgb(0x11, 0x13, 0x17);
pub const BG_BAR: Color32 = Color32::from_rgb(0x18, 0x1B, 0x20);
pub const BG_HOVER: Color32 = Color32::from_rgb(0x23, 0x28, 0x30);
pub const SURFACE_ELEVATED: Color32 = Color32::from_rgb(0x1C, 0x20, 0x27);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x22, 0x26, 0x2E);
pub const BORDER_INPUT: Color32 = Color32::from_rgb(0x2B, 0x31, 0x3C);
pub const BORDER_POPOVER: Color32 = Color32::from_rgb(0x30, 0x37, 0x44);
pub const BORDER_FOCUS: Color32 = Color32::from_rgb(0x46, 0x86, 0xBA);
pub const DANGER_BG: Color32 = Color32::from_rgb(0x3B, 0x1E, 0x22);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xE6, 0xED, 0xF3);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x7D, 0x85, 0x90);
pub const COLOR_ONLINE: Color32 = Color32::from_rgb(0x4E, 0xC9, 0x94);
pub const COLOR_CONNECTING: Color32 = Color32::from_rgb(0xE5, 0xB5, 0x67);
pub const COLOR_ERROR: Color32 = Color32::from_rgb(0xE0, 0x6C, 0x75);
pub const COLOR_CYAN: Color32 = Color32::from_rgb(0x61, 0xAF, 0xEF);
pub const COLOR_IDLE: Color32 = Color32::from_rgb(0x5C, 0x63, 0x70);
