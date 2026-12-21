//! Extract ONT/AP Telnet credentials (port 23 and port 26) from fault-diagnosis output.

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TelnetCreds {
    pub l1_user: String,
    pub l1_pass: String,
    pub l2_user: String,
    pub l2_pass: String,
    pub p26_user: String,
    pub p26_pass: String,
    pub port23: Vec<String>,
    pub port26: Vec<String>,
}

impl TelnetCreds {
    pub fn port23_text(&self) -> String {
        self.port23.join("\r\n")
    }

    pub fn port26_text(&self) -> String {
        self.port26.join("\r\n")
    }

    pub fn is_empty(&self) -> bool {
        self.port23.is_empty() && self.port26.is_empty()
    }
}

/// Parse fault-diagnosis lines into port 23 (Level1/Level2) and port 26 credentials.
pub fn extract_telnet_creds(input: &str) -> TelnetCreds {
    let mut out = TelnetCreds::default();
    for raw_line in input.lines() {
        let line = raw_line.trim();
        let Some((raw_key, raw_val)) = line.split_once(':') else {
            continue;
        };
        let val = raw_val.trim();
        if val.is_empty() {
            continue;
        }
        let key = raw_key.trim().to_ascii_lowercase();
        let is_user = key.contains("username");
        let is_pass = key.contains("password");
        if !is_user && !is_pass {
            continue;
        }
        if key.contains("26 port") || key.contains("port 26") || key.contains("26port") {
            out.port26.push(val.to_string());
            if is_user && out.p26_user.is_empty() {
                out.p26_user = val.to_string();
            } else if is_pass && out.p26_pass.is_empty() {
                out.p26_pass = val.to_string();
            }
        } else if key.contains("level1") || key.contains("level 1") {
            out.port23.push(val.to_string());
            if is_user && out.l1_user.is_empty() {
                out.l1_user = val.to_string();
            } else if is_pass && out.l1_pass.is_empty() {
                out.l1_pass = val.to_string();
            }
        } else if key.contains("level2") || key.contains("level 2") {
            out.port23.push(val.to_string());
            if is_user && out.l2_user.is_empty() {
                out.l2_user = val.to_string();
            } else if is_pass && out.l2_pass.is_empty() {
                out.l2_pass = val.to_string();
            }
        } else if key.contains("telnet") {
            out.port23.push(val.to_string());
            if is_user && out.l1_user.is_empty() {
                out.l1_user = val.to_string();
            } else if is_pass && out.l1_pass.is_empty() {
                out.l1_pass = val.to_string();
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_port23_and_port26_with_timestamps_and_symbols() {
        let sample = "\
16:28:52 Telnet opened successfully.
16:28:53
Level1 username:         user1
Level1 password:         P%!2a:BCd
Level2 username:         enable
Level2 password:         P%!2a:BCd
26 port Level1 username: root
26 port Level1 password: 9X$7TestPW
";
        let parsed = extract_telnet_creds(sample);
        assert_eq!(parsed.l1_user, "user1");
        assert_eq!(parsed.l1_pass, "P%!2a:BCd");
        assert_eq!(parsed.l2_user, "enable");
        assert_eq!(parsed.l2_pass, "P%!2a:BCd");
        assert_eq!(parsed.p26_user, "root");
        assert_eq!(parsed.p26_pass, "9X$7TestPW");
        assert_eq!(parsed.port23, vec!["user1", "P%!2a:BCd", "enable", "P%!2a:BCd"]);
        assert_eq!(parsed.port26, vec!["root", "9X$7TestPW"]);
    }

    #[test]
    fn ignores_unrelated_text() {
        let parsed = extract_telnet_creds("16:28:52 Telnet opened successfully.\nhello: world\n");
        assert!(parsed.is_empty());
    }
}