use crate::fake::FakeRoaster;
use caldera_core::model::{Channel, ControlSpec, LinkKind};
use caldera_core::session::Reading;
use serde::{Deserialize, Serialize};
use std::fmt;
use ts_rs::TS;

/// What a machine can do. The UI draws control rows and clamps values from this.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MachineDescriptor {
    pub id: String,
    pub name: String,
    pub links: Vec<LinkKind>,
    pub controls: Vec<ControlSpec>,
    /// What to check if this machine does not connect, shown during setup.
    pub setup_tips: Vec<String>,
    /// Words one of which this machine's Bluetooth device name contains.
    pub bluetooth_names: Vec<String>,
}

#[derive(Debug)]
pub enum MachineError {
    /// No machine found on the requested link.
    NotFound(String),
    /// The machine did not answer in time. The link may still be fine.
    Timeout,
    /// The link is gone.
    Io(std::io::Error),
    Unsupported(String),
}

impl fmt::Display for MachineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MachineError::NotFound(what) => write!(f, "No roaster found: {what}"),
            MachineError::Timeout => f.write_str("The roaster did not answer"),
            MachineError::Io(e) => write!(f, "Connection error: {e}"),
            MachineError::Unsupported(what) => f.write_str(what),
        }
    }
}

impl std::error::Error for MachineError {}

impl From<std::io::Error> for MachineError {
    fn from(e: std::io::Error) -> Self {
        MachineError::Io(e)
    }
}

/// The port every machine adapter implements. Calls block; the driver owns the thread.
pub trait Connector: Send {
    /// Finds the machine and runs its handshake. Must not heat or change any control.
    fn open(&mut self) -> Result<(), MachineError>;

    /// Asks for and returns the machine's current state.
    fn poll(&mut self) -> Result<Reading, MachineError>;

    /// Sends one control change. The driver confirms it by reading it back.
    fn write(&mut self, channel: Channel, value: f64) -> Result<(), MachineError>;

    fn close(&mut self);

    /// Where it is connected, for display: a port name or a Bluetooth device.
    fn endpoint(&self) -> Option<String>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct LinkRequest {
    pub kind: LinkKind,
    /// Try this one first; `None` means search.
    pub port: Option<String>,
}

/// One supported roaster. Most come from a definition file; anything else implements this.
pub trait Machine: Send + Sync {
    fn descriptor(&self) -> MachineDescriptor;
    fn connector(&self, link: &LinkRequest) -> Result<Box<dyn Connector>, MachineError>;
    /// A pretend one, for developing without the real one.
    fn simulator(&self, _speed: f64) -> Option<FakeRoaster> {
        None
    }
}

#[derive(Default)]
pub struct Registry {
    machines: Vec<Box<dyn Machine>>,
}

impl Registry {
    /// False, and nothing added, if the id is already taken.
    pub fn register(&mut self, machine: impl Machine + 'static) -> bool {
        let new = self.get(&machine.descriptor().id).is_none();
        if new {
            self.machines.push(Box::new(machine));
        }
        new
    }

    pub fn get(&self, id: &str) -> Option<&dyn Machine> {
        self.machines.iter().find(|m| m.descriptor().id == id).map(|m| m.as_ref())
    }

    pub fn descriptors(&self) -> Vec<MachineDescriptor> {
        self.machines.iter().map(|m| m.descriptor()).collect()
    }
}
