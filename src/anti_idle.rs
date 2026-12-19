//! Anti-idle policy.
//!
//! Legacy OmniCRT stores `"antiIdleString": "NOP"` to mean a protocol no-op,
//! not the characters N, O, and P typed into the shell.

use crate::telnet::{escape_payload, IAC, NOP};
use crate::unescape::unescape;

/// What an enabled anti-idle timer should put on the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AntiIdleSend {
    /// Telnet `IAC NOP`, SSH keepalive, or a serial no-op.
    ProtocolNop,
    /// Custom bytes after `\r`, `\n`, `\xNN` unescaping.
    Payload(Vec<u8>),
}

/// `None` when anti-idle is disabled.
pub fn anti_idle_send(enabled: bool, raw: &str) -> Option<AntiIdleSend> {
    if !enabled {
        return None;
    }
    if is_protocol_noop(raw) {
        Some(AntiIdleSend::ProtocolNop)
    } else {
        Some(AntiIdleSend::Payload(unescape(raw)))
    }
}

/// `NOP`, `NOOP`, `IAC NOP`, or an empty string mean protocol keepalive.
pub fn is_protocol_noop(raw: &str) -> bool {
    let text = raw.trim();
    text.is_empty()
        || text.eq_ignore_ascii_case("NOP")
        || text.eq_ignore_ascii_case("NOOP")
        || text.eq_ignore_ascii_case("IAC NOP")
}

/// Raw Telnet `IAC NOP`. This must not pass through `escape_payload`, which
/// would double `0xFF` and turn the command into literal data.
pub fn telnet_iac_nop() -> [u8; 2] {
    [IAC, NOP]
}

/// Bytes written to a Telnet socket for one anti-idle action.
pub fn telnet_anti_idle_frame(action: &AntiIdleSend) -> Vec<u8> {
    match action {
        AntiIdleSend::ProtocolNop => telnet_iac_nop().to_vec(),
        AntiIdleSend::Payload(data) => escape_payload(data),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nop_tokens_are_protocol_keepalive() {
        for raw in ["NOP", "nop", "  NOOP ", "NoOp", "iac nop", "IAC NOP", ""] {
            assert!(
                matches!(anti_idle_send(true, raw), Some(AntiIdleSend::ProtocolNop)),
                "{raw:?}"
            );
        }
    }

    #[test]
    fn telnet_nop_is_raw_iac_and_not_ascii() {
        let action = anti_idle_send(true, "NOP").unwrap();
        let frame = telnet_anti_idle_frame(&action);
        assert_eq!(frame, vec![0xFF, 0xF1]);
        assert_ne!(frame, b"NOP");
        assert_ne!(frame, vec![0x4E, 0x4F, 0x50]);
        // Escaping IAC would corrupt the command into a literal 0xFF.
        assert_ne!(frame, escape_payload(&[0xFF, 0xF1]));
    }

    #[test]
    fn custom_strings_still_unescape() {
        let crlf = anti_idle_send(true, r"\r\n").unwrap();
        assert_eq!(telnet_anti_idle_frame(&crlf), b"\r\n");
        let nul = anti_idle_send(true, r"\x00").unwrap();
        assert_eq!(nul, AntiIdleSend::Payload(vec![0x00]));
        let word = anti_idle_send(true, "hello").unwrap();
        assert_eq!(word, AntiIdleSend::Payload(b"hello".to_vec()));
    }

    #[test]
    fn disabled_sends_nothing() {
        assert_eq!(anti_idle_send(false, "NOP"), None);
        assert_eq!(anti_idle_send(false, r"\r\n"), None);
    }
}
