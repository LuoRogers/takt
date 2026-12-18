use alacritty_terminal::vte::ansi::{Color as AnsiColor, NamedColor, Rgb};
use gpui_kit::{Hsla, Keystroke, Modifiers, rgb};

use crate::ui::theme::{bg_canvas, cursor_bg, fg_terminal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseBtn {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseEvent {
    Press(MouseBtn),
    Release(MouseBtn),
    Move(Option<MouseBtn>),
    WheelUp,
    WheelDown,
}

pub fn encode_mouse_event(
    event: MouseEvent,
    col_zero_based: usize,
    row_zero_based: usize,
    modifiers: Modifiers,
    sgr: bool,
) -> Option<Vec<u8>> {
    let mut mod_bits = 0u8;
    if modifiers.shift {
        mod_bits |= 4;
    }
    if modifiers.alt {
        mod_bits |= 8;
    }
    if modifiers.control {
        mod_bits |= 16;
    }

    let btn_code = |b: MouseBtn| match b {
        MouseBtn::Left => 0u8,
        MouseBtn::Middle => 1u8,
        MouseBtn::Right => 2u8,
    };

    let (cb, is_release) = match event {
        MouseEvent::Press(b) => (btn_code(b) | mod_bits, false),
        MouseEvent::Release(b) => (if sgr { btn_code(b) } else { 3 } | mod_bits, true),
        MouseEvent::Move(b) => {
            let base = b.map_or(3, btn_code);
            (base | 32 | mod_bits, false)
        }
        MouseEvent::WheelUp => (64 | mod_bits, false),
        MouseEvent::WheelDown => (65 | mod_bits, false),
    };

    let col = col_zero_based + 1;
    let row = row_zero_based + 1;

    if sgr {
        let suffix = if is_release { 'm' } else { 'M' };
        Some(format!("\x1b[<{cb};{col};{row}{suffix}").into_bytes())
    } else if col <= 223 && row <= 223 {
        Some(vec![
            0x1b,
            b'[',
            b'M',
            32u8.saturating_add(cb),
            32u8.saturating_add(col as u8),
            32u8.saturating_add(row as u8),
        ])
    } else {
        None
    }
}

pub fn format_paste_bytes(raw: &str, bracketed: bool) -> Vec<u8> {
    let normalized = raw.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed {
        let mut out = Vec::with_capacity(normalized.len() + 12);
        out.extend_from_slice(b"\x1b[200~");
        out.extend_from_slice(normalized.as_bytes());
        out.extend_from_slice(b"\x1b[201~");
        out
    } else {
        normalized.into_bytes()
    }
}

fn xterm_modifier_code(modifiers: Modifiers) -> Option<u8> {
    let mut mask = 0u8;
    if modifiers.shift {
        mask |= 1;
    }
    if modifiers.alt {
        mask |= 2;
    }
    if modifiers.control {
        mask |= 4;
    }
    if mask == 0 { None } else { Some(mask + 1) }
}

pub fn encode_keystroke(keystroke: &Keystroke, app_cursor: bool) -> Option<Vec<u8>> {
    let key = keystroke.key.as_str();
    let modifiers = keystroke.modifiers;

    if modifiers.control && !modifiers.alt && !modifiers.platform {
        let ctrl_byte = match key {
            "a" => Some(0x01),
            "b" => Some(0x02),
            "c" if !modifiers.shift => Some(0x03),
            "d" => Some(0x04),
            "e" => Some(0x05),
            "f" => Some(0x06),
            "g" => Some(0x07),
            "h" => Some(0x08),
            "i" => Some(0x09),
            "j" => Some(0x0A),
            "k" => Some(0x0B),
            "l" => Some(0x0C),
            "m" => Some(0x0D),
            "n" => Some(0x0E),
            "o" => Some(0x0F),
            "p" => Some(0x10),
            "q" => Some(0x11),
            "r" => Some(0x12),
            "s" => Some(0x13),
            "t" => Some(0x14),
            "u" => Some(0x15),
            "v" => Some(0x16),
            "w" => Some(0x17),
            "x" => Some(0x18),
            "y" => Some(0x19),
            "z" => Some(0x1A),
            "[" => Some(0x1B),
            "\\" => Some(0x1C),
            "]" => Some(0x1D),
            "space" | "@" => Some(0x00),
            _ => None,
        };
        if let Some(byte) = ctrl_byte {
            return Some(vec![byte]);
        }
    }

    if modifiers.alt && !modifiers.control && !modifiers.platform {
        if key == "backspace" {
            return Some(vec![0x1B, 0x7F]);
        }
        if key.len() == 1 {
            let b = key.as_bytes()[0];
            if b.is_ascii_graphic() {
                let ch = if modifiers.shift && b.is_ascii_alphabetic() {
                    b.to_ascii_uppercase()
                } else {
                    b
                };
                return Some(vec![0x1B, ch]);
            }
        }
    }

    if key == "tab" && modifiers.shift {
        return Some(b"\x1b[Z".to_vec());
    }

    if let Some(mod_code) = xterm_modifier_code(modifiers) {
        if let Some(letter) = match key {
            "up" => Some(b'A'),
            "down" => Some(b'B'),
            "right" => Some(b'C'),
            "left" => Some(b'D'),
            "home" => Some(b'H'),
            "end" => Some(b'F'),
            _ => None,
        } {
            return Some(format!("\x1b[1;{mod_code}{}", letter as char).into_bytes());
        }
        if let Some(tilde_num) = match key {
            "insert" => Some(2),
            "delete" => Some(3),
            "pageup" => Some(5),
            "pagedown" => Some(6),
            _ => None,
        } {
            return Some(format!("\x1b[{tilde_num};{mod_code}~").into_bytes());
        }
    }

    let bytes: &[u8] = match key {
        "enter" => b"\r",
        "backspace" => b"\x7f",
        "tab" => b"\t",
        "escape" => b"\x1b",
        "up" => {
            if app_cursor {
                b"\x1bOA"
            } else {
                b"\x1b[A"
            }
        }
        "down" => {
            if app_cursor {
                b"\x1bOB"
            } else {
                b"\x1b[B"
            }
        }
        "right" => {
            if app_cursor {
                b"\x1bOC"
            } else {
                b"\x1b[C"
            }
        }
        "left" => {
            if app_cursor {
                b"\x1bOD"
            } else {
                b"\x1b[D"
            }
        }
        "home" => b"\x1b[H",
        "end" => b"\x1b[F",
        "insert" => b"\x1b[2~",
        "delete" => b"\x1b[3~",
        "pageup" => b"\x1b[5~",
        "pagedown" => b"\x1b[6~",
        "f1" => b"\x1bOP",
        "f2" => b"\x1bOQ",
        "f3" => b"\x1bOR",
        "f4" => b"\x1bOS",
        "f5" => b"\x1b[15~",
        "f6" => b"\x1b[17~",
        "f7" => b"\x1b[18~",
        "f8" => b"\x1b[19~",
        "f9" => b"\x1b[20~",
        "f10" => b"\x1b[21~",
        "f11" => b"\x1b[23~",
        "f12" => b"\x1b[24~",
        _ => return None,
    };

    Some(bytes.to_vec())
}

fn hsla_rgb(r: u8, g: u8, b: u8) -> Hsla {
    rgb(((u32::from(r)) << 16) | ((u32::from(g)) << 8) | u32::from(b)).into()
}

pub fn resolve_color(color: AnsiColor, bold: bool) -> Hsla {
    match color {
        AnsiColor::Spec(Rgb { r, g, b }) => hsla_rgb(r, g, b),
        AnsiColor::Named(named) => named_color(if bold { brighten_named(named) } else { named }),
        AnsiColor::Indexed(idx) => {
            let effective = if bold && idx < 8 { idx + 8 } else { idx };
            indexed_color(effective)
        }
    }
}

fn brighten_named(named: NamedColor) -> NamedColor {
    match named {
        NamedColor::Black => NamedColor::BrightBlack,
        NamedColor::Red => NamedColor::BrightRed,
        NamedColor::Green => NamedColor::BrightGreen,
        NamedColor::Yellow => NamedColor::BrightYellow,
        NamedColor::Blue => NamedColor::BrightBlue,
        NamedColor::Magenta => NamedColor::BrightMagenta,
        NamedColor::Cyan => NamedColor::BrightCyan,
        NamedColor::White => NamedColor::BrightWhite,
        other => other,
    }
}

pub fn dim_color(mut c: Hsla) -> Hsla {
    c.l *= 0.67;
    c
}

fn named_color(named: NamedColor) -> Hsla {
    match named {
        NamedColor::Foreground | NamedColor::BrightForeground => fg_terminal(),
        NamedColor::DimForeground => dim_color(fg_terminal()),
        NamedColor::Background => bg_canvas(),
        NamedColor::Black | NamedColor::DimBlack => hsla_rgb(0x1D, 0x20, 0x26),
        NamedColor::Red | NamedColor::DimRed => hsla_rgb(0xE0, 0x6C, 0x75),
        NamedColor::Green | NamedColor::DimGreen => hsla_rgb(0x4E, 0xC9, 0x94),
        NamedColor::Yellow | NamedColor::DimYellow => hsla_rgb(0xE5, 0xB5, 0x67),
        NamedColor::Blue | NamedColor::DimBlue => hsla_rgb(0x61, 0xAF, 0xEF),
        NamedColor::Magenta | NamedColor::DimMagenta => hsla_rgb(0xC6, 0x78, 0xDD),
        NamedColor::Cyan | NamedColor::DimCyan => hsla_rgb(0x56, 0xB6, 0xC2),
        NamedColor::White | NamedColor::DimWhite => hsla_rgb(0xD8, 0xDE, 0xE9),
        NamedColor::BrightBlack => hsla_rgb(0x5C, 0x63, 0x70),
        NamedColor::BrightRed => hsla_rgb(0xF0, 0x7D, 0x86),
        NamedColor::BrightGreen => hsla_rgb(0x66, 0xD9, 0xA8),
        NamedColor::BrightYellow => hsla_rgb(0xF0, 0xC6, 0x74),
        NamedColor::BrightBlue => hsla_rgb(0x79, 0xC0, 0xFF),
        NamedColor::BrightMagenta => hsla_rgb(0xD5, 0x8C, 0xEC),
        NamedColor::BrightCyan => hsla_rgb(0x6F, 0xCC, 0xD8),
        NamedColor::BrightWhite => hsla_rgb(0xF0, 0xF4, 0xF8),
        NamedColor::Cursor => cursor_bg(),
    }
}

fn indexed_color(idx: u8) -> Hsla {
    match idx {
        0 => named_color(NamedColor::Black),
        1 => named_color(NamedColor::Red),
        2 => named_color(NamedColor::Green),
        3 => named_color(NamedColor::Yellow),
        4 => named_color(NamedColor::Blue),
        5 => named_color(NamedColor::Magenta),
        6 => named_color(NamedColor::Cyan),
        7 => named_color(NamedColor::White),
        8 => named_color(NamedColor::BrightBlack),
        9 => named_color(NamedColor::BrightRed),
        10 => named_color(NamedColor::BrightGreen),
        11 => named_color(NamedColor::BrightYellow),
        12 => named_color(NamedColor::BrightBlue),
        13 => named_color(NamedColor::BrightMagenta),
        14 => named_color(NamedColor::BrightCyan),
        15 => named_color(NamedColor::BrightWhite),
        16..=231 => {
            let v = idx - 16;
            let r = v / 36;
            let g = (v % 36) / 6;
            let b = v % 6;
            let map = |c: u8| if c == 0 { 0 } else { 55 + c * 40 };
            hsla_rgb(map(r), map(g), map(b))
        }
        232..=255 => {
            let gray = 8 + (idx - 232) * 10;
            hsla_rgb(gray, gray, gray)
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Keystroke, Modifiers};

    use super::{MouseBtn, MouseEvent, encode_keystroke, encode_mouse_event, format_paste_bytes};

    fn ks(key: &str, modifiers: Modifiers) -> Keystroke {
        Keystroke {
            modifiers,
            key: key.to_string(),
            key_char: None,
        }
    }

    #[test]
    fn normalizes_crlf_and_lf_to_cr() {
        assert_eq!(format_paste_bytes("a\r\nb\nc", false), b"a\rb\rc");
    }

    #[test]
    fn wraps_bracketed_paste_when_enabled() {
        assert_eq!(
            format_paste_bytes("ls\r\n", true),
            b"\x1b[200~ls\r\x1b[201~"
        );
    }

    #[test]
    fn encodes_xterm_modifiers_and_alt_keys() {
        assert_eq!(
            encode_keystroke(&ks("left", Modifiers::control()), false),
            Some(b"\x1b[1;5D".to_vec())
        );
        assert_eq!(
            encode_keystroke(&ks("tab", Modifiers::shift()), false),
            Some(b"\x1b[Z".to_vec())
        );
        assert_eq!(
            encode_keystroke(&ks("b", Modifiers::alt()), false),
            Some(b"\x1bb".to_vec())
        );
        assert_eq!(
            encode_keystroke(&ks("c", Modifiers::control()), false),
            Some(vec![0x03])
        );
        assert_eq!(
            encode_keystroke(&ks("x", Modifiers::control()), false),
            Some(vec![0x18])
        );
    }

    #[test]
    fn encodes_sgr_and_legacy_mouse_events() {
        assert_eq!(
            encode_mouse_event(
                MouseEvent::Press(MouseBtn::Left),
                9,
                4,
                Modifiers::none(),
                true
            ),
            Some(b"\x1b[<0;10;5M".to_vec())
        );
        assert_eq!(
            encode_mouse_event(
                MouseEvent::Release(MouseBtn::Left),
                9,
                4,
                Modifiers::none(),
                true
            ),
            Some(b"\x1b[<0;10;5m".to_vec())
        );
        assert_eq!(
            encode_mouse_event(MouseEvent::WheelUp, 0, 0, Modifiers::control(), true),
            Some(b"\x1b[<80;1;1M".to_vec())
        );
        assert_eq!(
            encode_mouse_event(
                MouseEvent::Press(MouseBtn::Right),
                0,
                0,
                Modifiers::none(),
                false
            ),
            Some(vec![0x1b, b'[', b'M', 34, 33, 33])
        );
    }
}
