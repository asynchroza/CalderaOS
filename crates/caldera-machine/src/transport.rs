//! How bytes move. Protocol code never touches a serial or Bluetooth API directly.

use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

pub trait Transport: Send {
    fn send(&mut self, line: &str) -> io::Result<()>;

    /// The next complete line without its terminator. `Ok(None)` if none arrived in time;
    /// a zero timeout returns only what is already buffered.
    fn read_line(&mut self, timeout: Duration) -> io::Result<Option<String>>;

    fn name(&self) -> String;
}

/// Bytes received, handed out a line at a time.
#[derive(Default)]
struct Lines(Vec<u8>);

impl Lines {
    fn push(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes);
        // A device spewing bytes with no line ending must not grow the buffer forever.
        if self.0.len() > 8192 && !self.0.contains(&b'\n') {
            self.0.clear();
        }
    }

    fn take(&mut self) -> Option<String> {
        let end = self.0.iter().position(|&b| b == b'\n')?;
        let line: Vec<u8> = self.0.drain(..=end).collect();
        Some(String::from_utf8_lossy(&line).trim().to_string())
    }
}

/// USB serial, and Bluetooth devices the operating system exposes as a serial port.
pub struct SerialTransport {
    port: Box<dyn serialport::SerialPort>,
    name: String,
    lines: Lines,
}

impl SerialTransport {
    pub fn open(name: &str, baud: u32) -> io::Result<Self> {
        let port = serialport::new(name, baud)
            .data_bits(serialport::DataBits::Eight)
            .parity(serialport::Parity::None)
            .stop_bits(serialport::StopBits::One)
            .timeout(Duration::from_millis(50))
            .open()?;
        Ok(SerialTransport { port, name: name.to_string(), lines: Lines::default() })
    }
}

impl Transport for SerialTransport {
    fn send(&mut self, line: &str) -> io::Result<()> {
        self.port.write_all(line.as_bytes())?;
        self.port.flush()
    }

    fn read_line(&mut self, timeout: Duration) -> io::Result<Option<String>> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(line) = self.lines.take() {
                return Ok(Some(line));
            }
            let waiting = self.port.bytes_to_read()?;
            if waiting == 0 && Instant::now() >= deadline {
                return Ok(None);
            }
            let mut chunk = [0u8; 256];
            match self.port.read(&mut chunk) {
                Ok(0) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "port closed")),
                Ok(n) => self.lines.push(&chunk[..n]),
                Err(e) if e.kind() == io::ErrorKind::TimedOut => {}
                Err(e) => return Err(e),
            }
        }
    }

    fn name(&self) -> String {
        self.name.clone()
    }
}

/// A Bluetooth serial channel opened directly (macOS).
pub struct BluetoothTransport {
    channel: caldera_bluetooth::Channel,
    address: String,
    lines: Lines,
}

impl BluetoothTransport {
    pub fn open(address: &str) -> io::Result<Self> {
        let channel = caldera_bluetooth::Channel::open(address)?;
        Ok(BluetoothTransport { channel, address: address.to_string(), lines: Lines::default() })
    }
}

impl Transport for BluetoothTransport {
    fn send(&mut self, line: &str) -> io::Result<()> {
        self.channel.send(line.as_bytes())
    }

    fn read_line(&mut self, timeout: Duration) -> io::Result<Option<String>> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(line) = self.lines.take() {
                return Ok(Some(line));
            }
            match self.channel.recv(deadline.saturating_duration_since(Instant::now()))? {
                Some(bytes) => self.lines.push(&bytes),
                None => return Ok(None),
            }
        }
    }

    fn name(&self) -> String {
        self.address.clone()
    }
}

/// macOS talks to the device itself: its `/dev/cu.` ports can open and then carry nothing.
/// Elsewhere the paired device's serial port is used.
const DIRECT_BLUETOOTH: bool = cfg!(target_os = "macos");

/// Where a Bluetooth roaster could be: device addresses on macOS, serial ports elsewhere.
/// `preferred` is what worked last time and is tried first.
pub fn bluetooth_targets(names: &[&str], preferred: Option<&str>) -> Vec<String> {
    let found = if DIRECT_BLUETOOTH { caldera_bluetooth::paired(names) } else { bluetooth_ports(names) };
    // A port path saved by an earlier version is no use where addresses are expected.
    let preferred = preferred.filter(|p| !(DIRECT_BLUETOOTH && p.starts_with('/')));
    preferred
        .map(str::to_string)
        .into_iter()
        .chain(found.into_iter().filter(|t| Some(t.as_str()) != preferred))
        .collect()
}

pub fn open_bluetooth(target: &str, baud: u32) -> io::Result<Box<dyn Transport>> {
    Ok(if DIRECT_BLUETOOTH {
        Box::new(BluetoothTransport::open(target)?)
    } else {
        Box::new(SerialTransport::open(target, baud)?)
    })
}

/// Serial ports that could be a roaster, most likely first. `usb_vendors` are preferred.
pub fn candidate_ports(usb_vendors: &[u16]) -> Vec<String> {
    let mut ports: Vec<(u8, String)> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| {
            // macOS lists each device twice; the `cu.` node is the one to open.
            if p.port_name.starts_with("/dev/tty.") {
                return None;
            }
            match p.port_type {
                serialport::SerialPortType::UsbPort(usb) => {
                    Some((u8::from(!usb_vendors.contains(&usb.vid)), p.port_name))
                }
                _ => None,
            }
        })
        .collect();
    ports.sort();
    ports.into_iter().map(|p| p.1).collect()
}

/// Paired Bluetooth devices that the operating system exposes as serial ports. `names` are
/// words one of which the device name must contain, so that nothing else gets a handshake.
fn bluetooth_ports(names: &[&str]) -> Vec<String> {
    let mut ports: Vec<String> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .filter(|p| is_bluetooth_candidate(&p.port_name, &p.port_type, names))
        .map(|p| p.port_name)
        .collect();
    ports.sort();
    ports
}

fn is_bluetooth_candidate(port: &str, kind: &serialport::SerialPortType, names: &[&str]) -> bool {
    use serialport::SerialPortType::{BluetoothPort, UsbPort};
    if port.starts_with("/dev/tty.") || matches!(kind, UsbPort(_)) {
        return false;
    }
    if port.starts_with("/dev/") {
        // macOS reports Bluetooth ports as PCI ports, so only the name tells them apart.
        let lower = port.to_lowercase();
        return port.starts_with("/dev/rfcomm") || names.iter().any(|n| lower.contains(&n.to_lowercase()));
    }
    // Windows: COM ports carry no device name, but their type is known.
    matches!(kind, BluetoothPort)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serialport::SerialPortType::{BluetoothPort, PciPort};

    #[test]
    fn picks_the_paired_roaster_and_nothing_else() {
        let names = ["roaster", "kaleido"];
        let mac = |port: &str| is_bluetooth_candidate(port, &PciPort, &names);
        assert!(mac("/dev/cu.Roaster_SRSv6"));
        assert!(!mac("/dev/tty.Roaster_SRSv6"));
        assert!(!mac("/dev/cu.Bluetooth-Incoming-Port"));
        assert!(!mac("/dev/cu.debug-console"));
        assert!(is_bluetooth_candidate("COM4", &BluetoothPort, &names));
        assert!(!is_bluetooth_candidate("COM1", &PciPort, &names));
    }
}
