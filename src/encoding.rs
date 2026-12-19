use encoding_rs::{Encoding, BIG5, GBK, UTF_8};

/// Map a session `encoding` field onto an `encoding_rs` codec.
/// `gb2312` is decoded with the GBK decoder (CP936), matching Windows behaviour.
pub fn encoding_for(name: &str) -> &'static Encoding {
    match name.trim().to_ascii_lowercase().as_str() {
        "utf-8" | "utf8" | "utf_8" => UTF_8,
        "gbk" | "cp936" | "windows-936" | "gb2312" | "gb2312-80" | "euc-cn" => GBK,
        "big5" | "big-5" | "cp950" => BIG5,
        other => Encoding::for_label(other.as_bytes()).unwrap_or(UTF_8),
    }
}

/// Stateful streaming decoder so multi-byte CJK characters split across
/// TCP/serial packets never corrupt.
pub struct StreamDecoder {
    decoder: encoding_rs::Decoder,
}

impl StreamDecoder {
    pub fn new(encoding_name: &str) -> Self {
        Self {
            decoder: encoding_for(encoding_name).new_decoder(),
        }
    }

    pub fn decode(&mut self, input: &[u8], last: bool) -> String {
        let mut out = String::with_capacity(input.len().saturating_mul(2).max(8));
        let mut rest = input;
        loop {
            let (result, read, _) = self.decoder.decode_to_string(rest, &mut out, last);
            rest = &rest[read..];
            match result {
                encoding_rs::CoderResult::InputEmpty => break,
                encoding_rs::CoderResult::OutputFull => {
                    out.reserve(64);
                }
            }
        }
        out
    }
}

/// Encode a Unicode string back to the session encoding (keyboard / send path).
pub fn encode_text(encoding_name: &str, text: &str) -> Vec<u8> {
    let enc = encoding_for(encoding_name);
    if enc == UTF_8 {
        return text.as_bytes().to_vec();
    }
    let (cow, _, _) = enc.encode(text);
    cow.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_split_multibyte_across_chunks() {
        // "中文" is E4 B8 AD E6 96 87
        let bytes = "中文OK".as_bytes();
        let mut dec = StreamDecoder::new("utf-8");
        let a = dec.decode(&bytes[..2], false); // incomplete 中
        let b = dec.decode(&bytes[2..5], false); // rest of 中 + start of 文
        let c = dec.decode(&bytes[5..], true);
        let joined = format!("{a}{b}{c}");
        assert_eq!(joined, "中文OK");
    }

    #[test]
    fn gbk_split_across_chunks() {
        // GBK for "中文": D6 D0 CE C4
        let gbk = [0xD6, 0xD0, 0xCE, 0xC4, b'!'];
        let mut dec = StreamDecoder::new("gbk");
        let a = dec.decode(&gbk[..1], false);
        assert!(a.is_empty(), "lead byte must be held, got {a:?}");
        let b = dec.decode(&gbk[1..3], false);
        let c = dec.decode(&gbk[3..], true);
        assert_eq!(format!("{a}{b}{c}"), "中文!");
    }

    #[test]
    fn gb2312_alias_uses_gbk() {
        let gbk = [0xB2, 0xE2, 0xCA, 0xD4]; // 测试
        let mut dec = StreamDecoder::new("gb2312");
        assert_eq!(dec.decode(&gbk, true), "测试");
    }

    #[test]
    fn big5_round_trip_label() {
        let enc = encoding_for("big5");
        let (bytes, _, _) = enc.encode("測試");
        let mut dec = StreamDecoder::new("big5");
        // split inside the first character
        let a = dec.decode(&bytes[..1], false);
        let b = dec.decode(&bytes[1..], true);
        assert_eq!(format!("{a}{b}"), "測試");
    }

    #[test]
    fn encode_gbk_keyboard() {
        let bytes = encode_text("gbk", "中");
        assert_eq!(bytes, vec![0xD6, 0xD0]);
    }
}
