use alacritty_terminal::vte::ansi::{Color as AnsiColor, NamedColor, Rgb};
use eframe::egui::{Color32, Key, Modifiers};

pub const BG_CANVAS: Color32 = Color32::from_rgb(0x11, 0x13, 0x17);
pub const FG_DEFAULT: Color32 = Color32::from_rgb(0xD8, 0xDE, 0xE9);
pub const SELECTION_BG: Color32 = Color32::from_rgb(0x26, 0x4F, 0x78);
pub const CURSOR_BG: Color32 = Color32::from_rgb(0xD8, 0xDE, 0xE9);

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
    if modifiers.ctrl {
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
    if modifiers.ctrl {
        mask |= 4;
    }
    if mask == 0 { None } else { Some(mask + 1) }
}

pub fn encode_key(key: Key, modifiers: Modifiers, app_cursor: bool) -> Option<Vec<u8>> {
    if modifiers.ctrl && !modifiers.alt {
        let ctrl_byte = match key {
            Key::A => Some(0x01),
            Key::B => Some(0x02),
            Key::D => Some(0x04),
            Key::E => Some(0x05),
            Key::F => Some(0x06),
            Key::G => Some(0x07),
            Key::H => Some(0x08),
            Key::I => Some(0x09),
            Key::J => Some(0x0A),
            Key::K => Some(0x0B),
            Key::L => Some(0x0C),
            Key::M => Some(0x0D),
            Key::N => Some(0x0E),
            Key::O => Some(0x0F),
            Key::P => Some(0x10),
            Key::Q => Some(0x11),
            Key::R => Some(0x12),
            Key::S => Some(0x13),
            Key::T => Some(0x14),
            Key::U => Some(0x15),
            Key::V => Some(0x16),
            Key::W => Some(0x17),
            Key::X => Some(0x18),
            Key::Y => Some(0x19),
            Key::Z => Some(0x1A),
            Key::OpenBracket => Some(0x1B),
            Key::Backslash => Some(0x1C),
            Key::CloseBracket => Some(0x1D),
            _ => None,
        };
        if let Some(byte) = ctrl_byte {
            return Some(vec![byte]);
        }
    }

    if modifiers.alt && !modifiers.ctrl {
        if key == Key::Backspace {
            return Some(vec![0x1B, 0x7F]);
        }
        if let Some(ch) = alt_ascii_key(key, modifiers.shift) {
            return Some(vec![0x1B, ch]);
        }
    }

    if key == Key::Tab && modifiers.shift {
        return Some(b"\x1b[Z".to_vec());
    }

    if let Some(mod_code) = xterm_modifier_code(modifiers) {
        if let Some(letter) = match key {
            Key::ArrowUp => Some(b'A'),
            Key::ArrowDown => Some(b'B'),
            Key::ArrowRight => Some(b'C'),
            Key::ArrowLeft => Some(b'D'),
            Key::Home => Some(b'H'),
            Key::End => Some(b'F'),
            _ => None,
        } {
            return Some(format!("\x1b[1;{mod_code}{}", letter as char).into_bytes());
        }
        if let Some(tilde_num) = match key {
            Key::Insert => Some(2),
            Key::Delete => Some(3),
            Key::PageUp => Some(5),
            Key::PageDown => Some(6),
            _ => None,
        } {
            return Some(format!("\x1b[{tilde_num};{mod_code}~").into_bytes());
        }
    }

    let bytes: &[u8] = match key {
        Key::Enter => b"\r",
        Key::Backspace => b"\x7f",
        Key::Tab => b"\t",
        Key::Escape => b"\x1b",
        Key::ArrowUp => {
            if app_cursor {
                b"\x1bOA"
            } else {
                b"\x1b[A"
            }
        }
        Key::ArrowDown => {
            if app_cursor {
                b"\x1bOB"
            } else {
                b"\x1b[B"
            }
        }
        Key::ArrowRight => {
            if app_cursor {
                b"\x1bOC"
            } else {
                b"\x1b[C"
            }
        }
        Key::ArrowLeft => {
            if app_cursor {
                b"\x1bOD"
            } else {
                b"\x1b[D"
            }
        }
        Key::Home => b"\x1b[H",
        Key::End => b"\x1b[F",
        Key::Insert => b"\x1b[2~",
        Key::Delete => b"\x1b[3~",
        Key::PageUp => b"\x1b[5~",
        Key::PageDown => b"\x1b[6~",
        Key::F1 => b"\x1bOP",
        Key::F2 => b"\x1bOQ",
        Key::F3 => b"\x1bOR",
        Key::F4 => b"\x1bOS",
        Key::F5 => b"\x1b[15~",
        Key::F6 => b"\x1b[17~",
        Key::F7 => b"\x1b[18~",
        Key::F8 => b"\x1b[19~",
        Key::F9 => b"\x1b[20~",
        Key::F10 => b"\x1b[21~",
        Key::F11 => b"\x1b[23~",
        Key::F12 => b"\x1b[24~",
        _ => return None,
    };

    Some(bytes.to_vec())
}

