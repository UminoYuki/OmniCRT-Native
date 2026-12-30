use crate::anti_idle::{anti_idle_send, telnet_anti_idle_frame, AntiIdleSend};
use crate::data::SessionConfig;
use crate::encoding::StreamDecoder;
use crate::logger::{LogMode, SessionLogger};
use crate::script::{run_script, CancelFlag, ScriptHost};
use crate::serial::{self, SerialHandle};
use crate::ssh::{self, SshEvent, SshSession};
use crate::telnet::TelnetCmd;
use crate::telnet::{self, TelnetCodec};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnStatus {
    Disconnected,
    Connecting,
    Connected,
    Error,
}

#[derive(Debug, Clone)]
pub enum BackendCmd {
    Connect {
        id: u64,
        cfg: SessionConfig,
        cols: u16,
        rows: u16,
        data_dir: PathBuf,
    },
    Disconnect {
        id: u64,
    },
    Input {
        id: u64,
        data: Vec<u8>,
    },
    Resize {
        id: u64,
        cols: u16,
        rows: u16,
    },
    SetLogging {
        id: u64,
        enabled: bool,
        data_dir: PathBuf,
        /// Exact file to append. Empty keeps the automatic `<data>/logs` name.
        path: PathBuf,
        mode: String,
        timestamps: bool,
    },
    RunScript {
        id: u64,
        source: String,
    },
    StopScript {
        id: u64,
    },
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum BackendEvt {
    Status {
        id: u64,
        status: ConnStatus,
        message: String,
    },
    /// Decoded UTF-8 text ready for the VT parser, plus the raw payload.
    Data {
        id: u64,
        raw: Vec<u8>,
        text: String,
    },
    ScriptLog {
        id: u64,
        line: String,
    },
    ScriptDone {
        id: u64,
        ok: bool,
        message: String,
    },
    LogPath {
        id: u64,
        path: String,
        enabled: bool,
    },
    /// Actual TCP endpoints of a newly connected Telnet session.
    /// Always emitted before any `BackendEvt::Data` for the same connection.
    TelnetPeer {
        id: u64,
        local: std::net::SocketAddr,
        peer: std::net::SocketAddr,
    },
}

enum SessionIo {
    Ssh {
        input: mpsc::UnboundedSender<Vec<u8>>,
        resize: mpsc::UnboundedSender<(u16, u16)>,
        keepalive: mpsc::UnboundedSender<()>,
    },
    Telnet {
        input: mpsc::UnboundedSender<TelnetCmd>,
        resize: mpsc::UnboundedSender<(u16, u16)>,
    },
    Serial {
        input: crossbeam_channel::Sender<Vec<u8>>,
        handle: SerialHandle,
    },
}

struct LiveSession {
    cfg: SessionConfig,
    io: SessionIo,
    decoder: StreamDecoder,
    logger: Option<SessionLogger>,
    output_acc: Arc<Mutex<OutputWindow>>,
    cancel: CancelFlag,
    last_io: Instant,
    cols: u16,
    rows: u16,
}

pub struct Backend {
    cmd_tx: crossbeam_channel::Sender<BackendCmd>,
    evt_rx: crossbeam_channel::Receiver<BackendEvt>,
}

struct NetIo {
    handle: tokio::runtime::Handle,
    stop: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

static NET_IO: OnceLock<NetIo> = OnceLock::new();

/// One current-thread runtime, created on the first SSH or Telnet connect.
fn ensure_net_io() -> &'static tokio::runtime::Handle {
    &NET_IO
        .get_or_init(|| {
            let (handle_tx, handle_rx) = std::sync::mpsc::sync_channel(1);
            let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
            thread::Builder::new()
                .name("net-io".into())
                .stack_size(512 * 1024)
                .spawn(move || {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .expect("tokio runtime");
                    let _ = handle_tx.send(rt.handle().clone());
                    rt.block_on(async move {
                        let _ = stop_rx.await;
                    });
                })
                .expect("net-io thread");
            NetIo {
                handle: handle_rx.recv().expect("net-io handle"),
                stop: Mutex::new(Some(stop_tx)),
            }
        })
        .handle
}

fn stop_net_io() {
    if let Some(rt) = NET_IO.get() {
        if let Some(tx) = rt.stop.lock().take() {
            let _ = tx.send(());
        }
    }
}

pub fn net_io_started() -> bool {
    NET_IO.get().is_some()
}

impl Backend {
    pub fn spawn() -> Self {
        let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded();
        let (evt_tx, evt_rx) = crossbeam_channel::unbounded();
        thread::Builder::new()
            .name("omnicrt-backend".into())
            .spawn(move || backend_main(cmd_rx, evt_tx))
            .expect("backend thread");
        Self { cmd_tx, evt_rx }
    }

