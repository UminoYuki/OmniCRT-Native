//! RFC 1350 TFTP with RFC 2347/2348/2349 options.
//!
//! The listener is one UDP socket. Each RRQ/WRQ moves to its own ephemeral
//! socket (the transfer TID) so several devices can upload at once. The
//! thread does nothing while the server is stopped.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const OP_RRQ: u16 = 1;
const OP_WRQ: u16 = 2;
const OP_DATA: u16 = 3;
const OP_ACK: u16 = 4;
const OP_ERROR: u16 = 5;
const OP_OACK: u16 = 6;

const ERR_NOT_FOUND: u16 = 1;
const ERR_ACCESS: u16 = 2;
const ERR_DISK: u16 = 3;
const ERR_ILLEGAL: u16 = 4;
const ERR_EXISTS: u16 = 6;

const DEFAULT_BLKSIZE: usize = 512;
const MAX_BLKSIZE: usize = 65464;
const MAX_EVENTS: usize = 200;
const RETRIES: u32 = 5;

#[derive(Debug, Clone)]
pub struct TftpSettings {
    pub bind_ip: String,
    pub port: u16,
    pub root: PathBuf,
    pub allow_upload: bool,
    pub allow_download: bool,
    pub overwrite: bool,
}

pub struct TftpServer {
    stop: Arc<AtomicBool>,
    events: Arc<Mutex<Vec<String>>>,
    worker: Option<JoinHandle<()>>,
    addr: SocketAddr,
}

