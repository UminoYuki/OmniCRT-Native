use crate::data::SessionConfig;
use russh::client::{self, AuthResult, Handle};
use russh::keys::{
    decode_secret_key, load_secret_key, PrivateKeyWithHashAlg, PublicKeyOrCertificate,
};
use russh::{cipher, kex, mac, ChannelMsg, Disconnect, Preferred};
use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

struct ClientHandler {
    endpoint: String,
    pins: std::path::PathBuf,
}

fn verify_pin(
    path: &Path,
    endpoint: &str,
    fingerprint: &str,
    confirm: impl FnOnce() -> bool,
) -> std::io::Result<bool> {
    use std::{collections::BTreeMap, fs, io};
    let load = || -> io::Result<BTreeMap<String, String>> {
        match fs::read(path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(e),
        }
    };
    let check = |old: &String| {
        if old == fingerprint {
            Ok(true)
        } else {
            #[cfg(all(windows, not(test)))]
            {
                use windows_sys::Win32::UI::WindowsAndMessaging::*;
                let msg_s = if crate::i18n::is_zh() {
                    format!("SSH 服务器公钥已改变，已拒绝连接。\n{endpoint}\n\n原指纹\n{old}\n\n新指纹\n{fingerprint}\n\n请联系管理员核实。")
                } else {
                    format!("SSH host key has changed; connection refused.\n{endpoint}\n\nPrevious fingerprint\n{old}\n\nNew fingerprint\n{fingerprint}\n\nPlease verify with your administrator.")
                };
                let msg: Vec<u16> = msg_s.encode_utf16().chain([0]).collect();
                unsafe {
                    MessageBoxW(
                        std::ptr::null_mut(),
                        msg.as_ptr(),
                        windows_sys::w!("OmniCRT · SSH"),
                        MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
                    );
                }
            }
            Err(io::Error::other(format!("SSH host key changed for {endpoint}. Saved {old}, received {fingerprint}. Connection refused.")))
        }
    };
    if let Some(old) = load()?.get(endpoint) {
        return check(old);
    }
    if !confirm() {
        return Ok(false);
    }
    // Another tab may have saved a key while this dialog was open.
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let guard = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("lock"))?;
    guard.lock()?;
    let mut pins = load()?;
    if let Some(old) = pins.get(endpoint) {
        drop(guard);
        return check(old);
    }
    pins.insert(endpoint.into(), fingerprint.into());
    let temp = dir.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let result =
        fs::write(&temp, serde_json::to_vec_pretty(&pins)?).and_then(|_| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result.map(|_| true)
}

#[cfg(windows)]
fn confirm_key(endpoint: &str, fingerprint: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let text_s = if crate::i18n::is_zh() {
        format!("首次连接 {endpoint}\n\n服务器公钥指纹\n{fingerprint}\n\n请通过可信渠道核对指纹。确认一致并保存吗？")
    } else {
        format!("First connection to {endpoint}\n\nServer host key fingerprint\n{fingerprint}\n\nVerify this fingerprint via a trusted channel. Trust and save it?")
    };
    let text: Vec<u16> = text_s.encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            windows_sys::w!("OmniCRT · SSH"),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND,
        ) == IDYES
    }
}

#[cfg(not(windows))]
fn confirm_key(_: &str, _: &str) -> bool {
    false
}

impl client::Handler for ClientHandler {
    type Error = russh::Error;
    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let fp = key
            .public_key()
            .fingerprint(russh::keys::HashAlg::Sha256)
            .to_string();
        let endpoint = self.endpoint.clone();
        let pins = self.pins.clone();
        Ok(tokio::task::spawn_blocking(move || {
            verify_pin(&pins, &endpoint, &fp, || confirm_key(&endpoint, &fp))
        })
        .await
        .map_err(std::io::Error::other)??)
    }
}