    pub fn send(&self, cmd: BackendCmd) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn sender(&self) -> crossbeam_channel::Sender<BackendCmd> {
        self.cmd_tx.clone()
    }

    pub fn try_recv(&self) -> Option<BackendEvt> {
        self.evt_rx.try_recv().ok()
    }
}

fn backend_main(
    cmd_rx: crossbeam_channel::Receiver<BackendCmd>,
    evt_tx: crossbeam_channel::Sender<BackendEvt>,
) {
    let mut sessions: HashMap<u64, LiveSession> = HashMap::new();
    let (internal_tx, internal_rx) = crossbeam_channel::unbounded::<InternalEvt>();
    let mut last_tick = Instant::now();

    loop {
        let idle = Duration::from_millis(500).saturating_sub(last_tick.elapsed());
        crossbeam_channel::select! {
            recv(cmd_rx) -> cmd => {
                match cmd {
                    Ok(BackendCmd::Shutdown) | Err(_) => {
                        shutdown_all(&mut sessions, &evt_tx);
                        stop_net_io();
                        break;
                    }
                    Ok(cmd) => handle_cmd(cmd, &mut sessions, &evt_tx, &internal_tx),
                }
            }
            recv(internal_rx) -> ev => {
                if let Ok(ev) = ev {
                    handle_internal(ev, &mut sessions, &evt_tx);
                }
            }
            default(idle) => {
                tick_anti_idle(&mut sessions);
                last_tick = Instant::now();
            }
        }
        if last_tick.elapsed() >= Duration::from_millis(500) {
            tick_anti_idle(&mut sessions);
            last_tick = Instant::now();
        }
    }
}

fn shutdown_all(
    sessions: &mut HashMap<u64, LiveSession>,
    evt_tx: &crossbeam_channel::Sender<BackendEvt>,
) {
    let ids: Vec<u64> = sessions.keys().copied().collect();
    for id in ids {
        disconnect(id, sessions, evt_tx);
    }
    sessions.shrink_to_fit();
}

enum InternalEvt {
    Bytes {
        id: u64,
        data: Vec<u8>,
    },
    Closed {
        id: u64,
        message: String,
    },
    Error {
        id: u64,
        message: String,
    },
    Ready {
        id: u64,
        cfg: SessionConfig,
        io: SessionIo,
        telnet_peer: Option<(std::net::SocketAddr, std::net::SocketAddr)>,
        cols: u16,
        rows: u16,
        data_dir: PathBuf,
    },
    Failed {
        id: u64,
        message: String,
    },
}

type InternalTx = crossbeam_channel::Sender<InternalEvt>;

fn handle_cmd(
    cmd: BackendCmd,
    sessions: &mut HashMap<u64, LiveSession>,
    evt_tx: &crossbeam_channel::Sender<BackendEvt>,
    internal_tx: &InternalTx,
) {
    match cmd {
        BackendCmd::Connect {
            id,
            cfg,
            cols,
            rows,
            data_dir,
        } => {
            if sessions.contains_key(&id) {
                disconnect(id, sessions, evt_tx);
            }
            let _ = evt_tx.send(BackendEvt::Status {
                id,
                status: ConnStatus::Connecting,
                message: format!("Connecting {}…", cfg.display_target()),
            });
            if cfg.protocol.eq_ignore_ascii_case("serial") {
                match start_serial(id, cfg.clone(), internal_tx.clone()) {
                    Ok(io) => attach_session(id, cfg, io, None, cols, rows, &data_dir, sessions, evt_tx),
                    Err(message) => {
                        let _ = evt_tx.send(BackendEvt::Status {
                            id,
                            status: ConnStatus::Error,
                            message,
                        });
                    }
                }
            } else {
                let tx = internal_tx.clone();
                let cfg_task = cfg.clone();
                let data_dir_task = data_dir.clone();
                ensure_net_io().spawn(async move {
                    match start_session(
                        id,
                        cfg_task.clone(),
                        cols,
                        rows,
                        tx.clone(),
                        &data_dir_task,
                    )
                    .await
                    {
                        Ok((io, telnet_peer)) => {
                            let _ = tx.send(InternalEvt::Ready {
                                id,
                                cfg: cfg_task,
                                io,
                                telnet_peer,
                                cols,
                                rows,
                                data_dir: data_dir_task,
                            });
                        }
                        Err(message) => {
                            let _ = tx.send(InternalEvt::Failed { id, message });
                        }
                    }
                });
            }
        }
        BackendCmd::Disconnect { id } => disconnect(id, sessions, evt_tx),
        BackendCmd::Input { id, data } => {
            if let Some(s) = sessions.get_mut(&id) {
                s.last_io = Instant::now();
                send_bytes(s, &data);
            }
        }
        BackendCmd::Resize { id, cols, rows } => {
            if let Some(s) = sessions.get_mut(&id) {
                s.cols = cols;
                s.rows = rows;
                match &s.io {
                    SessionIo::Ssh { resize, .. } | SessionIo::Telnet { resize, .. } => {
                        let _ = resize.send((cols, rows));
                    }
                    SessionIo::Serial { .. } => {}
                }
            }
        }
        BackendCmd::SetLogging {
            id,
            enabled,
            data_dir,
            path,
            mode,
            timestamps,
        } => {
            if let Some(s) = sessions.get_mut(&id) {
                if enabled {
                    if !mode.is_empty() {
                        s.cfg.log_mode = mode.clone();
                    }
                    s.cfg.log_timestamp_enabled = timestamps;
                    if let Some(mut old) = s.logger.take() {
                        let _ = old.stop();
                    }
                    let opened = if path.as_os_str().is_empty() {
                        SessionLogger::start(
                            &data_dir,
                            &s.cfg.log_directory,
                            &s.cfg.name,
                            LogMode::parse(&s.cfg.log_mode),
                            timestamps,
                        )
                    } else {
                        SessionLogger::open_at(&path, LogMode::parse(&mode), timestamps)
                    };
                    match opened {
                        Ok(logger) => {
                            let logged = logger.path().display().to_string();
                            s.logger = Some(logger);
                            let _ = evt_tx.send(BackendEvt::LogPath {
                                id,
                                path: logged,
                                enabled: true,
                            });
                        }
                        Err(_) => {
                            let _ = evt_tx.send(BackendEvt::LogPath {
                                id,
                                path: String::new(),
                                enabled: false,
                            });
                        }
                    }
                } else if let Some(mut log) = s.logger.take() {
                    let logged = log.path().display().to_string();
                    let _ = log.stop();
                    let _ = evt_tx.send(BackendEvt::LogPath {
                        id,
                        path: logged,
                        enabled: false,
                    });
                }
            }
        }
        BackendCmd::RunScript { id, source } => {
            if let Some(s) = sessions.get(&id) {
                s.cancel.reset();
                let cancel = s.cancel.clone();
                let acc = s.output_acc.clone();
                let input = clone_input(&s.io);
                let evt = evt_tx.clone();
                thread::spawn(move || {
                    let mut host = LiveScriptHost {
                        id,
                        input,
                        acc,
                        cancel,
                        evt: evt.clone(),
                    };
                    let result = run_script(&source, &mut host);
                    let (ok, message) = match result {
                        Ok(()) => (true, "Script finished".into()),
                        Err(e) => (false, e.to_string()),
                    };
                    let _ = evt.send(BackendEvt::ScriptDone { id, ok, message });
                });
            }
        }
        BackendCmd::StopScript { id } => {
            if let Some(s) = sessions.get(&id) {
                s.cancel.cancel();
            }
        }
        BackendCmd::Shutdown => {}
    }
}

fn clone_input(io: &SessionIo) -> InputSink {
    match io {
        SessionIo::Ssh { input, .. } => InputSink::Async(input.clone()),
        SessionIo::Telnet { input, .. } => InputSink::Telnet(input.clone()),
        SessionIo::Serial { input, .. } => InputSink::Serial(input.clone()),
    }
}

enum InputSink {
    Async(mpsc::UnboundedSender<Vec<u8>>),
    Telnet(mpsc::UnboundedSender<TelnetCmd>),
    Serial(crossbeam_channel::Sender<Vec<u8>>),
}

struct LiveScriptHost {
    id: u64,
    input: InputSink,
    acc: Arc<Mutex<OutputWindow>>,
    cancel: CancelFlag,
    evt: crossbeam_channel::Sender<BackendEvt>,
}

impl ScriptHost for LiveScriptHost {
    fn send(&mut self, data: &[u8]) -> Result<(), String> {
        match &self.input {
            InputSink::Async(tx) => tx.send(data.to_vec()).map_err(|e| e.to_string()),
            InputSink::Telnet(tx) => tx
                .send(TelnetCmd::Data(telnet::escape_payload(data)))
                .map_err(|e| e.to_string()),
            InputSink::Serial(tx) => tx.send(data.to_vec()).map_err(|e| e.to_string()),
        }
    }
    fn output(&self) -> String {
        self.acc.lock().text.clone()
    }
    fn output_window(&self) -> (u64, String) {
        let acc = self.acc.lock();
        (acc.base, acc.text.clone())
    }
    fn cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }
    fn log(&mut self, msg: &str) {
        let _ = self.evt.send(BackendEvt::ScriptLog {
            id: self.id,
            line: msg.to_string(),
        });
    }
}

