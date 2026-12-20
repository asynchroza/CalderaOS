//! Behaviour every machine shares: polling, reconnecting and confirming writes.

use crate::connector::{Connector, MachineError};
use caldera_core::model::Channel;
use caldera_core::session::Reading;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    #[default]
    Searching,
    Connected,
    Reconnecting,
    Disconnected,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DriverEvent {
    State { state: ConnectionState, endpoint: Option<String> },
    Reading(Reading),
    WriteConfirmed { channel: Channel, value: f64 },
    WriteFailed { channel: Channel, value: f64 },
}

#[derive(Debug, Clone, Copy)]
pub struct DriverConfig {
    pub poll: Duration,
    /// A write not read back within this time has failed.
    pub confirm: Duration,
    pub retry: Duration,
    /// Unanswered polls in a row before the link is considered lost.
    pub max_timeouts: u32,
    /// Searching this long without ever connecting shows as disconnected (it keeps trying).
    pub give_up: Duration,
}

impl Default for DriverConfig {
    fn default() -> Self {
        DriverConfig {
            poll: Duration::from_millis(500),
            confirm: Duration::from_secs(1),
            retry: Duration::from_secs(2),
            max_timeouts: 3,
            give_up: Duration::from_secs(10),
        }
    }
}

enum Command {
    Write { channel: Channel, value: f64 },
    Shutdown,
}

pub struct DriverHandle {
    tx: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

/// A driver told to stop that may still be letting go of its machine.
pub struct Retired(Option<JoinHandle<()>>);

impl DriverHandle {
    /// Stops the driver without waiting, which can take as long as a connection attempt.
    /// Give the result to `spawn_after`, so that the next driver starts once this one is done.
    pub fn retire(mut self) -> Retired {
        let _ = self.tx.send(Command::Shutdown);
        Retired(self.thread.take())
    }

    pub fn write(&self, channel: Channel, value: f64) {
        let _ = self.tx.send(Command::Write { channel, value });
    }

    /// Stops polling and runs the machine's shutdown.
    pub fn shutdown(&mut self) {
        let _ = self.tx.send(Command::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for DriverHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub fn spawn(
    connector: Box<dyn Connector>,
    config: DriverConfig,
    sink: impl FnMut(DriverEvent) + Send + 'static,
) -> DriverHandle {
    spawn_after(None, connector, config, sink)
}

/// Like `spawn`, but the machine is not touched until `previous` has closed it. A driver that is
/// itself retired while it waits never connects at all.
pub fn spawn_after(
    previous: Option<Retired>,
    mut connector: Box<dyn Connector>,
    config: DriverConfig,
    mut sink: impl FnMut(DriverEvent) + Send + 'static,
) -> DriverHandle {
    let (tx, rx) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("caldera-machine".into())
        .spawn(move || {
            if let Some(thread) = previous.and_then(|p| p.0) {
                let _ = thread.join();
            }
            let started = Instant::now();
            let mut state = ConnectionState::Searching;
            let mut ever_connected = false;
            let mut open = false;
            let mut timeouts = 0;
            let mut pending: BTreeMap<Channel, (f64, Instant)> = BTreeMap::new();
            let mut next = Instant::now();
            sink(DriverEvent::State { state, endpoint: None });

            loop {
                // Wait for the next poll, handling writes as they arrive.
                match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
                    Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                    Ok(Command::Write { channel, value }) => {
                        if open && connector.write(channel, value).is_ok() {
                            pending.insert(channel, (value, Instant::now() + config.confirm));
                            next = Instant::now(); // read it back straight away
                        } else {
                            sink(DriverEvent::WriteFailed { channel, value });
                        }
                        continue;
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                }

                if !open {
                    match connector.open() {
                        Ok(()) => {
                            open = true;
                            timeouts = 0;
                            next = Instant::now();
                        }
                        Err(_) => {
                            next = Instant::now() + config.retry;
                            if !ever_connected
                                && state == ConnectionState::Searching
                                && started.elapsed() >= config.give_up
                            {
                                state = ConnectionState::Disconnected;
                                sink(DriverEvent::State { state, endpoint: None });
                            }
                        }
                    }
                    continue;
                }

                next = Instant::now() + config.poll;
                let lost = match connector.poll() {
                    Ok(reading) => {
                        timeouts = 0;
                        if state != ConnectionState::Connected {
                            state = ConnectionState::Connected;
                            ever_connected = true;
                            sink(DriverEvent::State { state, endpoint: connector.endpoint() });
                        }
                        sink(DriverEvent::Reading(reading));
                        pending.retain(|&channel, &mut (value, deadline)| {
                            if reading.control(channel).is_some_and(|got| (got - value).abs() < 0.5) {
                                sink(DriverEvent::WriteConfirmed { channel, value });
                                false
                            } else if Instant::now() >= deadline {
                                sink(DriverEvent::WriteFailed { channel, value });
                                false
                            } else {
                                true
                            }
                        });
                        // Check again soon while something is waiting to be confirmed.
                        if !pending.is_empty() {
                            next = Instant::now() + config.poll / 4;
                        }
                        false
                    }
                    Err(MachineError::Timeout) => {
                        timeouts += 1;
                        timeouts >= config.max_timeouts
                    }
                    Err(_) => true,
                };

                if lost {
                    connector.close();
                    open = false;
                    for (channel, (value, _)) in std::mem::take(&mut pending) {
                        sink(DriverEvent::WriteFailed { channel, value });
                    }
                    state = if ever_connected { ConnectionState::Reconnecting } else { ConnectionState::Searching };
                    sink(DriverEvent::State { state, endpoint: None });
                    next = Instant::now() + config.retry;
                }
            }
            if open {
                connector.close();
            }
        })
        .expect("spawn machine thread");
    DriverHandle { tx, thread: Some(thread) }
}