impl TftpServer {
    pub fn start(settings: TftpSettings) -> Result<Self, String> {
        fs::create_dir_all(&settings.root).map_err(|e| format!("TFTP root: {e}"))?;
        let bind: SocketAddr = format!("{}:{}", settings.bind_ip.trim(), settings.port)
            .parse()
            .map_err(|e| format!("TFTP bind address: {e}"))?;
        let socket = UdpSocket::bind(bind).map_err(|e| {
            if settings.port == 69 {
                format!("TFTP port 69 is already in use ({e})")
            } else {
                format!("TFTP bind failed: {e}")
            }
        })?;
        socket
            .set_read_timeout(Some(Duration::from_millis(200)))
            .map_err(|e| format!("TFTP socket: {e}"))?;
        let addr = socket.local_addr().map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let events = Arc::new(Mutex::new(Vec::new()));
        let stop_flag = Arc::clone(&stop);
        let event_log = Arc::clone(&events);
        let worker = thread::spawn(move || listen_loop(socket, settings, stop_flag, event_log));
        Ok(Self {
            stop,
            events,
            worker: Some(worker),
            addr,
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.addr
    }

    pub fn events(&self) -> Vec<String> {
        self.events
            .lock()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear_events(&self) {
        if let Ok(mut g) = self.events.lock() {
            g.clear();
            g.shrink_to_fit();
        }
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for TftpServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// `0.0.0.0`, loopback, and the IPv4 address the OS would use for a LAN route.
pub fn suggested_bind_addrs() -> Vec<String> {
    let mut out = vec!["0.0.0.0".to_string(), "127.0.0.1".to_string()];
    if let Some(ip) = preferred_lan_ipv4() {
        let text = ip.to_string();
        if !out.iter().any(|e| e == &text) {
            out.push(text);
        }
    }
    out
}

fn preferred_lan_ipv4() -> Option<Ipv4Addr> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("192.168.1.1:9").ok()?;
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() && !ip.is_loopback() => Some(ip),
        _ => None,
    }
}

pub fn next_block(block: u16) -> u16 {
    block.wrapping_add(1)
}

/// Map a client filename into `root`, rejecting `..`, absolute paths, and drive letters.
pub fn safe_tftp_path(root: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.replace('\\', "/");
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("empty file name".into());
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err("absolute path rejected".into());
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err("drive path rejected".into());
    }
    let mut rel = PathBuf::new();
    for part in Path::new(trimmed).components() {
        match part {
            Component::Normal(seg) => {
                let text = seg.to_string_lossy();
                if text == ".." || text.contains("..") {
                    return Err("path traversal rejected".into());
                }
                rel.push(seg);
            }
            Component::CurDir => {}
            _ => return Err("path traversal rejected".into()),
        }
    }
    if rel.as_os_str().is_empty() {
        return Err("empty file name".into());
    }
    Ok(root.join(rel))
}

fn listen_loop(
    socket: UdpSocket,
    settings: TftpSettings,
    stop: Arc<AtomicBool>,
    events: Arc<Mutex<Vec<String>>>,
) {
    let mut buf = [0u8; 2048];
    while !stop.load(Ordering::SeqCst) {
        match socket.recv_from(&mut buf) {
            Ok((n, peer)) => {
                let packet = buf[..n].to_vec();
                let settings = settings.clone();
                let stop = Arc::clone(&stop);
                let events = Arc::clone(&events);
                thread::spawn(move || {
                    if let Err(err) = serve_transfer(peer, &packet, &settings, &stop, &events) {
                        push_event(&events, &format!("ERROR {peer}: {err}"));
                    }
                });
            }
            Err(err)
                if err.kind() == std::io::ErrorKind::WouldBlock
                    || err.kind() == std::io::ErrorKind::TimedOut => {}
            Err(err) => {
                if !stop.load(Ordering::SeqCst) {
                    push_event(&events, &format!("ERROR listener: {err}"));
                }
                break;
            }
        }
    }
}

fn serve_transfer(
    peer: SocketAddr,
    packet: &[u8],
    settings: &TftpSettings,
    stop: &AtomicBool,
    events: &Mutex<Vec<String>>,
) -> Result<(), String> {
    let req = match parse_request(packet) {
        Ok(req) => req,
        Err(err) => {
            reply_error(peer, settings, ERR_ILLEGAL, &err);
            return Err(err);
        }
    };
    let path = match safe_tftp_path(&settings.root, &req.filename) {
        Ok(path) => path,
        Err(err) => {
            reply_error(peer, settings, ERR_ACCESS, &err);
            return Err(err);
        }
    };
    let tid_bind = SocketAddr::new(bind_ip(settings)?, 0);
    let tid = UdpSocket::bind(tid_bind).map_err(|e| format!("TID socket: {e}"))?;
    tid.connect(peer).map_err(|e| e.to_string())?;
    let mut negotiated = negotiate(&req);
    let timeout = Duration::from_secs(negotiated.timeout.max(1));

    if req.write {
        if !settings.allow_upload {
            send_error(&tid, ERR_ACCESS, "upload disabled")?;
            return Err("upload disabled".into());
        }
        if path.exists() && !settings.overwrite {
            send_error(&tid, ERR_EXISTS, "file exists")?;
            return Err("file exists".into());
        }
    } else {
        if !settings.allow_download {
            send_error(&tid, ERR_ACCESS, "download disabled")?;
            return Err("download disabled".into());
        }
        if !path.is_file() {
            send_error(&tid, ERR_NOT_FOUND, "file not found")?;
            return Err("file not found".into());
        }
        let len = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        for (key, val) in &mut negotiated.oack {
            if key == "tsize" {
                *val = len.to_string();
            }
        }
    }

    if req.write {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut upload = PendingUpload::new(&path).map_err(|e| e.to_string())?;
        // RFC 2347: a write client answers OACK with DATA 1, never ACK 0.
        // ACK 0 is only the no-option WRQ reply. Retransmit whichever packet
        // was sent until DATA 1 arrives.
        let handshake = if negotiated.oack.is_empty() {
            ack_packet(0).to_vec()
        } else {
            oack_packet(&negotiated.oack)
        };
        receive_file(
            &tid,
            &mut upload,
            req.netascii,
            negotiated.blksize,
            timeout,
            stop,
            &handshake,
        )?;
        let len = upload.file.metadata().map(|m| m.len()).unwrap_or(0);
        push_event(
            events,
            &format!("WRQ <- {peer} {} ({}) OK", req.filename, format_size(len)),
        );
    } else {
        if !negotiated.oack.is_empty() {
            send_wait(
                &tid,
                &oack_packet(&negotiated.oack),
                |pkt| is_ack(pkt, 0),
                timeout,
                stop,
            )?;
        }
        let mut file = File::open(&path).map_err(|e| e.to_string())?;
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        send_file(
            &tid,
            &mut file,
            req.netascii,
            negotiated.blksize,
            timeout,
            stop,
        )?;
        push_event(
            events,
            &format!("RRQ -> {peer} {} ({}) OK", req.filename, format_size(len)),
        );
    }
    Ok(())
}

struct Request {
    write: bool,
    filename: String,
    netascii: bool,
    options: Vec<(String, String)>,
}

struct Negotiated {
    blksize: usize,
    timeout: u64,
    oack: Vec<(String, String)>,
}

fn parse_request(packet: &[u8]) -> Result<Request, String> {
    if packet.len() < 4 {
        return Err("short request".into());
    }
    let op = u16::from_be_bytes([packet[0], packet[1]]);
    let write = match op {
        OP_RRQ => false,
        OP_WRQ => true,
        _ => return Err("not a request".into()),
    };
    let mut parts = packet[2..].split(|b| *b == 0);
    let filename = std::str::from_utf8(parts.next().unwrap_or(&[]))
        .unwrap_or("")
        .to_string();
    let mode = std::str::from_utf8(parts.next().unwrap_or(&[]))
        .unwrap_or("")
        .to_ascii_lowercase();
    if filename.is_empty() || mode.is_empty() {
        return Err("malformed request".into());
    }
    let netascii = mode == "netascii";
    if mode != "octet" && mode != "netascii" && mode != "binary" {
        return Err(format!("unsupported mode {mode}"));
    }
    let mut options = Vec::new();
    let rest: Vec<&[u8]> = parts.collect();
    let mut i = 0;
    while i + 1 < rest.len() {
        let key = std::str::from_utf8(rest[i])
            .unwrap_or("")
            .to_ascii_lowercase();
        let val = std::str::from_utf8(rest[i + 1]).unwrap_or("").to_string();
        if !key.is_empty() {
            options.push((key, val));
        }
        i += 2;
    }
    Ok(Request {
        write,
        filename,
        netascii,
        options,
    })
}

fn negotiate(req: &Request) -> Negotiated {
    let mut blksize = DEFAULT_BLKSIZE;
    let mut timeout = 2u64;
    let mut oack = Vec::new();
    for (key, val) in &req.options {
        match key.as_str() {
            "blksize" => {
                if let Ok(n) = val.parse::<usize>() {
                    if (8..=MAX_BLKSIZE).contains(&n) {
                        blksize = n;
                        oack.push(("blksize".into(), n.to_string()));
                    }
                }
            }
            "timeout" => {
                if let Ok(n) = val.parse::<u64>() {
                    if (1..=255).contains(&n) {
                        timeout = n;
                        oack.push(("timeout".into(), n.to_string()));
                    }
                }
            }
            "tsize" => {
                oack.push(("tsize".into(), val.clone()));
            }
            _ => {}
        }
    }
    Negotiated {
        blksize,
        timeout,
        oack,
    }
}

fn bind_ip(settings: &TftpSettings) -> Result<IpAddr, String> {
    settings
        .bind_ip
        .trim()
        .parse()
        .map_err(|e| format!("bind ip: {e}"))
}

struct PendingUpload<'a> {
    file: File,
    temp: PathBuf,
    target: &'a Path,
    committed: bool,
}

impl<'a> PendingUpload<'a> {
    fn new(target: &'a Path) -> std::io::Result<Self> {
        let temp = target.with_file_name(format!(".{}.part", uuid::Uuid::new_v4()));
        let file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)?;
        Ok(Self {
            file,
            temp,
            target,
            committed: false,
        })
    }