fn handle_internal(
    ev: InternalEvt,
    sessions: &mut HashMap<u64, LiveSession>,
    evt_tx: &crossbeam_channel::Sender<BackendEvt>,
) {
    match ev {
        InternalEvt::Bytes { id, data } => {
            if let Some(s) = sessions.get_mut(&id) {
                s.last_io = Instant::now();
                let text = s.decoder.decode(&data, false);
                if let Some(log) = s.logger.as_mut() {
                    let _ = log.write_chunk(&data, &text);
                }
                {
                    let mut acc = s.output_acc.lock();
                    append_output(&mut acc, &text);
                }
                let _ = evt_tx.send(BackendEvt::Data {
                    id,
                    raw: data,
                    text,
                });
            }
        }
        InternalEvt::Closed { id, message } => {
            release_session(sessions.remove(&id));
            sessions.shrink_to_fit();
            let _ = evt_tx.send(BackendEvt::Status {
                id,
                status: ConnStatus::Disconnected,
                message,
            });
        }
        InternalEvt::Error { id, message } => {
            release_session(sessions.remove(&id));
            sessions.shrink_to_fit();
            let _ = evt_tx.send(BackendEvt::Status {
                id,
                status: ConnStatus::Error,
                message,
            });
        }
        InternalEvt::Failed { id, message } => {
            let _ = evt_tx.send(BackendEvt::Status {
                id,
                status: ConnStatus::Error,
                message,
            });
        }
        InternalEvt::Ready {
            id,
            cfg,
            io,
            telnet_peer,
            cols,
            rows,
            data_dir,
        } => {
            attach_session(id, cfg, io, telnet_peer, cols, rows, &data_dir, sessions, evt_tx);
        }
    }
}

