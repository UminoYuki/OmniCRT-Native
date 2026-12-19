use crate::data::SessionConfig;
use serialport::{DataBits, FlowControl, Parity, SerialPort, SerialPortType, StopBits};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct PortInfo {
    pub name: String,
    pub friendly: String,
}

pub fn list_ports() -> Vec<PortInfo> {
    match serialport::available_ports() {
        Ok(ports) => ports
            .into_iter()
            .map(|p| {
                let friendly = match p.port_type {
                    SerialPortType::UsbPort(info) => {
                        let product = info.product.unwrap_or_default();
                        let mfg = info.manufacturer.unwrap_or_default();
                        let extra = [mfg, product]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" ");
                        if extra.is_empty() {
                            p.port_name.clone()
                        } else {
                            format!("{} ({})", p.port_name, extra)
                        }
                    }
                    SerialPortType::PciPort => format!("{} (PCI)", p.port_name),
                    SerialPortType::BluetoothPort => format!("{} (Bluetooth)", p.port_name),
                    SerialPortType::Unknown => p.port_name.clone(),
                };
                PortInfo {
                    name: p.port_name,
                    friendly,
                }
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

pub const BAUD_RATES: &[u32] = &[
    110, 300, 600, 1200, 2400, 4800, 9600, 14400, 19200, 38400, 57600, 115200, 230400, 460800,
    921600,
];

fn data_bits(n: u8) -> DataBits {
    match n {
        5 => DataBits::Five,
        6 => DataBits::Six,
        7 => DataBits::Seven,
        _ => DataBits::Eight,
    }
}

fn stop_bits(n: u8) -> StopBits {
    match n {
        2 => StopBits::Two,
        _ => StopBits::One,
    }
}

fn parity(s: &str) -> Parity {
    match s.to_ascii_lowercase().as_str() {
        "even" => Parity::Even,
        "odd" => Parity::Odd,
        _ => Parity::None,
    }
}

fn flow(s: &str) -> FlowControl {
    match s.to_ascii_lowercase().as_str() {
        "software" | "xonxoff" | "xon/xoff" => FlowControl::Software,
        "hardware" | "rtscts" | "rts/cts" => FlowControl::Hardware,
        _ => FlowControl::None,
    }
}

pub struct SerialHandle {
    pub stop: Arc<AtomicBool>,
}

pub fn open_serial(
    cfg: &SessionConfig,
    output_tx: crossbeam_channel::Sender<Vec<u8>>,
    input_rx: crossbeam_channel::Receiver<Vec<u8>>,
) -> Result<SerialHandle, String> {
    let port = serialport::new(&cfg.serial_port, cfg.baud_rate)
        .data_bits(data_bits(cfg.data_bits))
        .stop_bits(stop_bits(cfg.stop_bits))
        .parity(parity(&cfg.parity))
        .flow_control(flow(&cfg.flow_control))
        .timeout(Duration::from_millis(30))
        .open()
        .map_err(|e| format!("cannot open {}: {e}", cfg.serial_port))?;

    let stop = Arc::new(AtomicBool::new(false));
    let stop_t = stop.clone();
    thread::Builder::new()
        .name(format!("serial-{}", cfg.serial_port))
        .spawn(move || serial_thread(port, output_tx, input_rx, stop_t))
        .map_err(|e| format!("serial thread: {e}"))?;
    Ok(SerialHandle { stop })
}

fn serial_thread(
    mut port: Box<dyn SerialPort>,
    output_tx: crossbeam_channel::Sender<Vec<u8>>,
    input_rx: crossbeam_channel::Receiver<Vec<u8>>,
    stop: Arc<AtomicBool>,
) {
    let mut buf = [0u8; 1024];
    while !stop.load(Ordering::Relaxed) {
        while let Ok(data) = input_rx.try_recv() {
            if port.write_all(&data).is_err() {
                return;
            }
            let _ = port.flush();
        }
        match port.read(&mut buf) {
            Ok(0) => {}
            Ok(n) => {
                if output_tx.send(buf[..n].to_vec()).is_err() {
                    return;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(_) => return,
        }
    }
}