    fn commit(&mut self) -> std::io::Result<()> {
        self.file.sync_all()?;
        fs::rename(&self.temp, self.target)?;
        self.committed = true;
        Ok(())
    }
}

impl Drop for PendingUpload<'_> {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_file(&self.temp);
        }
    }
}

fn receive_file(
    sock: &UdpSocket,
    upload: &mut PendingUpload<'_>,
    netascii: bool,
    blksize: usize,
    timeout: Duration,
    stop: &AtomicBool,
    handshake: &[u8],
) -> Result<(), String> {
    send_raw(sock, handshake)?;
    let mut pending_cr = false;
    let mut expect = 1u16;
    let mut last_ack = handshake.to_vec();
    let mut buf = vec![0u8; blksize + 4];
    let mut timeouts = 0u32;
    loop {
        if stop.load(Ordering::SeqCst) {
            return Err("stopped".into());
        }
        let packet = match recv_once(sock, &mut buf, timeout, stop) {
            Ok(packet) => {
                timeouts = 0;
                packet
            }
            Err(err) if err == "timeout" => {
                timeouts += 1;
                if timeouts >= RETRIES {
                    return Err("transfer timed out".into());
                }
                send_raw(sock, &last_ack)?;
                continue;
            }
            Err(err) => return Err(err),
        };
        let op = opcode(&packet);
        if op == OP_ERROR {
            return Err(error_text(&packet));
        }
        if op != OP_DATA || packet.len() < 4 {
            continue;
        }
        let block = u16::from_be_bytes([packet[2], packet[3]]);
        if block == expect.wrapping_sub(1) {
            last_ack = ack_packet(block).to_vec();
            send_raw(sock, &last_ack)?;
            continue;
        }
        if block != expect {
            continue;
        }
        let payload = &packet[4..];
        let decoded = if netascii {
            decode_netascii(payload, &mut pending_cr, payload.len() < blksize)
        } else {
            payload.to_vec()
        };
        upload.file.write_all(&decoded).map_err(|e| e.to_string())?;
        let last = payload.len() < blksize;
        if last {
            upload.commit().map_err(|e| e.to_string())?;
        }
        last_ack = ack_packet(block).to_vec();
        send_raw(sock, &last_ack)?;
        if last {
            return Ok(());
        }
        expect = next_block(expect);
    }
}

