//! A Bluetooth serial channel opened directly, without the system's `/dev/cu.` port.
//!
//! The system only opens channels from the main thread, so every call to it is handed to the
//! main run loop and the caller waits on its own thread. Nothing slow happens on the main
//! thread. So a channel is used from any thread but the main one, while the main run loop runs.

use crate::main_thread::on_main;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass, MainThreadMarker};
use objc2_foundation::NSString;
use objc2_io_bluetooth::{IOBluetoothDevice, IOBluetoothRFCOMMChannel, IOBluetoothSDPUUID};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::io::{Error, ErrorKind, Result};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

/// The Bluetooth Serial Port Profile.
const SERIAL_PORT_PROFILE: u16 = 0x1101;
const OPEN_TIMEOUT: Duration = Duration::from_secs(12);
const SERVICE_QUERY_TIMEOUT: Duration = Duration::from_secs(8);
/// How long a dropped link is given to go before trying again.
const RESET_TIMEOUT: Duration = Duration::from_secs(4);
const RESET_SETTLE: Duration = Duration::from_secs(1);
const CHECK: Duration = Duration::from_millis(100);

enum Event {
    Opened(i32),
    Data(Vec<u8>),
    Closed,
}

struct Open {
    device: Retained<IOBluetoothDevice>,
    channel: Retained<IOBluetoothRFCOMMChannel>,
    // The channel does not keep its delegate alive.
    _delegate: Retained<Delegate>,
}

thread_local! {
    /// The system's objects, which stay on the main thread.
    static OPEN: RefCell<HashMap<u32, Open>> = RefCell::default();
}

static NEXT_ID: AtomicU32 = AtomicU32::new(0);

pub struct Channel {
    id: u32,
    address: String,
    events: Receiver<Event>,
}

fn gone() -> Error {
    Error::new(ErrorKind::ConnectionAborted, "the Bluetooth connection closed")
}

fn refused(status: i32) -> Error {
    Error::new(ErrorKind::ConnectionRefused, format!("Bluetooth would not open (error {status:#x})"))
}

impl Channel {
    pub fn open(address: &str) -> Result<Channel> {
        if MainThreadMarker::new().is_some() {
            return Err(Error::other("a Bluetooth channel cannot be opened from the main thread"));
        }
        let number = serial_channel(address)?;
        Channel::attempt(address, number).or_else(|_| {
            // A link left over from another app or an earlier run stays up and refuses new
            // channels until it is dropped. This also disconnects any app still using it.
            reset(address)?;
            Channel::attempt(address, number)
        })
    }

    fn attempt(address: &str, number: u8) -> Result<Channel> {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let (tx, events) = mpsc::channel();
        // Made first: dropping it closes whatever gets started.
        let channel = Channel { id, address: address.to_string(), events };
        let address = address.to_string();
        on_main(move || start_open(&address, number, id, tx))??;
        let deadline = Instant::now() + OPEN_TIMEOUT;
        loop {
            match channel.events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(Event::Opened(0)) => return Ok(channel),
                Ok(Event::Opened(status)) => return Err(refused(status)),
                Ok(Event::Data(_)) => {}
                Ok(Event::Closed) => return Err(gone()),
                Err(_) => return Err(Error::new(ErrorKind::TimedOut, "no answer over Bluetooth")),
            }
        }
    }

    pub fn send(&self, bytes: &[u8]) -> Result<()> {
        let (id, bytes) = (self.id, bytes.to_vec());
        on_main(move || {
            let channel = OPEN.with(|o| o.borrow().get(&id).map(|open| open.channel.clone()));
            let channel = channel.ok_or_else(gone)?;
            write(&channel, bytes)
        })?
    }

    /// The next bytes received, or `None` if none arrived in time.
    pub fn recv(&self, timeout: Duration) -> Result<Option<Vec<u8>>> {
        match self.events.recv_timeout(timeout) {
            Ok(Event::Data(bytes)) => Ok(Some(bytes)),
            Ok(Event::Opened(_)) | Err(RecvTimeoutError::Timeout) => Ok(None),
            Ok(Event::Closed) | Err(RecvTimeoutError::Disconnected) => Err(gone()),
        }
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        let id = self.id;
        let closed = on_main(move || {
            let open = OPEN.with(|o| o.borrow_mut().remove(&id));
            if let Some(open) = &open {
                // SAFETY: closing is allowed in any state.
                unsafe {
                    open.channel.setDelegate(None);
                    open.channel.closeChannel();
                    open.device.closeConnection();
                }
            }
            open.is_some()
        });
        // The link takes a moment to go. A channel asked for before then is refused without a
        // word, and the caller waits out the whole timeout.
        if closed.unwrap_or(false) {
            let _ = wait_until_gone(&self.address);
        }
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and `Delegate` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "CalderaRfcommDelegate"]
    #[ivars = Sender<Event>]
    struct Delegate;

    impl Delegate {
        #[unsafe(method(rfcommChannelOpenComplete:status:))]
        fn open_complete(&self, _channel: Option<&AnyObject>, status: i32) {
            let _ = self.ivars().send(Event::Opened(status));
        }

        #[unsafe(method(rfcommChannelData:data:length:))]
        fn received(&self, _channel: Option<&AnyObject>, data: *mut c_void, length: usize) {
            if !data.is_null() {
                // SAFETY: the system passes `length` readable bytes, valid during this call.
                let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), length) };
                let _ = self.ivars().send(Event::Data(bytes.to_vec()));
            }
        }

        #[unsafe(method(rfcommChannelWriteComplete:refcon:status:))]
        fn write_complete(&self, _channel: Option<&AnyObject>, buffer: *mut c_void, _status: i32) {
            if !buffer.is_null() {
                // SAFETY: `buffer` is the box `write` handed over, and this is its only return.
                drop(unsafe { Box::from_raw(buffer.cast::<Vec<u8>>()) });
            }
        }

        #[unsafe(method(rfcommChannelClosed:))]
        fn channel_closed(&self, _channel: Option<&AnyObject>) {
            let _ = self.ivars().send(Event::Closed);
        }
    }
);

