/// One step produced when unescaping a SecureCRT-style quick button string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendStep {
    Bytes(Vec<u8>),
    PauseMs(u64),
}

/// Unescape SecureCRT-style sequences used by quick buttons and anti-idle:
/// `\\`, `\r`, `\n`, `\t`, `\e` (ESC), `\b` (BS), `\0`, `\xNN`.
pub fn unescape(input: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    for step in unescape_steps(input, false) {
        if let SendStep::Bytes(chunk) = step {
            out.extend_from_slice(&chunk);
        }
    }
    out
}

/// Unescape a quick-button send string into byte chunks and pauses.
/// Supports `\\`, `\r`, `\n`, `\t`, `\e` (ESC), `\b` (BS), `\0`, `\xNN`, and
/// `\p` (1 second pause, SecureCRT convention). If `send_enter` is true and
/// the final byte chunk does not end with `\r` or `\n`, appends `\r`.
pub fn unescape_steps(input: &str, send_enter: bool) -> Vec<SendStep> {
    let bytes = input.as_bytes();
    let mut steps: Vec<SendStep> = Vec::new();
    let mut buf = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            match bytes[i + 1] {
                b'\\' => {
                    buf.push(b'\\');
                    i += 2;
                }
                b'r' => {
                    buf.push(b'\r');
                    i += 2;
                }
                b'n' => {
                    buf.push(b'\n');
                    i += 2;
                }
                b't' => {
                    buf.push(b'\t');
                    i += 2;
                }
                b'e' => {
                    buf.push(0x1b);
                    i += 2;
                }
                b'b' => {
                    buf.push(0x08);
                    i += 2;
                }
                b'0' => {
                    buf.push(0);
                    i += 2;
                }
                b'p' => {
                    if !buf.is_empty() {
                        steps.push(SendStep::Bytes(std::mem::take(&mut buf)));
                    }
                    steps.push(SendStep::PauseMs(1000));
                    i += 2;
                }
                b'x' | b'X' if i + 3 < bytes.len() => {
                    if let (Some(h), Some(l)) = (from_hex(bytes[i + 2]), from_hex(bytes[i + 3])) {
                        buf.push((h << 4) | l);
                        i += 4;
                    } else {
                        buf.push(bytes[i]);
                        i += 1;
                    }
                }
                _ => {
                    buf.push(bytes[i]);
                    i += 1;
                }
            }
        } else {
            buf.push(bytes[i]);
            i += 1;
        }
    }
    if !buf.is_empty() {
        steps.push(SendStep::Bytes(buf));
    }
    if send_enter {
        let ends_nl = matches!(
            steps.last(),
            Some(SendStep::Bytes(b)) if b.ends_with(b"\r") || b.ends_with(b"\n")
        );
        if !ends_nl {
            match steps.last_mut() {
                Some(SendStep::Bytes(b)) => b.push(b'\r'),
                _ => steps.push(SendStep::Bytes(vec![b'\r'])),
            }
        }
    }
    steps
}

/// Parse a hex dump such as `"03"`, `"00 1b 5b"`, or `"0x03,0x1b"`.
pub fn parse_hex(input: &str) -> Result<Vec<u8>, String> {
    let stripped = input.replace("0x", "").replace("0X", "");
    let cleaned: String = stripped.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }
    if cleaned.len() % 2 != 0 {
        return Err("hex payload must contain an even number of digits".into());
    }
    let bytes = cleaned.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        let h = from_hex(bytes[i]).unwrap();
        let l = from_hex(bytes[i + 1]).unwrap();
        out.push((h << 4) | l);
        i += 2;
    }
    Ok(out)
}

fn from_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unescape_common_sequences() {
        assert_eq!(unescape(r"show ver\r"), b"show ver\r");
        assert_eq!(unescape(r"a\nb"), b"a\nb");
        assert_eq!(unescape(r"\x00\x1b"), vec![0x00, 0x1b]);
        assert_eq!(unescape(r"\e\b"), vec![0x1b, 0x08]);
        assert_eq!(unescape(r"\\r"), br"\r");
        assert_eq!(unescape(r"\0"), vec![0]);
    }

    #[test]
    fn unescape_steps_supports_pause_and_enter() {
        let steps = unescape_steps(r"cd f\r\pload preconfig PER_HAYEX", true);
        assert_eq!(
            steps,
            vec![
                SendStep::Bytes(b"cd f\r".to_vec()),
                SendStep::PauseMs(1000),
                SendStep::Bytes(b"load preconfig PER_HAYEX\r".to_vec()),
            ]
        );
        let escaped = unescape_steps(r"\\p", false);
        assert_eq!(escaped, vec![SendStep::Bytes(br"\p".to_vec())]);
    }

    #[test]
    fn parse_hex_variants() {
        assert_eq!(parse_hex("03").unwrap(), vec![0x03]);
        assert_eq!(parse_hex("00 1b 5b").unwrap(), vec![0x00, 0x1b, 0x5b]);
        assert_eq!(parse_hex("0x0d,0x0a").unwrap(), vec![0x0d, 0x0a]);
    }
}