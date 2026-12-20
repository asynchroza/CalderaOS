//! Kaleido roasters. Protocol facts (framing, tags, 57600 8N1) were established from how
//! existing software talks to the machine; this is an independent implementation.
//! On an M2 Lite over Bluetooth, readings, drum, air, heat and the cooling fan were verified.
//! USB and a full roast have not been tried.

pub mod codec;
pub mod fake;

use caldera_core::model::{default_control_specs, Channel, ControlSpec, LinkKind};
use caldera_machine::line::{handshake, LineConnector, Opener, Timing};
use caldera_machine::transport::{bluetooth_targets, candidate_ports, open_bluetooth, SerialTransport, Transport};
use caldera_machine::{Connector, LinkRequest, Machine, MachineDescriptor, MachineError};
pub use codec::KaleidoProtocol;

pub const M2_LITE: &str = "kaleido-m2-lite";
pub const BAUD: u32 = 57_600;
/// WCH, maker of the CH34x USB-serial chip the roaster uses.
pub const USB_VENDORS: [u16; 1] = [0x1a86];
/// Words in the name of a paired roaster's Bluetooth port, such as `Roaster_SRSv6`.
pub const BLUETOOTH_NAMES: [&str; 2] = ["roaster", "kaleido"];

pub struct KaleidoM2Lite;

fn controls() -> Vec<ControlSpec> {
    let mut specs = default_control_specs();
    specs.push(ControlSpec::switch(Channel::Cooling));
    specs
}

impl Machine for KaleidoM2Lite {
    fn descriptor(&self) -> MachineDescriptor {
        MachineDescriptor {
            id: M2_LITE.into(),
            name: "Kaleido M2 Lite".into(),
            links: vec![LinkKind::Usb, LinkKind::Bluetooth],
            controls: controls(),
            bluetooth_names: BLUETOOTH_NAMES.map(String::from).to_vec(),
            setup_tips: vec![
                "The roaster uses a CH34x USB serial chip. Some computers need its driver installed.".into()
            ],
        }
    }

    fn connector(&self, link: &LinkRequest) -> Result<Box<dyn Connector>, MachineError> {
        let timing = Timing::default();
        let opener = serial_opener(link.kind, link.port.clone());
        Ok(Box::new(LineConnector::new(KaleidoProtocol::default(), timing, opener)))
    }
}

/// Tries the remembered port or device first, then every likely one, keeping the first that
/// answers. Both links carry the same protocol.
fn serial_opener(kind: LinkKind, preferred: Option<String>) -> Opener<KaleidoProtocol> {
    Box::new(move |protocol, timing| {
        let targets = match kind {
            LinkKind::Usb => {
                let mut ports = candidate_ports(&USB_VENDORS);
                if let Some(p) = &preferred {
                    ports.retain(|x| x != p);
                    ports.insert(0, p.clone());
                }
                ports
            }
            LinkKind::Bluetooth => bluetooth_targets(&BLUETOOTH_NAMES, preferred.as_deref()),
        };
        let mut problem = None;
        for target in &targets {
            let opened = match kind {
                LinkKind::Usb => SerialTransport::open(target, BAUD).map(|t| Box::new(t) as Box<dyn Transport>),
                LinkKind::Bluetooth => open_bluetooth(target, BAUD),
            };
            match opened {
                Ok(mut transport) => match handshake(protocol, transport.as_mut(), timing) {
                    Ok(()) => return Ok(transport),
                    Err(e) => problem = Some(e.to_string()),
                },
                Err(e) => problem = Some(e.to_string()),
            }
        }
        let tried = format!("{} tried", targets.len());
        Err(MachineError::NotFound(problem.map_or(tried.clone(), |p| format!("{tried}: {p}"))))
    })
}
