//! RFC 854 Telnet IAC negotiation, including SGA, ECHO, TTYPE and NAWS.

pub const IAC: u8 = 255;
pub const DONT: u8 = 254;
pub const DO: u8 = 253;
pub const WONT: u8 = 252;
pub const WILL: u8 = 251;
pub const SB: u8 = 250;
pub const SE: u8 = 240;
pub const NOP: u8 = 241;
pub const GA: u8 = 249;

pub const OPT_ECHO: u8 = 1;
pub const OPT_SGA: u8 = 3;
pub const OPT_TTYPE: u8 = 24;
pub const OPT_NAWS: u8 = 31;

pub const TTYPE_IS: u8 = 0;
pub const TTYPE_SEND: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Data,
    Iac,
    Verb(u8),
    Sb,
    SbIac,
}

#[derive(Debug, Clone)]
pub struct TelnetCodec {
    state: State,
    sb_opt: u8,
    sb_got_opt: bool,
    sb_buf: Vec<u8>,
    pub cols: u16,
    pub rows: u16,
    pub term_type: String,
    pub local_echo: bool,
    we_will_naws: bool,
    we_will_ttype: bool,
    we_will_sga: bool,
    we_do_sga: bool,
    we_do_echo: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TelnetOutput {
    /// Application payload with IAC sequences removed.
    pub payload: Vec<u8>,
    /// Bytes that must be written back to the peer.
    pub reply: Vec<u8>,
}

impl TelnetCodec {
    pub fn new(term_type: impl Into<String>, cols: u16, rows: u16) -> Self {
        Self {
            state: State::Data,
            sb_opt: 0,
            sb_got_opt: false,
            sb_buf: Vec::new(),
            cols: cols.max(1),
            rows: rows.max(1),
            term_type: term_type.into(),
            local_echo: true,
            we_will_naws: false,
            we_will_ttype: false,
            we_will_sga: false,
            we_do_sga: false,
            we_do_echo: false,
        }
    }

    /// Opening offer: we will SGA and ask the server to suppress go-ahead / echo.
    pub fn initial_handshake(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        self.we_will_sga = true;
        out.extend_from_slice(&[IAC, WILL, OPT_SGA]);
        out.extend_from_slice(&[IAC, DO, OPT_SGA]);
        out.extend_from_slice(&[IAC, DO, OPT_ECHO]);
        out
    }

    pub fn feed(&mut self, input: &[u8]) -> TelnetOutput {
        let mut out = TelnetOutput::default();
        for &b in input {
            self.step(b, &mut out);
        }
        out
    }

    pub fn resize(&mut self, cols: u16, rows: u16) -> Vec<u8> {
        self.cols = cols.max(1);
        self.rows = rows.max(1);
        if self.we_will_naws {
            naws_packet(self.cols, self.rows)
        } else {
            Vec::new()
        }
    }

    fn step(&mut self, b: u8, out: &mut TelnetOutput) {
        match self.state {
            State::Data => {
                if b == IAC {
                    self.state = State::Iac;
                } else {
                    out.payload.push(b);
                }
            }
            State::Iac => match b {
                IAC => {
                    out.payload.push(IAC);
                    self.state = State::Data;
                }
                WILL | WONT | DO | DONT => self.state = State::Verb(b),
                SB => {
                    self.sb_buf.clear();
                    self.sb_got_opt = false;
                    self.state = State::Sb;
                }
                SE | NOP | GA | 243 | 244 | 245 | 246 | 247 | 248 => {
                    self.state = State::Data;
                }
                _ => self.state = State::Data,
            },
            State::Verb(verb) => {
                self.handle_verb(verb, b, out);
                self.state = State::Data;
            }
            State::Sb => {
                if b == IAC {
                    self.state = State::SbIac;
                } else {
                    if !self.sb_got_opt {
                        self.sb_opt = b;
                        self.sb_got_opt = true;
                    } else {
                        self.sb_buf.push(b);
                    }
                }
            }
            State::SbIac => {
                if b == IAC {
                    self.sb_buf.push(IAC);
                    self.state = State::Sb;
                } else if b == SE {
                    self.handle_subneg(out);
                    self.state = State::Data;
                } else {
                    self.state = State::Data;
                }
            }
        }
    }

