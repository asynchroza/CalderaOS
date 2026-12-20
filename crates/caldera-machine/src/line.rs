//! A connector for machines that exchange text lines, whatever carries them.
//! A protocol only encodes and decodes; all I/O and timing is here.

use crate::connector::{Connector, MachineError};
use crate::transport::Transport;
use caldera_core::model::Channel;
use caldera_core::session::Reading;
use std::io;
use std::time::{Duration, Instant};

/// One line of a handshake.
pub struct Step {
    pub frame: String,
    /// Keep sending until the machine answers.
    pub wait_for_reply: bool,
}

pub trait LineProtocol: Send {
    fn handshake(&self) -> Vec<Step>;
    fn poll_frame(&self) -> String;
    /// The lines that set a control, in order. Empty if the machine has no such control.
    fn write_frames(&self, channel: Channel, value: f64) -> Vec<String>;
    fn shutdown_frames(&self) -> Vec<String>;
    /// Folds one received line into the known state. False if it was not a valid frame.
    fn decode(&mut self, line: &str) -> bool;
    /// `None` until both probes have been reported.
    fn reading(&self) -> Option<Reading>;
    fn reset(&mut self);
}

#[derive(Debug, Clone, Copy)]
pub struct Timing {
    pub reply: Duration,
    pub handshake: Duration,
    pub retry: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing { reply: Duration::from_millis(600), handshake: Duration::from_secs(6), retry: Duration::from_secs(1) }
    }
}

pub type Opener<P> = Box<dyn FnMut(&mut P, Timing) -> Result<Box<dyn Transport>, MachineError> + Send>;

pub struct LineConnector<P: LineProtocol> {
    protocol: P,
    open_transport: Opener<P>,
    transport: Option<Box<dyn Transport>>,
    timing: Timing,
}

/// Runs the handshake on a freshly opened transport.
pub fn handshake<P: LineProtocol>(protocol: &mut P, t: &mut dyn Transport, timing: Timing) -> Result<(), MachineError> {
    protocol.reset();
    let deadline = Instant::now() + timing.handshake;
    for step in protocol.handshake() {
        loop {
            t.send(&step.frame)?;
            let wait = if step.wait_for_reply { timing.retry } else { Duration::from_millis(100) };
            let answered = await_frame(protocol, t, wait)?;
            if answered || !step.wait_for_reply {
                break;
            }
            if Instant::now() >= deadline {
                return Err(MachineError::Timeout);
            }
        }
    }
    Ok(())
}

/// Waits for one valid frame, then takes in anything else already buffered.
fn await_frame<P: LineProtocol>(protocol: &mut P, t: &mut dyn Transport, wait: Duration) -> io::Result<bool> {
    let deadline = Instant::now() + wait;
    let mut got = false;
    loop {
        let left = if got { Duration::ZERO } else { deadline.saturating_duration_since(Instant::now()) };
        match t.read_line(left)? {
            Some(line) => got |= protocol.decode(&line),
            None => return Ok(got),
        }
    }
}

impl<P: LineProtocol> LineConnector<P> {
    pub fn new(protocol: P, timing: Timing, open_transport: Opener<P>) -> Self {
        LineConnector { protocol, open_transport, transport: None, timing }
    }

    fn transport(&mut self) -> Result<&mut Box<dyn Transport>, MachineError> {
        self.transport.as_mut().ok_or_else(|| MachineError::Io(io::Error::new(io::ErrorKind::NotConnected, "not open")))
    }

    /// Sends one command and waits for the answer. Roasters drop a command that arrives while
    /// they are still on the last one, so the next is not sent until this returns.
    fn exchange(&mut self, frame: &str) -> io::Result<()> {
        let wait = self.timing.reply;
        let Some(t) = self.transport.as_mut() else { return Err(io::ErrorKind::NotConnected.into()) };
        // Clear out anything older, so that the answer waited for is to this command.
        while let Some(line) = t.read_line(Duration::ZERO)? {
            self.protocol.decode(&line);
        }
        t.send(frame)?;
        await_frame(&mut self.protocol, t.as_mut(), wait)?;
        Ok(())
    }
}

impl<P: LineProtocol> Connector for LineConnector<P> {
    fn open(&mut self) -> Result<(), MachineError> {
        self.transport = None;
        self.transport = Some((self.open_transport)(&mut self.protocol, self.timing)?);
        Ok(())
    }

    fn poll(&mut self) -> Result<Reading, MachineError> {
        let frame = self.protocol.poll_frame();
        let wait = self.timing.reply;
        self.transport()?.send(&frame)?;
        let t = self.transport.as_mut().expect("checked");
        if !await_frame(&mut self.protocol, t.as_mut(), wait)? {
            return Err(MachineError::Timeout);
        }
        self.protocol.reading().ok_or(MachineError::Timeout)
    }

    fn write(&mut self, channel: Channel, value: f64) -> Result<(), MachineError> {
        let frames = self.protocol.write_frames(channel, value);
        if frames.is_empty() {
            return Err(MachineError::Unsupported("This roaster has no such control".into()));
        }
        for frame in &frames {
            self.exchange(frame)?;
        }
        Ok(())
    }

    fn close(&mut self) {
        if let Some(mut t) = self.transport.take() {
            for frame in self.protocol.shutdown_frames() {
                // Best effort: the link may already be gone.
                if t.send(&frame).is_ok() {
                    let _ = await_frame(&mut self.protocol, t.as_mut(), self.timing.reply);
                }
            }
        }
    }

    fn endpoint(&self) -> Option<String> {
        self.transport.as_ref().map(|t| t.name())
    }
}
