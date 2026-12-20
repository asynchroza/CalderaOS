//! The contract between the app and any roaster.
//!
//! The app speaks only the canonical vocabulary (`Channel`, `Reading`). A connector turns that
//! into one machine's protocol. Nothing outside a connector may know a machine's own tags.

pub mod conformance;
pub mod connector;
pub mod driver;
pub mod line;
pub mod transport;

pub use connector::{Connector, LinkRequest, Machine, MachineDescriptor, MachineError, Registry};
pub use driver::{ConnectionState, DriverConfig, DriverEvent, DriverHandle};