fn recv_once(
    sock: &UdpSocket,
    buf: &mut [u8],
    timeout: Duration,
    stop: &AtomicBool,
) -> Result<Vec<u8>, String> {
    sock.set_read_timeout(Some(timeout)).ok();
    for _ in 0..RETRIES {
        if stop.load(Ordering::SeqCst) {
            return Err("stopped".into());
        }
        match sock.recv(buf) {
            Ok(n) => return Ok(buf[..n].to_vec()),
            Err(err)
                if err.kind() == std::io::ErrorKind::WouldBlock
                    || err.kind() == std::io::ErrorKind::TimedOut =>
            {
                return Err("timeout".into());
            }
            Err(err) => return Err(err.to_string()),
        }
    }
    Err("timeout".into())
}

fn send_file(
    sock: &UdpSocket,
    file: &mut File,
    netascii: bool,
    blksize: usize,
    timeout: Duration,
    stop: &AtomicBool,
) -> Result<(), String> {
    let body = if netascii {
        let mut raw = Vec::new();
        file.read_to_end(&mut raw).map_err(|e| e.to_string())?;
        encode_netascii(&raw)
    } else {
        Vec::new()
    };
    let mut block = 1u16;
    let mut off = 0usize;
    let mut raw_buf = vec![0u8; blksize];
    loop {
        if stop.load(Ordering::SeqCst) {
            return Err("stopped".into());
        }
        let chunk = if netascii {
            let end = (off + blksize).min(body.len());
            body[off.min(body.len())..end].to_vec()
        } else {
            let n = file.read(&mut raw_buf).map_err(|e| e.to_string())?;
            raw_buf[..n].to_vec()
        };
        let mut packet = Vec::with_capacity(4 + chunk.len());
        packet.extend_from_slice(&OP_DATA.to_be_bytes());
        packet.extend_from_slice(&block.to_be_bytes());
        packet.extend_from_slice(&chunk);
        let ack_block = block;
        send_wait(sock, &packet, |pkt| is_ack(pkt, ack_block), timeout, stop)?;
        if chunk.len() < blksize {
            return Ok(());
        }
        if netascii {
            off += blksize;
        }
        block = next_block(block);
    }
}

