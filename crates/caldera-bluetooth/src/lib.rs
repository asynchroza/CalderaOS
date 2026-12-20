//! Classic Bluetooth on macOS: finding devices, and opening a serial channel to one.
//! What the bytes mean is a connector's job.
//!
//! The scan functions must be called on the main thread: the system delivers scan results on
//! its run loop. `paired` and `Channel` hop to it themselves. `prepare` may be called anywhere.

use serde::Serialize;
use ts_rs::TS;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(target_os = "macos")]
mod main_thread;
#[cfg(target_os = "macos")]
mod rfcomm;
#[cfg(target_os = "macos")]
pub use main_thread::pump_main;
#[cfg(target_os = "macos")]
pub use rfcomm::Channel;

#[cfg(not(target_os = "macos"))]
pub use unsupported::{pump_main, Channel};

#[cfg(not(target_os = "macos"))]
mod unsupported {
    use std::io::{Error, ErrorKind, Result};
    use std::time::Duration;

    pub fn pump_main(wait: Duration) {
        std::thread::sleep(wait);
    }

    /// Elsewhere a paired roaster is reached through its serial port, so this never opens.
    pub enum Channel {}

    impl Channel {
        pub fn open(_address: &str) -> Result<Channel> {
            Err(Error::new(ErrorKind::Unsupported, "direct Bluetooth works on macOS only"))
        }
        pub fn send(&self, _bytes: &[u8]) -> Result<()> {
            match *self {}
        }
        pub fn recv(&self, _timeout: Duration) -> Result<Option<Vec<u8>>> {
            match *self {}
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    const UNSUPPORTED: &str = "Searching for Bluetooth devices works on macOS only for now. \
        Pair the roaster in your system's Bluetooth settings, then connect.";

    pub fn prepare() {}
    pub fn start() -> Result<(), String> {
        Err(UNSUPPORTED.into())
    }
    pub fn stop() {}
    pub fn devices() -> Vec<super::Found> {
        Vec::new()
    }
}

/// What the system reports about one device.
pub struct Found {
    pub name: String,
    pub address: String,
    pub paired: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(rename = "BluetoothDevice")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub paired: bool,
    /// Offers a serial port, so a roaster can be talked to. Only known once paired.
    pub serial: bool,
}

/// Call before the first scan, off the main thread: it waits while the system asks the user
/// for permission, and the window would freeze.
pub fn prepare() {
    platform::prepare()
}

pub fn start_scan() -> Result<(), String> {
    platform::start()
}

pub fn stop_scan() {
    platform::stop()
}

/// Paired devices, plus whatever the current or last scan has found.
pub fn devices() -> Vec<Device> {
    let ports: Vec<String> =
        serialport::available_ports().unwrap_or_default().into_iter().map(|p| p.port_name).collect();
    describe(platform::devices(), &ports)
}

/// One entry per device, paired first, each with its serial port if it has one.
fn describe(found: Vec<Found>, ports: &[String]) -> Vec<Device> {
    let mut devices: Vec<Device> = Vec::new();
    for f in found {
        let serial = f.paired && has_port(&f.name, ports);
        match devices.iter_mut().find(|d| d.id == f.address) {
            Some(d) => d.paired |= f.paired,
            None => devices.push(Device { id: f.address, name: f.name, paired: f.paired, serial }),
        }
    }
    devices.sort_by(|a, b| b.paired.cmp(&a.paired).then_with(|| a.name.cmp(&b.name)));
    devices
}

/// macOS gives each paired serial device a port named after it, with some characters changed.
fn has_port(name: &str, ports: &[String]) -> bool {
    let plain = |s: &str| s.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    let wanted = plain(name);
    !wanted.is_empty() && ports.iter().any(|p| p.strip_prefix("/dev/cu.").is_some_and(|rest| plain(rest) == wanted))
}

/// Addresses of paired devices whose name contains one of `names`.
pub fn paired(names: &[&str]) -> Vec<String> {
    #[cfg(target_os = "macos")]
    let known = {
        // The first use can wait for the user's permission: do that here, not on the main thread.
        platform::prepare();
        main_thread::on_main(platform::devices).unwrap_or_default()
    };
    #[cfg(not(target_os = "macos"))]
    let known = platform::devices();
    known
        .into_iter()
        .filter(|d| d.paired && names.iter().any(|n| d.name.to_lowercase().contains(&n.to_lowercase())))
        .map(|d| d.address)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(name: &str, address: &str, paired: bool) -> Found {
        Found { name: name.into(), address: address.into(), paired }
    }

    #[test]
    fn lists_each_device_once_and_marks_serial_ones() {
        let ports = ["/dev/tty.Roaster_SRSv6".to_string(), "/dev/cu.Roaster_SRSv6".to_string()];
        let got = describe(
            vec![
                found("New Roaster", "b", false),
                found("Roaster_SRSv6", "a", true),
                found("Roaster_SRSv6", "a", false),
            ],
            &ports,
        );
        assert_eq!(got.len(), 2);
        assert!(got[0].paired && got[0].serial);
        assert!(!got[1].paired && !got[1].serial);
    }
}