fn attach_session(
    id: u64,
    cfg: SessionConfig,
    io: SessionIo,
    telnet_peer: Option<(std::net::SocketAddr, std::net::SocketAddr)>,
    cols: u16,
    rows: u16,
    data_dir: &std::path::Path,
    sessions: &mut HashMap<u64, LiveSession>,
    evt_tx: &crossbeam_channel::Sender<BackendEvt>,
) {
    let mut live = LiveSession {
        decoder: StreamDecoder::new(&cfg.encoding),
        logger: None,
        output_acc: Arc::new(Mutex::new(OutputWindow::default())),
        cancel: CancelFlag::new(),
        last_io: Instant::now(),
        cols,
        rows,
        cfg: cfg.clone(),
        io,
    };
    if cfg.auto_log {
        live.logger = SessionLogger::start(
            data_dir,
            &cfg.log_directory,
            &cfg.name,
            LogMode::parse(&cfg.log_mode),
            cfg.log_timestamp_enabled,
        )
        .ok();
        if let Some(logger) = &live.logger {
            let _ = evt_tx.send(BackendEvt::LogPath {
                id,
                path: logger.path().display().to_string(),
                enabled: true,
            });
        }
    }
    sessions.insert(id, live);
    let _ = evt_tx.send(BackendEvt::Status {
        id,
        status: ConnStatus::Connected,
        message: "Connected".into(),
    });
    if let Some((local, peer)) = telnet_peer {
        let _ = evt_tx.send(BackendEvt::TelnetPeer { id, local, peer });
    }
}