fn send_wait(
    sock: &UdpSocket,
    packet: &[u8],
    accept: impl Fn(&[u8]) -> bool,
    timeout: Duration,
    stop: &AtomicBool,
) -> Result<(), String> {
    let mut buf = vec![0u8; 65536];
    for _ in 0..RETRIES {
        if stop.load(Ordering::SeqCst) {
            return Err("stopped".into());
        }
        sock.send(packet).map_err(|e| e.to_string())?;
        sock.set_read_timeout(Some(timeout)).ok();
        match sock.recv(&mut buf) {
            Ok(n) => {
                let pkt = &buf[..n];
                if opcode(pkt) == OP_ERROR {
                    return Err(error_text(pkt));
                }
                if accept(pkt) {
                    return Ok(());
                }
            }
            Err(err)
                if err.kind() == std::io::ErrorKind::WouldBlock
                    || err.kind() == std::io::ErrorKind::TimedOut => {}
            Err(err) => return Err(err.to_string()),
        }
    }
    Err("transfer timed out".into())
}

fn send_raw(sock: &UdpSocket, packet: &[u8]) -> Result<(), String> {
    sock.send(packet).map(|_| ()).map_err(|e| e.to_string())
}

fn reply_error(peer: SocketAddr, settings: &TftpSettings, code: u16, msg: &str) {
    let Ok(ip) = bind_ip(settings) else {
        return;
    };
    if let Ok(tid) = UdpSocket::bind(SocketAddr::new(ip, 0)) {
        if tid.connect(peer).is_ok() {
            let _ = send_error(&tid, code, msg);
        }
    }
}

fn send_error(sock: &UdpSocket, code: u16, msg: &str) -> Result<(), String> {
    let mut pkt = Vec::new();
    pkt.extend_from_slice(&OP_ERROR.to_be_bytes());
    pkt.extend_from_slice(&code.to_be_bytes());
    pkt.extend_from_slice(msg.as_bytes());
    pkt.push(0);
    let _ = ERR_DISK;
    let _ = ERR_ILLEGAL;
    send_raw(sock, &pkt)
}

fn ack_packet(block: u16) -> [u8; 4] {
    let mut pkt = [0u8; 4];
    pkt[0..2].copy_from_slice(&OP_ACK.to_be_bytes());
    pkt[2..4].copy_from_slice(&block.to_be_bytes());
    pkt
}

fn oack_packet(options: &[(String, String)]) -> Vec<u8> {
    let mut pkt = Vec::new();
    pkt.extend_from_slice(&OP_OACK.to_be_bytes());
    for (k, v) in options {
        pkt.extend_from_slice(k.as_bytes());
        pkt.push(0);
        pkt.extend_from_slice(v.as_bytes());
        pkt.push(0);
    }
    pkt
}

fn opcode(packet: &[u8]) -> u16 {
    if packet.len() < 2 {
        0
    } else {
        u16::from_be_bytes([packet[0], packet[1]])
    }
}

fn is_ack(packet: &[u8], block: u16) -> bool {
    packet.len() >= 4
        && opcode(packet) == OP_ACK
        && u16::from_be_bytes([packet[2], packet[3]]) == block
}

fn error_text(packet: &[u8]) -> String {
    if packet.len() < 5 {
        return "remote error".into();
    }
    let msg = &packet[4..packet.len().saturating_sub(1)];
    String::from_utf8_lossy(msg).to_string()
}

fn encode_netascii(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for &b in data {
        match b {
            b'\n' => out.extend_from_slice(b"\r\n"),
            b'\r' => out.extend_from_slice(b"\r\0"),
            _ => out.push(b),
        }
    }
    out
}

fn decode_netascii(data: &[u8], pending_cr: &mut bool, last: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for &byte in data {
        if std::mem::take(pending_cr) {
            match byte {
                b'\n' => {
                    out.push(b'\n');
                    continue;
                }
                0 => {
                    out.push(b'\r');
                    continue;
                }
                _ => out.push(b'\r'),
            }
        }
        if byte == b'\r' {
            *pending_cr = true;
        } else {
            out.push(byte);
        }
    }
    if last && std::mem::take(pending_cr) {
        out.push(b'\r');
    }
    out
}