fn alt_ascii_key(key: Key, shift: bool) -> Option<u8> {
    let base = match key {
        Key::A => b'a',
        Key::B => b'b',
        Key::C => b'c',
        Key::D => b'd',
        Key::E => b'e',
        Key::F => b'f',
        Key::G => b'g',
        Key::H => b'h',
        Key::I => b'i',
        Key::J => b'j',
        Key::K => b'k',
        Key::L => b'l',
        Key::M => b'm',
        Key::N => b'n',
        Key::O => b'o',
        Key::P => b'p',
        Key::Q => b'q',
        Key::R => b'r',
        Key::S => b's',
        Key::T => b't',
        Key::U => b'u',
        Key::V => b'v',
        Key::W => b'w',
        Key::X => b'x',
        Key::Y => b'y',
        Key::Z => b'z',
        Key::Period => return Some(b'.'),
        _ => return None,
    };
    Some(if shift {
        base.to_ascii_uppercase()
    } else {
        base
    })
}

pub fn resolve_color(color: AnsiColor, bold: bool) -> Color32 {
    match color {
        AnsiColor::Spec(Rgb { r, g, b }) => Color32::from_rgb(r, g, b),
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

pub fn dim_color(c: Color32) -> Color32 {
    Color32::from_rgb(
        (u16::from(c.r()) * 2 / 3) as u8,
        (u16::from(c.g()) * 2 / 3) as u8,
        (u16::from(c.b()) * 2 / 3) as u8,
    )
}

fn named_color(named: NamedColor) -> Color32 {
    match named {
        NamedColor::Foreground | NamedColor::BrightForeground => FG_DEFAULT,
        NamedColor::DimForeground => dim_color(FG_DEFAULT),
        NamedColor::Background => BG_CANVAS,
        NamedColor::Black | NamedColor::DimBlack => Color32::from_rgb(0x1D, 0x20, 0x26),
        NamedColor::Red | NamedColor::DimRed => Color32::from_rgb(0xE0, 0x6C, 0x75),
        NamedColor::Green | NamedColor::DimGreen => Color32::from_rgb(0x4E, 0xC9, 0x94),
        NamedColor::Yellow | NamedColor::DimYellow => Color32::from_rgb(0xE5, 0xB5, 0x67),
        NamedColor::Blue | NamedColor::DimBlue => Color32::from_rgb(0x61, 0xAF, 0xEF),
        NamedColor::Magenta | NamedColor::DimMagenta => Color32::from_rgb(0xC6, 0x78, 0xDD),
        NamedColor::Cyan | NamedColor::DimCyan => Color32::from_rgb(0x56, 0xB6, 0xC2),
        NamedColor::White | NamedColor::DimWhite => Color32::from_rgb(0xD8, 0xDE, 0xE9),
        NamedColor::BrightBlack => Color32::from_rgb(0x5C, 0x63, 0x70),
        NamedColor::BrightRed => Color32::from_rgb(0xF0, 0x7D, 0x86),
        NamedColor::BrightGreen => Color32::from_rgb(0x66, 0xD9, 0xA8),
        NamedColor::BrightYellow => Color32::from_rgb(0xF0, 0xC6, 0x74),
        NamedColor::BrightBlue => Color32::from_rgb(0x79, 0xC0, 0xFF),
        NamedColor::BrightMagenta => Color32::from_rgb(0xD5, 0x8C, 0xEC),
        NamedColor::BrightCyan => Color32::from_rgb(0x6F, 0xCC, 0xD8),
        NamedColor::BrightWhite => Color32::from_rgb(0xF0, 0xF4, 0xF8),
        NamedColor::Cursor => CURSOR_BG,
    }
}

fn indexed_color(idx: u8) -> Color32 {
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
            Color32::from_rgb(map(r), map(g), map(b))
        }
        232..=255 => {
            let gray = 8 + (idx - 232) * 10;
            Color32::from_rgb(gray, gray, gray)
        }
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Key, Modifiers};

    use super::{MouseBtn, MouseEvent, encode_key, encode_mouse_event, format_paste_bytes};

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
            encode_key(Key::ArrowLeft, Modifiers::CTRL, false),
            Some(b"\x1b[1;5D".to_vec())
        );
        assert_eq!(
            encode_key(Key::Tab, Modifiers::SHIFT, false),
            Some(b"\x1b[Z".to_vec())
        );
        assert_eq!(
            encode_key(Key::B, Modifiers::ALT, false),
            Some(b"\x1bb".to_vec())
        );
    }

    #[test]
    fn encodes_sgr_and_legacy_mouse_events() {
        assert_eq!(
            encode_mouse_event(
                MouseEvent::Press(MouseBtn::Left),
                9,
                4,
                Modifiers::NONE,
                true
            ),
            Some(b"\x1b[<0;10;5M".to_vec())
        );
        assert_eq!(
            encode_mouse_event(
                MouseEvent::Release(MouseBtn::Left),
                9,
                4,
                Modifiers::NONE,
                true
            ),
            Some(b"\x1b[<0;10;5m".to_vec())
        );
        assert_eq!(
            encode_mouse_event(MouseEvent::WheelUp, 0, 0, Modifiers::CTRL, true),
            Some(b"\x1b[<80;1;1M".to_vec())
        );
        assert_eq!(
            encode_mouse_event(
                MouseEvent::Press(MouseBtn::Right),
                0,
                0,
                Modifiers::NONE,
                false
            ),
            Some(vec![0x1b, b'[', b'M', 34, 33, 33])
        );
    }
}
