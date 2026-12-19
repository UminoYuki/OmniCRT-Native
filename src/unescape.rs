/// Unescape SecureCRT-style sequences used by quick buttons and anti-idle:
/// `\\`, `\r`, `\n`, `\t`, `\0`, `\xNN`.
pub fn unescape(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            match bytes[i + 1] {
                b'\\' => {
                    out.push(b'\\');
                    i += 2;
                }
                b'r' => {
                    out.push(b'\r');
                    i += 2;
                }
                b'n' => {
                    out.push(b'\n');
                    i += 2;
                }
                b't' => {
                    out.push(b'\t');
                    i += 2;
                }
                b'0' => {
                    out.push(0);
                    i += 2;
                }
                b'x' | b'X' if i + 3 < bytes.len() => {
                    if let (Some(h), Some(l)) = (from_hex(bytes[i + 2]), from_hex(bytes[i + 3])) {
                        out.push((h << 4) | l);
                        i += 4;
                    } else {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
                _ => {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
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
        assert_eq!(unescape(r"\\r"), br"\r");
        assert_eq!(unescape(r"\0"), vec![0]);
    }

    #[test]
    fn parse_hex_variants() {
        assert_eq!(parse_hex("03").unwrap(), vec![0x03]);
        assert_eq!(parse_hex("00 1b 5b").unwrap(), vec![0x00, 0x1b, 0x5b]);
        assert_eq!(parse_hex("0x0d,0x0a").unwrap(), vec![0x0d, 0x0a]);
    }
}