#[test]
fn netascii_all_block_boundaries() {
    let bytes = b"a\r\nb\rc\n";
    let wire = encode_netascii(bytes);
    for i in 0..=wire.len() {
        let mut cr = false;
        let mut out = decode_netascii(&wire[..i], &mut cr, false);
        out.extend(decode_netascii(&wire[i..], &mut cr, true));
        assert_eq!(out, bytes);
    }
    assert_eq!(decode_netascii(b"x\r", &mut false, true), b"x\r");
}

fn format_size(len: u64) -> String {
    if len >= 1024 * 1024 {
        format!("{:.2} MB", len as f64 / (1024.0 * 1024.0))
    } else if len >= 1024 {
        format!("{:.1} KB", len as f64 / 1024.0)
    } else {
        format!("{len} B")
    }
}

fn push_event(events: &Mutex<Vec<String>>, line: &str) {
    // Diagnostic tools.log gets the outcome only; filenames and error text stay in the TFTP window.
    if line.starts_with("WRQ") {
        crate::applog::tools("tftp upload ok");
    } else if line.starts_with("RRQ") {
        crate::applog::tools("tftp download ok");
    } else if line.starts_with("ERROR listener") {
        crate::applog::tools_warn("tftp listener error");
    } else if line.starts_with("ERROR") {
        crate::applog::tools_warn("tftp transfer error");
    }
    let stamp = chrono::Local::now().format("%H:%M:%S");
    if let Ok(mut guard) = events.lock() {
        guard.push(format!("[{stamp}] {line}"));
        let extra = guard.len().saturating_sub(MAX_EVENTS);
        if extra > 0 {
            guard.drain(0..extra);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::time::Duration;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("omnicrt-tftp-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn partial_upload_preserves_existing_file() {
        let root = temp_root("partial");
        let path = root.join("backup");
        fs::write(&path, b"old").unwrap();
        for commit in [false, true] {
            let mut upload = PendingUpload::new(&path).unwrap();
            upload.file.write_all(b"new").unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"old");
            if commit {
                upload.commit().unwrap();
            }
            drop(upload);
            assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
            assert_eq!(
                fs::read(&path).unwrap(),
                if commit { b"new" } else { b"old" }
            );
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_path_traversal() {
        let root = Path::new("/tftp-root");
        assert!(safe_tftp_path(root, "../etc/passwd").is_err());
        assert!(safe_tftp_path(root, "..\\windows\\system32").is_err());
        assert!(safe_tftp_path(root, "/etc/passwd").is_err());
        assert!(safe_tftp_path(root, "C:/Windows/notepad.exe").is_err());
        assert!(safe_tftp_path(root, "firmware/../../secret").is_err());
        let ok = safe_tftp_path(root, "firmware/var.tar.gz").unwrap();
        assert!(ok.ends_with("firmware/var.tar.gz") || ok.ends_with("firmware\\var.tar.gz"));
        assert_eq!(next_block(65535), 0);
        assert_eq!(next_block(0), 1);
    }

    #[test]
    fn wrq_upload_and_rrq_download_with_blksize() {
        let root = temp_root("roundtrip");
        let server = TftpServer::start(TftpSettings {
            bind_ip: "127.0.0.1".into(),
            port: 0,
            root: root.clone(),
            allow_upload: true,
            allow_download: true,
            overwrite: true,
        })
        .unwrap();
        let port = server.address().port();
        let payload = {
            let mut data = Vec::new();
            data.extend(std::iter::repeat(b'A').take(600));
            data.extend(b"var.tar.gz-payload");
            data
        };
        client_put(port, "logs/var.tar.gz", &payload, Some(1024));
        let saved = fs::read(root.join("logs").join("var.tar.gz")).unwrap();
        assert_eq!(saved, payload);
        let fetched = client_get(port, "logs/var.tar.gz", Some(1024));
        assert_eq!(fetched, payload);
        let log = wait_for_log(&server, "RRQ");
        assert!(log.contains("WRQ"), "{log}");
        assert!(log.contains("RRQ"), "{log}");
        drop(server);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn busybox_wrq_oack_is_answered_with_data_not_ack0() {
        let root = temp_root("busybox-wrq");
        let server = TftpServer::start(TftpSettings {
            bind_ip: "127.0.0.1".into(),
            port: 0,
            root: root.clone(),
            allow_upload: true,
            allow_download: true,
            overwrite: true,
        })
        .unwrap();
        let mut payload = Vec::new();
        payload.extend(std::iter::repeat(b'B').take(512));
        payload.extend(b"busybox-var-tar-gz");
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut req = Vec::new();
        req.extend_from_slice(&OP_WRQ.to_be_bytes());
        req.extend_from_slice(b"var.tar.gz");
        req.push(0);
        req.extend_from_slice(b"octet");
        req.push(0);
        req.extend_from_slice(b"tsize\0");
        req.extend_from_slice(payload.len().to_string().as_bytes());
        req.push(0);
        req.extend_from_slice(b"blksize\0");
        req.extend_from_slice(b"512\0");
        sock.send_to(&req, ("127.0.0.1", server.address().port()))
            .unwrap();
        let mut buf = [0u8; 1024];
        let (n, src) = sock.recv_from(&mut buf).unwrap();
        sock.connect(src).unwrap();
        assert_eq!(u16::from_be_bytes([buf[0], buf[1]]), OP_OACK);
        let oack = String::from_utf8_lossy(&buf[2..n]);
        assert!(oack.contains("blksize"), "{oack}");
        assert!(oack.contains("tsize"), "{oack}");

        // BusyBox replies to OACK with DATA 1 and never sends ACK 0.
        let mut block = 1u16;
        let mut off = 0usize;
        loop {
            let end = (off + 512).min(payload.len());
            let chunk = &payload[off..end];
            let mut data = Vec::new();
            data.extend_from_slice(&OP_DATA.to_be_bytes());
            data.extend_from_slice(&block.to_be_bytes());
            data.extend_from_slice(chunk);
            sock.send(&data).unwrap();
            let n = sock.recv(&mut buf).unwrap();
            assert!(
                is_ack(&buf[..n], block),
                "expected ACK {block}, got opcode {}",
                u16::from_be_bytes([buf[0], buf[1]])
            );
            let last = chunk.len() < 512;
            off = end;
            if last {
                break;
            }
            block = next_block(block);
        }
        let saved = fs::read(root.join("var.tar.gz")).unwrap();
        assert_eq!(saved, payload);
        let log = wait_for_log(&server, "WRQ");
        assert!(log.contains("WRQ"), "{log}");
        assert!(!log.contains("timed out"), "{log}");
        drop(server);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn wrq_path_traversal_is_rejected() {
        let root = temp_root("traversal");
        let outside = root
            .parent()
            .unwrap()
            .join(format!("omnicrt-tftp-escape-{}.txt", std::process::id()));
        let _ = fs::remove_file(&outside);
        let server = TftpServer::start(TftpSettings {
            bind_ip: "127.0.0.1".into(),
            port: 0,
            root: root.clone(),
            allow_upload: true,
            allow_download: true,
            overwrite: true,
        })
        .unwrap();
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut req = Vec::new();
        req.extend_from_slice(&OP_WRQ.to_be_bytes());
        req.extend_from_slice(b"../");
        req.extend_from_slice(outside.file_name().unwrap().to_string_lossy().as_bytes());
        req.push(0);
        req.extend_from_slice(b"octet\0");
        sock.send_to(&req, ("127.0.0.1", server.address().port()))
            .unwrap();
        let mut buf = [0u8; 512];
        let (n, _) = sock.recv_from(&mut buf).unwrap();
        assert_eq!(u16::from_be_bytes([buf[0], buf[1]]), OP_ERROR, "reply {n}");
        assert!(!outside.exists());
        assert!(!root.join("..").join(outside.file_name().unwrap()).exists() || !outside.exists());
        drop(server);
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_file(outside);
    }

    fn wait_for_log(server: &TftpServer, needle: &str) -> String {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            let log = server.events().join("\n");
            if log.contains(needle) || std::time::Instant::now() > deadline {
                return log;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn client_put(port: u16, name: &str, data: &[u8], blksize: Option<u16>) {
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut req = Vec::new();
        req.extend_from_slice(&OP_WRQ.to_be_bytes());
        req.extend_from_slice(name.as_bytes());
        req.push(0);
        req.extend_from_slice(b"octet");
        req.push(0);
        if let Some(size) = blksize {
            req.extend_from_slice(b"blksize\0");
            req.extend_from_slice(size.to_string().as_bytes());
            req.push(0);
            req.extend_from_slice(b"tsize\0");
            req.extend_from_slice(data.len().to_string().as_bytes());
            req.push(0);
        }
        sock.send_to(&req, ("127.0.0.1", port)).unwrap();
        let mut buf = [0u8; 4096];
        let (n, src) = sock.recv_from(&mut buf).unwrap();
        sock.connect(src).unwrap();
        let op = u16::from_be_bytes([buf[0], buf[1]]);
        if blksize.is_some() {
            assert_eq!(op, OP_OACK, "expected OACK, got {op}");
            let text = String::from_utf8_lossy(&buf[2..n]);
            assert!(text.contains("blksize"), "{text}");
            // RFC 2347 WRQ: answer OACK with DATA 1, not ACK 0.
        } else {
            assert!(is_ack(&buf[..n], 0));
        }
        let size = blksize.unwrap_or(512) as usize;
        let mut block = 1u16;
        let mut off = 0;
        loop {
            let end = (off + size).min(data.len());
            let chunk = &data[off..end];
            let mut pkt = Vec::new();
            pkt.extend_from_slice(&OP_DATA.to_be_bytes());
            pkt.extend_from_slice(&block.to_be_bytes());
            pkt.extend_from_slice(chunk);
            sock.send(&pkt).unwrap();
            let n = sock.recv(&mut buf).unwrap();
            assert!(is_ack(&buf[..n], block), "ack block {block}");
            let last = chunk.len() < size;
            off = end;
            if last {
                break;
            }
            block = next_block(block);
            if off == data.len() {
                let mut empty = Vec::new();
                empty.extend_from_slice(&OP_DATA.to_be_bytes());
                empty.extend_from_slice(&block.to_be_bytes());
                sock.send(&empty).unwrap();
                let n = sock.recv(&mut buf).unwrap();
                assert!(is_ack(&buf[..n], block));
                break;
            }
        }
    }

    fn client_get(port: u16, name: &str, blksize: Option<u16>) -> Vec<u8> {
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut req = Vec::new();
        req.extend_from_slice(&OP_RRQ.to_be_bytes());
        req.extend_from_slice(name.as_bytes());
        req.push(0);
        req.extend_from_slice(b"octet");
        req.push(0);
        if let Some(size) = blksize {
            req.extend_from_slice(b"blksize\0");
            req.extend_from_slice(size.to_string().as_bytes());
            req.push(0);
            req.extend_from_slice(b"tsize\0");
            req.extend_from_slice(b"0\0");
        }
        sock.send_to(&req, ("127.0.0.1", port)).unwrap();
        let mut buf = vec![0u8; 70000];
        let (n, src) = sock.recv_from(&mut buf).unwrap();
        sock.connect(src).unwrap();
        let op = u16::from_be_bytes([buf[0], buf[1]]);
        let mut out = Vec::new();
        let mut expect = 1u16;
        if blksize.is_some() {
            assert_eq!(op, OP_OACK);
            sock.send(&ack_packet(0)).unwrap();
        } else {
            assert_eq!(op, OP_DATA);
            assert_eq!(u16::from_be_bytes([buf[2], buf[3]]), expect);
            out.extend_from_slice(&buf[4..n]);
            sock.send(&ack_packet(expect)).unwrap();
            if n - 4 < 512 {
                return out;
            }
            expect = next_block(expect);
        }
        loop {
            let n = sock.recv(&mut buf).unwrap();
            assert_eq!(u16::from_be_bytes([buf[0], buf[1]]), OP_DATA);
            let block = u16::from_be_bytes([buf[2], buf[3]]);
            assert_eq!(block, expect);
            out.extend_from_slice(&buf[4..n]);
            sock.send(&ack_packet(block)).unwrap();
            let size = blksize.unwrap_or(512) as usize;
            if n - 4 < size {
                break;
            }
            expect = next_block(expect);
        }
        out
    }
}