#[test]
fn pin_requires_consent_and_rejects_changes() {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let path = dir.join("pins.json");
    assert!(!verify_pin(&path, "a", "1", || false).unwrap());
    assert!(verify_pin(&path, "a", "1", || true).unwrap());
    assert!(verify_pin(&path, "a", "1", || panic!()).unwrap());
    assert!(verify_pin(&path, "a", "2", || panic!()).is_err());
    assert!(verify_pin(&path, "b", "2", || true).unwrap());
    assert!(verify_pin(&path, "a", "1", || false).unwrap());
    std::fs::write(&path, b"broken").unwrap();
    assert!(verify_pin(&path, "a", "1", || true).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

fn legacy_preferred() -> Preferred {
    Preferred {
        kex: Cow::Owned(vec![
            kex::CURVE25519,
            kex::CURVE25519_PRE_RFC_8731,
            kex::ECDH_SHA2_NISTP256,
            kex::ECDH_SHA2_NISTP384,
            kex::ECDH_SHA2_NISTP521,
            kex::DH_G16_SHA512,
            kex::DH_G14_SHA256,
            kex::DH_GEX_SHA256,
            kex::DH_G14_SHA1,
            kex::DH_GEX_SHA1,
            kex::DH_G1_SHA1,
            kex::EXTENSION_SUPPORT_AS_CLIENT,
            kex::EXTENSION_OPENSSH_STRICT_KEX_AS_CLIENT,
        ]),
        cipher: Cow::Owned(vec![
            cipher::CHACHA20_POLY1305,
            cipher::AES_256_GCM,
            cipher::AES_128_GCM,
            cipher::AES_256_CTR,
            cipher::AES_192_CTR,
            cipher::AES_128_CTR,
            cipher::AES_256_CBC,
            cipher::AES_192_CBC,
            cipher::AES_128_CBC,
            cipher::TRIPLE_DES_CBC,
        ]),
        mac: Cow::Owned(vec![
            mac::HMAC_SHA256_ETM,
            mac::HMAC_SHA512_ETM,
            mac::HMAC_SHA256,
            mac::HMAC_SHA512,
            mac::HMAC_SHA1_ETM,
            mac::HMAC_SHA1,
        ]),
        ..Preferred::DEFAULT
    }
}

pub enum SshEvent {
    Data(Vec<u8>),
    Closed,
    Error(String),
}

pub struct SshSession {
    handle: Handle<ClientHandler>,
    channel: russh::Channel<client::Msg>,
}

impl SshSession {
    pub async fn connect(cfg: &SessionConfig, cols: u16, rows: u16) -> Result<Self, String> {
        let dir = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name("data");
        Self::connect_in(cfg, cols, rows, &dir).await
    }

    pub async fn connect_in(
        cfg: &SessionConfig,
        cols: u16,
        rows: u16,
        data_dir: &Path,
    ) -> Result<Self, String> {
        let keepalive = if cfg.keep_alive_interval == 0 {
            None
        } else {
            Some(Duration::from_secs(cfg.keep_alive_interval as u64))
        };
        let config = client::Config {
            inactivity_timeout: None,
            keepalive_interval: keepalive,
            keepalive_max: 3,
            preferred: legacy_preferred(),
            nodelay: true,
            ..Default::default()
        };
        let addr = (cfg.host.as_str(), cfg.effective_port());
        let mut handle = client::connect(
            Arc::new(config),
            addr,
            ClientHandler {
                endpoint: format!("[{}]:{}", cfg.host.to_ascii_lowercase(), addr.1),
                pins: data_dir.join("ssh_host_keys.json"),
            },
        )
        .await
        .map_err(|e| format!("SSH connect failed: {e}"))?;

        let user = if cfg.username.is_empty() {
            "admin"
        } else {
            cfg.username.as_str()
        };

        let auth = if cfg.auth_type.eq_ignore_ascii_case("key") {
            authenticate_key(&mut handle, user, cfg).await?
        } else {
            handle
                .authenticate_password(user, cfg.password.clone())
                .await
                .map_err(|e| format!("SSH password auth failed: {e}"))?
        };

        if !matches!(auth, AuthResult::Success) {
            // Some gear only offers keyboard-interactive.
            if cfg.auth_type.eq_ignore_ascii_case("password") {
                let ki = keyboard_interactive(&mut handle, user, &cfg.password).await;
                if !ki {
                    return Err("SSH authentication failed".into());
                }
            } else {
                return Err("SSH authentication failed".into());
            }
        }

        let channel = handle
            .channel_open_session()
            .await
            .map_err(|e| format!("SSH channel open failed: {e}"))?;
        let term = if cfg.terminal_type.is_empty() {
            "xterm"
        } else {
            cfg.terminal_type.as_str()
        };
        channel
            .request_pty(true, term, cols as u32, rows as u32, 0, 0, &[])
            .await
            .map_err(|e| format!("PTY request failed: {e}"))?;
        channel
            .request_shell(true)
            .await
            .map_err(|e| format!("shell request failed: {e}"))?;

        Ok(Self { handle, channel })
    }

    pub async fn send(&self, data: &[u8]) -> Result<(), String> {
        self.channel
            .data_bytes(data.to_vec())
            .await
            .map_err(|e| format!("SSH write failed: {e}"))
    }

    /// OpenSSH global keepalive. This does not write to the PTY.
    pub async fn keepalive(&self) -> Result<(), String> {
        self.handle
            .send_keepalive(false)
            .await
            .map_err(|e| format!("SSH keepalive failed: {e}"))
    }

    pub async fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
        self.channel
            .window_change(cols as u32, rows as u32, 0, 0)
            .await
            .map_err(|e| format!("SSH resize failed: {e}"))
    }

    pub async fn recv(&mut self) -> SshEvent {
        match self.channel.wait().await {
            Some(ChannelMsg::Data { data }) => SshEvent::Data(data.to_vec()),
            Some(ChannelMsg::ExtendedData { data, .. }) => SshEvent::Data(data.to_vec()),
            Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) | None => SshEvent::Closed,
            Some(_) => SshEvent::Data(Vec::new()),
        }
    }

    pub async fn close(self) {
        let _ = self.channel.close().await;
        let _ = self
            .handle
            .disconnect(Disconnect::ByApplication, "", "English")
            .await;
    }
}

