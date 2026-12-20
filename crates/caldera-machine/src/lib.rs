//! The contract between the app and any roaster.
//!
//! The app speaks only the canonical vocabulary (`Channel`, `Reading`). A connector turns that
//! into one machine's protocol. Nothing outside a connector may know a machine's own tags.
//! A roaster that talks in text lines needs no code: see `definition`.

pub mod conformance;
pub mod connector;
pub mod definition;
pub mod driver;
pub mod fake;
pub mod line;
pub mod text;
pub mod transport;

pub use connector::{Connector, LinkRequest, Machine, MachineDescriptor, MachineError, Registry};
pub use driver::{ConnectionState, DriverConfig, DriverEvent, DriverHandle};
