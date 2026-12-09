use gpui::Keystroke;

pub fn encode_terminal_keystroke(
    keystroke: &Keystroke,
    application_cursor: bool,
) -> Option<Vec<u8>> {
    let mods = keystroke.modifiers;
    if mods.platform || mods.function {
        return None;
    }

    let key = keystroke.key.as_str();

    if mods.control && !mods.alt {
        if let Some(ctrl_byte) = encode_ctrl_key(key, mods.shift) {
            return Some(vec![ctrl_byte]);
        }
    }

    let special: Option<&[u8]> = match key {
        "enter" => Some(b"\r"),
        "backspace" => Some(b"\x7f"),
        "tab" => Some(if mods.shift { b"\x1b[Z" } else { b"\t" }),
        "escape" => Some(b"\x1b"),
        "space" => Some(b" "),
        "up" => Some(if application_cursor {
            b"\x1bOA"
        } else {
            b"\x1b[A"
        }),
        "down" => Some(if application_cursor {
            b"\x1bOB"
        } else {
            b"\x1b[B"
        }),
        "right" => Some(if application_cursor {
            b"\x1bOC"
        } else {
            b"\x1b[C"
        }),
        "left" => Some(if application_cursor {
            b"\x1bOD"
        } else {
            b"\x1b[D"
        }),
        "home" => Some(if application_cursor {
            b"\x1bOH"
        } else {
            b"\x1b[H"
        }),
        "end" => Some(if application_cursor {
            b"\x1bOF"
        } else {
            b"\x1b[F"
        }),
        "pageup" => Some(b"\x1b[5~"),
        "pagedown" => Some(b"\x1b[6~"),
        "insert" => Some(b"\x1b[2~"),
        "delete" => Some(b"\x1b[3~"),
        "f1" => Some(b"\x1bOP"),
        "f2" => Some(b"\x1bOQ"),
        "f3" => Some(b"\x1bOR"),
        "f4" => Some(b"\x1bOS"),
        "f5" => Some(b"\x1b[15~"),
        "f6" => Some(b"\x1b[17~"),
        "f7" => Some(b"\x1b[18~"),
        "f8" => Some(b"\x1b[19~"),
        "f9" => Some(b"\x1b[20~"),
        "f10" => Some(b"\x1b[21~"),
        "f11" => Some(b"\x1b[23~"),
        "f12" => Some(b"\x1b[24~"),
        _ => None,
    };

    if let Some(bytes) = special {
        return Some(bytes.to_vec());
    }

    if mods.control {
        return None;
    }

    if let Some(ref key_char) = keystroke.key_char
        && !key_char.is_empty()
    {
        let mut out = Vec::with_capacity(key_char.len() + usize::from(mods.alt));
        if mods.alt {
            out.push(0x1b);
        }
        out.extend_from_slice(key_char.as_bytes());
        return Some(out);
    }

    if key.chars().count() == 1 {
        let mut out = Vec::with_capacity(key.len() + usize::from(mods.alt));
        if mods.alt {
            out.push(0x1b);
        }
        if mods.shift {
            out.extend_from_slice(key.to_uppercase().as_bytes());
        } else {
            out.extend_from_slice(key.as_bytes());
        }
        return Some(out);
    }

    None
}

fn encode_ctrl_key(key: &str, shift: bool) -> Option<u8> {
    if key.len() == 1 {
        let b = key.as_bytes()[0].to_ascii_lowercase();
        if b.is_ascii_lowercase() && !shift {
            return Some(b - b'a' + 1);
        }
        return match b {
            b'@' | b'2' => Some(0x00),
            b'[' => Some(0x1b),
            b'\\' => Some(0x1c),
            b']' => Some(0x1d),
            b'^' | b'6' => Some(0x1e),
            b'_' | b'-' => Some(0x1f),
            _ => None,
        };
    }
    if key == "space" {
        return Some(0x00);
    }
    None
}

pub fn encode_paste_bytes(text: &str, bracketed_paste: bool) -> Vec<u8> {
    let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
    if !bracketed_paste {
        return normalized.into_bytes();
    }
    let mut out = Vec::with_capacity(normalized.len() + 12);
    out.extend_from_slice(b"\x1b[200~");
    out.extend_from_slice(normalized.as_bytes());
    out.extend_from_slice(b"\x1b[201~");
    out
}
