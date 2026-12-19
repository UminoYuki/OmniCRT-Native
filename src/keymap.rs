//! Terminal key encoding and `WM_CHAR` filtering.
//!
//! Windows delivers Enter, Tab, Backspace, and Escape twice: once as
//! `WM_KEYDOWN` and again as `WM_CHAR` after `TranslateMessage`. Control keys
//! are handled only on `WM_KEYDOWN`. `WM_CHAR` keeps printable text, including
//! UTF-16 surrogate pairs from IME input.

pub fn key_down(vk: u16, ctrl: bool, alt: bool, app_cursor: bool) -> Option<Vec<u8>> {
    if ctrl && !alt {
        let byte = match vk {
            0x41..=0x5A => (vk - 0x40) as u8, // Ctrl+A .. Ctrl+Z
            0xDB => 0x1B,                     // Ctrl+[
            0xDC => 0x1C,                     // Ctrl+\
            0xDD => 0x1D,                     // Ctrl+]
            _ => 0,
        };
        if byte != 0 {
            return Some(vec![byte]);
        }
    }

    let seq: Option<&[u8]> = match vk {
        0x0D => Some(b"\r"),   // Enter
        0x09 => Some(b"\t"),   // Tab
        0x08 => Some(b"\x7f"), // Backspace
        0x1B => Some(b"\x1b"), // Escape
        0x26 => Some(if app_cursor { b"\x1bOA" } else { b"\x1b[A" }),
        0x28 => Some(if app_cursor { b"\x1bOB" } else { b"\x1b[B" }),
        0x27 => Some(if app_cursor { b"\x1bOC" } else { b"\x1b[C" }),
        0x25 => Some(if app_cursor { b"\x1bOD" } else { b"\x1b[D" }),
        0x24 => Some(b"\x1b[H"),  // Home
        0x23 => Some(b"\x1b[F"),  // End
        0x21 => Some(b"\x1b[5~"), // PgUp
        0x22 => Some(b"\x1b[6~"), // PgDn
        0x2D => Some(b"\x1b[2~"), // Insert
        0x2E => Some(b"\x1b[3~"), // Delete
        0x70 => Some(b"\x1bOP"),  // F1
        0x71 => Some(b"\x1bOQ"),
        0x72 => Some(b"\x1bOR"),
        0x73 => Some(b"\x1bOS"),
        0x74 => Some(b"\x1b[15~"),
        0x75 => Some(b"\x1b[17~"),
        0x76 => Some(b"\x1b[18~"),
        0x77 => Some(b"\x1b[19~"),
        0x78 => Some(b"\x1b[20~"),
        0x79 => Some(b"\x1b[21~"),
        0x7A => Some(b"\x1b[23~"),
        0x7B => Some(b"\x1b[24~"),
        _ => None,
    };
    let seq = seq?;
    if alt {
        let mut out = vec![0x1b];
        out.extend_from_slice(seq);
        Some(out)
    } else {
        Some(seq.to_vec())
    }
}

pub fn alt_letter(vk: u16) -> Option<Vec<u8>> {
    if (0x41..=0x5A).contains(&vk) {
        Some(vec![0x1b, (vk as u8) + 32])
    } else {
        None
    }
}

/// True when a `WM_CHAR` UTF-16 unit should become terminal text.
///
/// Surrogate halves are kept so the window procedure can join a pair.
/// C0 controls and DEL are rejected because `WM_KEYDOWN` already sent them.
pub fn wm_char_unit_is_text(unit: u16) -> bool {
    if (0xD800..=0xDFFF).contains(&unit) {
        return true;
    }
    unit >= 0x20 && unit != 0x7F
}

/// Decode one `WM_CHAR` unit, joining a pending high surrogate.
/// Returns `(pending_high, decoded_char)`.
pub fn decode_wm_char(pending_high: u16, unit: u16) -> (u16, Option<char>) {
    if !wm_char_unit_is_text(unit) {
        return (0, None);
    }
    if (0xD800..=0xDBFF).contains(&unit) {
        return (unit, None);
    }
    if (0xDC00..=0xDFFF).contains(&unit) {
        if pending_high == 0 {
            return (0, None);
        }
        let ch = char::decode_utf16([pending_high, unit])
            .next()
            .and_then(|r| r.ok());
        return (0, ch);
    }
    (0, char::from_u32(unit as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keydown_sends_enter_backspace_tab_once() {
        assert_eq!(key_down(0x0D, false, false, false).unwrap(), b"\r");
        assert_eq!(key_down(0x08, false, false, false).unwrap(), b"\x7f");
        assert_eq!(key_down(0x09, false, false, false).unwrap(), b"\t");
        assert_eq!(key_down(0x1B, false, false, false).unwrap(), b"\x1b");
    }

    #[test]
    fn wm_char_drops_controls_that_keydown_already_sent() {
        for unit in [0x08u16, 0x09, 0x0D, 0x1B, 0x7F, 0x03] {
            assert!(!wm_char_unit_is_text(unit), "unit {unit:#x}");
            assert_eq!(decode_wm_char(0, unit), (0, None));
        }
    }

    #[test]
    fn wm_char_keeps_ascii_and_ime_cjk() {
        assert_eq!(decode_wm_char(0, b'A' as u16), (0, Some('A')));
        let zhong = '中' as u16;
        assert_eq!(decode_wm_char(0, zhong), (0, Some('中')));
    }

    #[test]
    fn wm_char_joins_surrogate_pair() {
        // U+1F600 GRINNING FACE, UTF-16 D83D DE00
        let (pending, first) = decode_wm_char(0, 0xD83D);
        assert_eq!(pending, 0xD83D);
        assert!(first.is_none());
        let (pending, ch) = decode_wm_char(pending, 0xDE00);
        assert_eq!(pending, 0);
        assert_eq!(ch, Some('😀'));
    }

    #[test]
    fn arrows_follow_application_cursor_mode() {
        assert_eq!(key_down(0x26, false, false, false).unwrap(), b"\x1b[A");
        assert_eq!(key_down(0x26, false, false, true).unwrap(), b"\x1bOA");
    }
}