    fn handle_verb(&mut self, verb: u8, opt: u8, out: &mut TelnetOutput) {
        match verb {
            DO => match opt {
                OPT_SGA => {
                    if !self.we_will_sga {
                        self.we_will_sga = true;
                        out.reply.extend_from_slice(&[IAC, WILL, OPT_SGA]);
                    }
                }
                OPT_TTYPE => {
                    if !self.we_will_ttype {
                        self.we_will_ttype = true;
                        out.reply.extend_from_slice(&[IAC, WILL, OPT_TTYPE]);
                    }
                }
                OPT_NAWS => {
                    if !self.we_will_naws {
                        self.we_will_naws = true;
                        out.reply.extend_from_slice(&[IAC, WILL, OPT_NAWS]);
                    }
                    out.reply
                        .extend_from_slice(&naws_packet(self.cols, self.rows));
                }
                OPT_ECHO => {
                    // We do not echo on behalf of the server.
                    out.reply.extend_from_slice(&[IAC, WONT, OPT_ECHO]);
                }
                _ => out.reply.extend_from_slice(&[IAC, WONT, opt]),
            },
            DONT => match opt {
                OPT_SGA => {
                    self.we_will_sga = false;
                    out.reply.extend_from_slice(&[IAC, WONT, OPT_SGA]);
                }
                OPT_TTYPE => {
                    self.we_will_ttype = false;
                    out.reply.extend_from_slice(&[IAC, WONT, OPT_TTYPE]);
                }
                OPT_NAWS => {
                    self.we_will_naws = false;
                    out.reply.extend_from_slice(&[IAC, WONT, OPT_NAWS]);
                }
                _ => out.reply.extend_from_slice(&[IAC, WONT, opt]),
            },
            WILL => match opt {
                OPT_ECHO => {
                    if !self.we_do_echo {
                        self.we_do_echo = true;
                        self.local_echo = false;
                        out.reply.extend_from_slice(&[IAC, DO, OPT_ECHO]);
                    }
                }
                OPT_SGA => {
                    if !self.we_do_sga {
                        self.we_do_sga = true;
                        out.reply.extend_from_slice(&[IAC, DO, OPT_SGA]);
                    }
                }
                _ => out.reply.extend_from_slice(&[IAC, DONT, opt]),
            },
            WONT => match opt {
                OPT_ECHO => {
                    self.we_do_echo = false;
                    self.local_echo = true;
                    out.reply.extend_from_slice(&[IAC, DONT, OPT_ECHO]);
                }
                OPT_SGA => {
                    self.we_do_sga = false;
                    out.reply.extend_from_slice(&[IAC, DONT, OPT_SGA]);
                }
                _ => out.reply.extend_from_slice(&[IAC, DONT, opt]),
            },
            _ => {}
        }
    }

    fn handle_subneg(&mut self, out: &mut TelnetOutput) {
        if self.sb_opt == OPT_TTYPE && self.sb_buf.first().copied() == Some(TTYPE_SEND) {
            out.reply.push(IAC);
            out.reply.push(SB);
            out.reply.push(OPT_TTYPE);
            out.reply.push(TTYPE_IS);
            out.reply.extend_from_slice(self.term_type.as_bytes());
            out.reply.push(IAC);
            out.reply.push(SE);
        }
    }
}

pub fn naws_packet(cols: u16, rows: u16) -> Vec<u8> {
    let mut out = vec![IAC, SB, OPT_NAWS];
    push_naws_byte(&mut out, (cols >> 8) as u8);
    push_naws_byte(&mut out, (cols & 0xff) as u8);
    push_naws_byte(&mut out, (rows >> 8) as u8);
    push_naws_byte(&mut out, (rows & 0xff) as u8);
    out.push(IAC);
    out.push(SE);
    out
}

fn push_naws_byte(out: &mut Vec<u8>, b: u8) {
    out.push(b);
    if b == IAC {
        out.push(IAC);
    }
}

/// Commands the Telnet writer understands.
///
/// `Nop` is raw `IAC NOP` and must not be run through [`escape_payload`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TelnetCmd {
    Data(Vec<u8>),
    Nop,
}