fn release_session(session: Option<LiveSession>) {
    let Some(mut session) = session else {
        return;
    };
    session.cancel.cancel();
    if let SessionIo::Serial { handle, .. } = &session.io {
        handle.stop.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    if let Some(mut log) = session.logger.take() {
        let _ = log.stop();
    }
    if let Some(mut acc) = session.output_acc.try_lock() {
        *acc = OutputWindow::default();
    }
    drop(session);
}

fn disconnect(
    id: u64,
    sessions: &mut HashMap<u64, LiveSession>,
    evt_tx: &crossbeam_channel::Sender<BackendEvt>,
) {
    if sessions.contains_key(&id) {
        release_session(sessions.remove(&id));
        sessions.shrink_to_fit();
        let _ = evt_tx.send(BackendEvt::Status {
            id,
            status: ConnStatus::Disconnected,
            message: "Disconnected".into(),
        });
    }
}

fn send_bytes(s: &LiveSession, data: &[u8]) {
    match &s.io {
        SessionIo::Ssh { input, .. } => {
            let _ = input.send(data.to_vec());
        }
        SessionIo::Telnet { input, .. } => {
            let _ = input.send(TelnetCmd::Data(telnet::escape_payload(data)));
        }
        SessionIo::Serial { input, .. } => {
            let _ = input.send(data.to_vec());
        }
    }
}

fn tick_anti_idle(sessions: &mut HashMap<u64, LiveSession>) {
    let now = Instant::now();
    for s in sessions.values_mut() {
        if !s.cfg.anti_idle_enabled {
            continue;
        }
        let interval = Duration::from_secs(s.cfg.anti_idle_interval.max(1) as u64);
        if now.duration_since(s.last_io) >= interval {
            if let Some(action) = anti_idle_send(true, &s.cfg.anti_idle_string) {
                send_anti_idle(s, &action);
            }
            s.last_io = now;
        }
    }
}

async fn start_session(
    id: u64,
    cfg: SessionConfig,
    cols: u16,
    rows: u16,
    internal_tx: InternalTx,
    data_dir: &std::path::Path,
) -> Result<(SessionIo, Option<(std::net::SocketAddr, std::net::SocketAddr)>), String> {
    match cfg.protocol.as_str() {
        "telnet" => start_telnet(id, cfg, cols, rows, internal_tx).await,
        "serial" => start_serial(id, cfg, internal_tx).map(|io| (io, None)),
        _ => start_ssh(id, cfg, cols, rows, internal_tx, data_dir)
            .await
            .map(|io| (io, None)),
    }
}

async fn start_ssh(
    id: u64,
    cfg: SessionConfig,
    cols: u16,
    rows: u16,
    internal_tx: InternalTx,
    data_dir: &std::path::Path,
) -> Result<SessionIo, String> {
    let session = SshSession::connect_in(&cfg, cols, rows, data_dir).await?;
    let (in_tx, in_rx) = mpsc::unbounded_channel();
    let (rs_tx, rs_rx) = mpsc::unbounded_channel();
    let (ka_tx, ka_rx) = mpsc::unbounded_channel();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel();
    tokio::spawn(ssh::run_ssh_loop(session, in_rx, rs_rx, ka_rx, out_tx));
    tokio::spawn(async move {
        while let Some(ev) = out_rx.recv().await {
            match ev {
                SshEvent::Data(d) => {
                    let _ = internal_tx.send(InternalEvt::Bytes { id, data: d });
                }
                SshEvent::Closed => {
                    let _ = internal_tx.send(InternalEvt::Closed {
                        id,
                        message: "SSH session closed".into(),
                    });
                    break;
                }
                SshEvent::Error(e) => {
                    let _ = internal_tx.send(InternalEvt::Error { id, message: e });
                    break;
                }
            }
        }
    });
    Ok(SessionIo::Ssh {
        input: in_tx,
        resize: rs_tx,
        keepalive: ka_tx,
    })
}

fn send_anti_idle(s: &LiveSession, action: &AntiIdleSend) {
    match action {
        AntiIdleSend::ProtocolNop => match &s.io {
            SessionIo::Ssh { keepalive, .. } => {
                let _ = keepalive.send(());
            }
            SessionIo::Telnet { input, .. } => {
                let _ = input.send(TelnetCmd::Nop);
            }
            SessionIo::Serial { .. } => {}
        },
        AntiIdleSend::Payload(data) => {
            if !data.is_empty() {
                send_bytes(s, data);
            }
        }
    }
}

async fn start_telnet(
    id: u64,
    cfg: SessionConfig,
    cols: u16,
    rows: u16,
    internal_tx: InternalTx,
) -> Result<(SessionIo, Option<(std::net::SocketAddr, std::net::SocketAddr)>), String> {
    let addr = format!("{}:{}", cfg.host, cfg.effective_port());
    let stream = TcpStream::connect(&addr)
        .await
        .map_err(|e| format!("Telnet connect failed: {e}"))?;
    let _ = stream.set_nodelay(true);
    let telnet_peer = match (stream.local_addr(), stream.peer_addr()) {
        (Ok(local), Ok(peer)) => Some((local, peer)),
        _ => None,
    };
    let (mut reader, mut writer) = stream.into_split();
    let (in_tx, mut in_rx) = mpsc::unbounded_channel::<TelnetCmd>();
    let (rs_tx, mut rs_rx) = mpsc::unbounded_channel::<(u16, u16)>();

    let mut codec = TelnetCodec::new(
        if cfg.terminal_type.is_empty() {
            "vt100".into()
        } else {
            cfg.terminal_type.clone()
        },
        cols,
        rows,
    );
    let hello = codec.initial_handshake();
    writer
        .write_all(&hello)
        .await
        .map_err(|e| format!("Telnet handshake failed: {e}"))?;

    tokio::spawn(async move {
        let mut buf = vec![0u8; 4096];
        loop {
            tokio::select! {
                n = reader.read(&mut buf) => {
                    match n {
                        Ok(0) => {
                            let _ = internal_tx.send(InternalEvt::Closed { id, message: "Telnet closed".into() });
                            break;
                        }
                        Ok(n) => {
                            let out = codec.feed(&buf[..n]);
                            if !out.reply.is_empty() {
                                let _ = writer.write_all(&out.reply).await;
                            }
                            if !out.payload.is_empty() {
                                let _ = internal_tx.send(InternalEvt::Bytes { id, data: out.payload });
                            }
                        }
                        Err(e) => {
                            let _ = internal_tx.send(InternalEvt::Error { id, message: format!("Telnet read: {e}") });
                            break;
                        }
                    }
                }
                cmd = in_rx.recv() => {
                    match cmd {
                        Some(TelnetCmd::Data(data)) => {
                            if writer.write_all(&data).await.is_err() { break; }
                        }
                        Some(TelnetCmd::Nop) => {
                            let frame = telnet_anti_idle_frame(&AntiIdleSend::ProtocolNop);
                            if writer.write_all(&frame).await.is_err() { break; }
                        }
                        None => break,
                    }
                }
                sz = rs_rx.recv() => {
                    if let Some((c, r)) = sz {
                        let pkt = codec.resize(c, r);
                        if !pkt.is_empty() {
                            let _ = writer.write_all(&pkt).await;
                        }
                    }
                }
            }
        }
    });

    Ok((
        SessionIo::Telnet {
            input: in_tx,
            resize: rs_tx,
        },
        telnet_peer,
    ))
}

fn start_serial(id: u64, cfg: SessionConfig, internal_tx: InternalTx) -> Result<SessionIo, String> {
    let (out_tx, out_rx) = crossbeam_channel::unbounded();
    let (in_tx, in_rx) = crossbeam_channel::unbounded();
    let handle = serial::open_serial(&cfg, out_tx, in_rx)?;
    thread::spawn(move || {
        while let Ok(data) = out_rx.recv() {
            if internal_tx.send(InternalEvt::Bytes { id, data }).is_err() {
                break;
            }
        }
        let _ = internal_tx.send(InternalEvt::Closed {
            id,
            message: "Serial port closed".into(),
        });
    });
    Ok(SessionIo::Serial {
        input: in_tx,
        handle,
    })
}

#[cfg(test)]
mod tests {
    use super::net_io_started;

    #[test]
    fn net_io_thread_stays_down_until_a_connection() {
        assert!(!net_io_started());
    }
}

#[derive(Default)]
struct OutputWindow {
    base: u64,
    text: String,
}

fn append_output(window: &mut OutputWindow, text: &str) {
    let acc = &mut window.text;
    acc.push_str(text);
    if acc.len() > 256 * 1024 {
        let mut cut = acc.len() - 128 * 1024;
        while !acc.is_char_boundary(cut) {
            cut += 1;
        }
        acc.drain(..cut);
        window.base += cut as u64;
    }
}

#[test]
fn output_trim_preserves_utf8() {
    let mut acc = OutputWindow::default();
    append_output(&mut acc, &"中".repeat(90000));
    assert_eq!(acc.base + acc.text.len() as u64, 270000);
    assert_eq!(acc.text, "中".repeat(128 * 1024 / 3));
}