impl Delegate {
    fn new(events: Sender<Event>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(events);
        // SAFETY: NSObject's `init` returns the initialised object.
        unsafe { msg_send![super(this), init] }
    }
}

// The functions below run on the main thread.

fn device(address: &str) -> Result<Retained<IOBluetoothDevice>> {
    // SAFETY: a plain constructor; it returns nil for a malformed address.
    unsafe { IOBluetoothDevice::deviceWithAddressString(Some(&NSString::from_str(address))) }
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "no such Bluetooth device"))
}

fn start_open(address: &str, number: u8, id: u32, events: Sender<Event>) -> Result<()> {
    let device = device(address)?;
    let delegate = Delegate::new(events);
    let mut channel = None;
    // SAFETY: `channel` and `delegate` are valid, and `delegate` is kept while the channel is.
    let status =
        unsafe { device.openRFCOMMChannelAsync_withChannelID_delegate(Some(&mut channel), number, Some(&delegate)) };
    if let Some(channel) = channel {
        OPEN.with(|o| o.borrow_mut().insert(id, Open { device, channel, _delegate: delegate }));
    }
    (status == 0).then_some(()).ok_or_else(|| refused(status))
}

/// Queues `bytes`; they are kept until the system says it has sent them.
fn write(channel: &IOBluetoothRFCOMMChannel, bytes: Vec<u8>) -> Result<()> {
    let length = u16::try_from(bytes.len()).map_err(|_| Error::other("message too long"))?;
    let buffer = Box::into_raw(Box::new(bytes));
    // SAFETY: the bytes stay alive until `write_complete` takes the box back.
    let status = unsafe { channel.writeAsync_length_refcon((*buffer).as_mut_ptr().cast(), length, buffer.cast()) };
    if status != 0 {
        // SAFETY: a refused write is never completed, so the box is still ours.
        drop(unsafe { Box::from_raw(buffer) });
        return Err(gone());
    }
    Ok(())
}

/// The channel number cached for the device, asking it if `query` and none is known.
fn service_channel(address: &str, query: bool) -> Result<Option<u8>> {
    let device = device(address)?;
    // SAFETY: plain lookups on valid objects.
    let record = unsafe { IOBluetoothSDPUUID::uuid16(SERIAL_PORT_PROFILE) }
        .and_then(|uuid| unsafe { device.getServiceRecordForUUID(Some(&uuid)) });
    let Some(record) = record else {
        if query {
            // SAFETY: the answer is stored on the device; no one needs telling.
            unsafe { device.performSDPQuery(None) };
        }
        return Ok(None);
    };
    let mut number = 0u8;
    // SAFETY: `number` is a valid place for the result.
    let status = unsafe { record.getRFCOMMChannelID(&mut number) };
    Ok((status == 0).then_some(number))
}

// The functions below run on the calling thread and hop to the main one.

/// The channel number the device serves its serial port on.
fn serial_channel(address: &str) -> Result<u8> {
    let deadline = Instant::now() + SERVICE_QUERY_TIMEOUT;
    let mut query = true;
    loop {
        let address = address.to_string();
        if let Some(number) = on_main(move || service_channel(&address, query))?? {
            return Ok(number);
        }
        if Instant::now() >= deadline {
            return Err(Error::new(ErrorKind::NotFound, "the device offers no serial port over Bluetooth"));
        }
        query = false;
        thread::sleep(CHECK);
    }
}

fn reset(address: &str) -> Result<()> {
    let target = address.to_string();
    // SAFETY: closing and asking about a connection are allowed in any state.
    on_main(move || device(&target).map(|d| unsafe { d.closeConnection() }))??;
    wait_until_gone(address)
}

/// Waits for the link to a device to drop, then a little longer.
fn wait_until_gone(address: &str) -> Result<()> {
    let deadline = Instant::now() + RESET_TIMEOUT;
    while Instant::now() < deadline {
        let target = address.to_string();
        // SAFETY: as above.
        if !on_main(move || device(&target).map(|d| unsafe { d.isConnected() }))?? {
            break;
        }
        thread::sleep(CHECK);
    }
    thread::sleep(RESET_SETTLE);
    Ok(())
}