/// Escape IAC bytes in outbound application data.
pub fn escape_payload(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for &b in data {
        out.push(b);
        if b == IAC {
            out.push(IAC);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_iac_and_keeps_payload() {
        let mut c = TelnetCodec::new("vt100", 80, 24);
        let out = c.feed(b"hello");
        assert_eq!(out.payload, b"hello");
        assert!(out.reply.is_empty());
    }

    #[test]
    fn doubled_iac_is_literal_255() {
        let mut c = TelnetCodec::new("vt100", 80, 24);
        let out = c.feed(&[b'A', IAC, IAC, b'B']);
        assert_eq!(out.payload, vec![b'A', 255, b'B']);
    }

    #[test]
    fn will_echo_do_echo_disables_local_echo() {
        let mut c = TelnetCodec::new("xterm", 80, 24);
        assert!(c.local_echo);
        let out = c.feed(&[IAC, WILL, OPT_ECHO]);
        assert_eq!(out.reply, vec![IAC, DO, OPT_ECHO]);
        assert!(!c.local_echo);
    }

    #[test]
    fn do_sga_will_sga() {
        let mut c = TelnetCodec::new("xterm", 80, 24);
        let out = c.feed(&[IAC, DO, OPT_SGA]);
        assert_eq!(out.reply, vec![IAC, WILL, OPT_SGA]);
    }

    #[test]
    fn unknown_do_is_refused() {
        let mut c = TelnetCodec::new("xterm", 80, 24);
        let out = c.feed(&[IAC, DO, 99]);
        assert_eq!(out.reply, vec![IAC, WONT, 99]);
    }

    #[test]
    fn naws_negotiation_and_resize() {
        let mut c = TelnetCodec::new("vt100", 80, 24);
        let out = c.feed(&[IAC, DO, OPT_NAWS]);
        assert!(out.reply.windows(3).any(|w| w == [IAC, WILL, OPT_NAWS]));
        let expected = naws_packet(80, 24);
        assert!(
            out.reply
                .windows(expected.len())
                .any(|w| w == expected.as_slice()),
            "expected NAWS subnegotiation in {:?}",
            out.reply
        );
        let resized = c.resize(132, 43);
        assert_eq!(resized, naws_packet(132, 43));
    }

    #[test]
    fn naws_escapes_iac_in_size() {
        // 255 columns must be doubled inside the subnegotiation.
        let pkt = naws_packet(255, 24);
        assert_eq!(pkt, vec![IAC, SB, OPT_NAWS, 0, IAC, IAC, 0, 24, IAC, SE]);
    }

    #[test]
    fn ttype_subnegotiation() {
        let mut c = TelnetCodec::new("vt100", 80, 24);
        let will = c.feed(&[IAC, DO, OPT_TTYPE]);
        assert_eq!(will.reply, vec![IAC, WILL, OPT_TTYPE]);
        let sb = c.feed(&[IAC, SB, OPT_TTYPE, TTYPE_SEND, IAC, SE]);
        let mut expect = vec![IAC, SB, OPT_TTYPE, TTYPE_IS];
        expect.extend_from_slice(b"vt100");
        expect.extend_from_slice(&[IAC, SE]);
        assert_eq!(sb.reply, expect);
    }

    #[test]
    fn split_iac_across_chunks() {
        let mut c = TelnetCodec::new("xterm", 80, 24);
        let a = c.feed(&[b'X', IAC]);
        assert_eq!(a.payload, b"X");
        let b = c.feed(&[WILL, OPT_ECHO, b'Y']);
        assert_eq!(b.payload, b"Y");
        assert_eq!(b.reply, vec![IAC, DO, OPT_ECHO]);
    }

    #[test]
    fn wont_echo_enables_local_echo() {
        let mut c = TelnetCodec::new("xterm", 80, 24);
        c.feed(&[IAC, WILL, OPT_ECHO]);
        let out = c.feed(&[IAC, WONT, OPT_ECHO]);
        assert_eq!(out.reply, vec![IAC, DONT, OPT_ECHO]);
        assert!(c.local_echo);
    }
}