async fn authenticate_key(
    handle: &mut Handle<ClientHandler>,
    user: &str,
    cfg: &SessionConfig,
) -> Result<AuthResult, String> {
    let pass = if cfg.passphrase.is_empty() {
        None
    } else {
        Some(cfg.passphrase.as_str())
    };
    let key = if cfg.private_key.contains("-----BEGIN") {
        decode_secret_key(&cfg.private_key, pass)
            .map_err(|e| format!("invalid private key: {e}"))?
    } else if Path::new(&cfg.private_key).exists() {
        load_secret_key(&cfg.private_key, pass).map_err(|e| format!("cannot load key: {e}"))?
    } else if !cfg.private_key.trim().is_empty() {
        decode_secret_key(&cfg.private_key, pass)
            .or_else(|_| load_secret_key(&cfg.private_key, pass))
            .map_err(|e| format!("cannot load key: {e}"))?
    } else {
        return Err("private key path is empty".into());
    };

    let hash = handle
        .best_supported_rsa_hash()
        .await
        .map_err(|e| format!("RSA hash probe failed: {e}"))?
        .flatten();
    handle
        .authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
        .await
        .map_err(|e| format!("SSH public-key auth failed: {e}"))
}

async fn keyboard_interactive(
    handle: &mut Handle<ClientHandler>,
    user: &str,
    password: &str,
) -> bool {
    use russh::client::KeyboardInteractiveAuthResponse;
    let mut resp = match handle
        .authenticate_keyboard_interactive_start(user, None::<String>)
        .await
    {
        Ok(r) => r,
        Err(_) => return false,
    };
    loop {
        match resp {
            KeyboardInteractiveAuthResponse::Success => return true,
            KeyboardInteractiveAuthResponse::Failure { .. } => return false,
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => {
                let answers = prompts.iter().map(|_| password.to_string()).collect();
                resp = match handle
                    .authenticate_keyboard_interactive_respond(answers)
                    .await
                {
                    Ok(r) => r,
                    Err(_) => return false,
                };
            }
        }
    }
}

/// Drive an SSH session until the command channel closes.
pub async fn run_ssh_loop(
    mut session: SshSession,
    mut input_rx: mpsc::UnboundedReceiver<Vec<u8>>,
    mut resize_rx: mpsc::UnboundedReceiver<(u16, u16)>,
    mut keepalive_rx: mpsc::UnboundedReceiver<()>,
    output_tx: mpsc::UnboundedSender<SshEvent>,
) {
    loop {
        tokio::select! {
            ev = session.recv() => {
                match ev {
                    SshEvent::Data(d) if d.is_empty() => {}
                    other => {
                        let closed = matches!(other, SshEvent::Closed | SshEvent::Error(_));
                        let _ = output_tx.send(other);
                        if closed { break; }
                    }
                }
            }
            cmd = input_rx.recv() => {
                match cmd {
                    Some(data) => {
                        if let Err(e) = session.send(&data).await {
                            let _ = output_tx.send(SshEvent::Error(e));
                            break;
                        }
                    }
                    None => break,
                }
            }
            sz = resize_rx.recv() => {
                if let Some((c, r)) = sz {
                    let _ = session.resize(c, r).await;
                }
            }
            ka = keepalive_rx.recv() => {
                match ka {
                    Some(()) => {
                        if let Err(e) = session.keepalive().await {
                            let _ = output_tx.send(SshEvent::Error(e));
                            break;
                        }
                    }
                    None => {}
                }
            }
        }
    }
    session.close().await;
}
