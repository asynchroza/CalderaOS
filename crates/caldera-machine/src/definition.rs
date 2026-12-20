//! A roaster described by a JSON file: how to find it, what to say to it and what it can do.
//! `docs/adding-a-machine.md` explains the format.

use crate::connector::{Connector, LinkRequest, Machine, MachineDescriptor, MachineError};
use crate::fake::FakeRoaster;
use crate::line::{handshake, LineConnector, Opener, Timing};
use crate::text::TextProtocol;
use crate::transport::{bluetooth_targets, candidate_ports, open_bluetooth, SerialTransport, Transport};
use caldera_core::model::{default_control_specs, Channel, ControlSpec, LinkKind};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The files in `roasters/`, as `(file name, contents)`.
const BUILT_IN: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/roasters.rs"));

/// No roaster drum should be asked for more than this, °C.
const HIGHEST_TARGET_C: f64 = 300.0;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Definition {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub setup_tips: Vec<String>,
    pub usb: Option<Usb>,
    pub bluetooth: Option<Bluetooth>,
    pub protocol: Protocol,
    pub controls: Vec<Control>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Usb {
    pub baud: u32,
    /// USB vendor ids in hex. Ports from these makers are tried.
    #[serde(default)]
    pub vendor_ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bluetooth {
    /// Words one of which the paired device's name contains.
    pub names: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Protocol {
    /// A command with a value; `$tag` and `$value` are filled in.
    pub command: String,
    /// A command without one.
    pub bare_command: String,
    pub reply: Reply,
    #[serde(default)]
    pub connect: Vec<Message>,
    /// Asks for the temperatures and control values.
    pub poll: Message,
    #[serde(default)]
    pub disconnect: Vec<Message>,
    /// The names the replies use for the two probes.
    pub bean_temp: String,
    pub air_temp: String,
}

/// The shape of a reply, such as `{0,BT:24.6,HP:0}`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reply {
    #[serde(default)]
    pub start: String,
    #[serde(default)]
    pub end: String,
    pub separator: String,
    pub assign: String,
    /// The first field is a status number.
    #[serde(default)]
    pub numbered_status: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Message {
    pub tag: String,
    pub value: Option<String>,
    /// Keep sending while connecting until the roaster answers.
    #[serde(default)]
    pub await_reply: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Control {
    pub channel: Channel,
    /// The name used both to set it and to report it.
    pub tag: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    #[serde(default)]
    pub decimals: u8,
    /// False if the reply to `poll` leaves it out, so only the answer to a change reports it.
    #[serde(default = "yes")]
    pub in_status: bool,
    /// What to send to set it, in order. Left out: the tag with the value.
    #[serde(default)]
    pub write: Vec<Write>,
}

fn yes() -> bool {
    true
}

/// One command of a change.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Write {
    pub tag: String,
    /// Left out: the value being set.
    pub value: Option<String>,
    /// Only when the value being set is above zero (`on`) or is zero (`off`).
    pub when: Option<When>,
    /// Only when the roaster last reported these values.
    #[serde(default)]
    pub if_reads: BTreeMap<Channel, f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    On,
    Off,
}

impl Control {
    /// The usual range for this kind of control, unless the file says otherwise.
    pub fn spec(&self) -> ControlSpec {
        let usual = default_control_specs()
            .into_iter()
            .find(|s| s.channel == self.channel)
            .unwrap_or_else(|| ControlSpec::switch(self.channel));
        ControlSpec {
            channel: self.channel,
            min: self.min.unwrap_or(usual.min),
            max: self.max.unwrap_or(usual.max),
            step: self.step.unwrap_or(usual.step),
        }
    }
}

/// Every roaster built into the app.
pub fn built_in() -> Vec<Definition> {
    BUILT_IN
        .iter()
        .map(|(file, json)| Definition::parse(json).unwrap_or_else(|e| panic!("roasters/{file}: {e}")))
        .collect()
}

/// Only these may appear in a tag or value, so that neither can carry a second command.
fn plain(word: &str) -> bool {
    !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || "_.+-".contains(c))
}

fn require(holds: bool, problem: impl FnOnce() -> String) -> Result<(), String> {
    if holds {
        Ok(())
    } else {
        Err(problem())
    }
}

impl Definition {
    pub fn parse(json: &str) -> Result<Definition, String> {
        let definition: Definition = serde_json::from_str(json).map_err(|e| e.to_string())?;
        definition.check()?;
        Ok(definition)
    }

    /// These files steer a heater, so anything doubtful is refused.
    fn check(&self) -> Result<(), String> {
        let id_ok = !self.id.is_empty()
            && self.id.len() <= 64
            && self.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        require(id_ok, || "id may use lower-case letters, digits and -".into())?;
        require(!self.name.trim().is_empty(), || "name is empty".into())?;
        require(self.usb.is_some() || self.bluetooth.is_some(), || "give usb, bluetooth or both".into())?;
        if let Some(usb) = &self.usb {
            require(usb.baud > 0, || "usb.baud must be above 0".into())?;
            for id in &usb.vendor_ids {
                require(u16::from_str_radix(id, 16).is_ok(), || format!("usb.vendorIds: {id} is not hex"))?;
            }
        }
        if let Some(bluetooth) = &self.bluetooth {
            // An empty word would match every device nearby.
            let named = !bluetooth.names.is_empty() && bluetooth.names.iter().all(|n| n.trim().len() >= 3);
            require(named, || "bluetooth.names needs words of 3 letters or more".into())?;
        }

        let p = &self.protocol;
        let one_line = |s: &str| !s.trim_end_matches(['\r', '\n']).contains(['\r', '\n']);
        require(p.command.contains("$tag") && p.command.contains("$value") && one_line(&p.command), || {
            "protocol.command must be one line with $tag and $value".into()
        })?;
        require(p.bare_command.contains("$tag") && one_line(&p.bare_command), || {
            "protocol.bareCommand must be one line with $tag".into()
        })?;
        require(!p.reply.separator.is_empty() && !p.reply.assign.is_empty(), || {
            "protocol.reply needs a separator and an assign".into()
        })?;
        require(plain(&p.bean_temp) && plain(&p.air_temp), || "give beanTemp and airTemp".into())?;

        let mut channels = BTreeSet::new();
        let mut tags = BTreeSet::from([p.bean_temp.as_str(), p.air_temp.as_str()]);
        // Every tag that changes something.
        let mut changing = BTreeSet::new();
        for control in &self.controls {
            let channel = control.channel;
            require(channels.insert(channel), || format!("{channel:?} is listed twice"))?;
            require(plain(&control.tag) && tags.insert(&control.tag), || {
                format!("{channel:?} needs a tag of its own")
            })?;
            let ControlSpec { min, max, step, .. } = control.spec();
            let sane = min.is_finite() && max.is_finite() && step > 0.0 && min < max && min >= 0.0;
            require(sane, || format!("{channel:?} has an impossible range"))?;
            require(channel != Channel::Heat || min == 0.0, || "heat must be able to go to 0".into())?;
            let within = match channel {
                Channel::Heat | Channel::Air | Channel::Drum => max <= 100.0,
                Channel::Target => max <= HIGHEST_TARGET_C,
                Channel::Cooling => (min, max, step) == (0.0, 1.0, 1.0),
            };
            require(within, || format!("{channel:?} goes further than it may"))?;
            changing.insert(control.tag.as_str());
            changing.extend(control.write.iter().map(|w| w.tag.as_str()));
        }
        for (channel, write) in self.controls.iter().flat_map(|c| c.write.iter().map(move |w| (c.channel, w))) {
            // Without a fixed value a step carries this control's value, so it may not set another.
            let elsewhere = self.control_tagged(&write.tag).is_some_and(|other| other.channel != channel);
            require(write.value.is_some() || !elsewhere, || {
                format!("{channel:?} may not send its value to {}", write.tag)
            })?;
            let value_ok = write.value.as_deref().is_none_or(plain);
            require(plain(&write.tag) && value_ok, || format!("write {}: letters and digits only", write.tag))?;
            // A fixed value for a control has to be one the control allows.
            if let (Some(value), Some(other)) = (&write.value, self.control_tagged(&write.tag)) {
                let spec = other.spec();
                let ok = value.parse::<f64>().is_ok_and(|v| v == 0.0 || (spec.min..=spec.max).contains(&v));
                require(ok, || format!("write {} {value} is outside its range", write.tag))?;
            }
        }

        // Connecting and polling must never heat or change anything.
        for message in p.connect.iter().chain(std::iter::once(&p.poll)).chain(&p.disconnect) {
            let value_ok = message.value.as_deref().is_none_or(plain);
            require(plain(&message.tag) && value_ok, || format!("{}: letters and digits only", message.tag))?;
        }
        for message in p.connect.iter().chain(std::iter::once(&p.poll)) {
            require(!changing.contains(message.tag.as_str()), || {
                format!("connecting and polling may not send {}, which changes a control", message.tag)
            })?;
        }
        // Disconnecting may only switch things off.
        for message in &p.disconnect {
            let off = message.value.as_deref() == Some("0");
            require(off || !changing.contains(message.tag.as_str()), || {
                format!("disconnecting may only set {} to 0", message.tag)
            })?;
        }
        Ok(())
    }

    pub fn control(&self, channel: Channel) -> Option<&Control> {
        self.controls.iter().find(|c| c.channel == channel)
    }

    fn control_tagged(&self, tag: &str) -> Option<&Control> {
        self.controls.iter().find(|c| c.tag == tag)
    }

    pub fn links(&self) -> Vec<LinkKind> {
        let usb = self.usb.is_some().then_some(LinkKind::Usb);
        usb.into_iter().chain(self.bluetooth.is_some().then_some(LinkKind::Bluetooth)).collect()
    }

    /// The bytes for one command.
    pub fn frame(&self, tag: &str, value: Option<&str>) -> String {
        match value {
            Some(v) => self.protocol.command.replace("$tag", tag).replace("$value", v),
            None => self.protocol.bare_command.replace("$tag", tag),
        }
    }

    /// Tries the remembered port or device first, then every likely one, keeping the first that
    /// answers. Both links carry the same protocol.
    fn opener(self: Arc<Self>, kind: LinkKind, preferred: Option<String>) -> Opener<TextProtocol> {
        Box::new(move |protocol, timing| {
            let baud = self.usb.as_ref().map_or(115_200, |u| u.baud);
            let targets = match kind {
                LinkKind::Usb => {
                    let vendors: Vec<u16> = self
                        .usb
                        .iter()
                        .flat_map(|u| &u.vendor_ids)
                        .filter_map(|id| u16::from_str_radix(id, 16).ok())
                        .collect();
                    let mut ports = candidate_ports(&vendors);
                    if let Some(p) = &preferred {
                        ports.retain(|x| x != p);
                        ports.insert(0, p.clone());
                    }
                    ports
                }
                LinkKind::Bluetooth => {
                    let names: Vec<&str> = self.bluetooth.iter().flat_map(|b| &b.names).map(String::as_str).collect();
                    bluetooth_targets(&names, preferred.as_deref())
                }
            };
            let mut problem = None;
            for target in &targets {
                let opened = match kind {
                    LinkKind::Usb => SerialTransport::open(target, baud).map(|t| Box::new(t) as Box<dyn Transport>),
                    LinkKind::Bluetooth => open_bluetooth(target, baud),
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
}

impl Machine for Arc<Definition> {
    fn descriptor(&self) -> MachineDescriptor {
        MachineDescriptor {
            id: self.id.clone(),
            name: self.name.clone(),
            links: self.links(),
            controls: self.controls.iter().map(Control::spec).collect(),
            setup_tips: self.setup_tips.clone(),
            bluetooth_names: self.bluetooth.as_ref().map(|b| b.names.clone()).unwrap_or_default(),
        }
    }

    fn connector(&self, link: &LinkRequest) -> Result<Box<dyn Connector>, MachineError> {
        if !self.links().contains(&link.kind) {
            return Err(MachineError::Unsupported(format!("{} does not connect that way", self.name)));
        }
        let protocol = TextProtocol::new(self.clone());
        let opener = self.clone().opener(link.kind, link.port.clone());
        Ok(Box::new(LineConnector::new(protocol, Timing::default(), opener)))
    }

    fn simulator(&self, speed: f64) -> Option<FakeRoaster> {
        Some(FakeRoaster::new(self.clone(), speed))
    }
}
