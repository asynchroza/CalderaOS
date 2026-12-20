//! Handing work to the main thread through its run loop, which also runs while something is
//! pumping it, unlike the main dispatch queue.

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_core_foundation::{kCFRunLoopCommonModes, kCFRunLoopDefaultMode, CFRunLoop};
use std::cell::Cell;
use std::io::{Error, ErrorKind, Result};
use std::sync::mpsc;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(3);

/// Runs `work` on the main thread and waits for its result.
pub fn on_main<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    if MainThreadMarker::new().is_some() {
        return Ok(work());
    }
    let (done, result) = mpsc::channel();
    let work = Cell::new(Some(work));
    let block = RcBlock::new(move || {
        if let Some(work) = work.take() {
            let _ = done.send(work());
        }
    });
    let main = CFRunLoop::main().ok_or_else(|| Error::other("there is no main run loop"))?;
    // SAFETY: the mode is a constant, and the block owns everything it uses, all of it `Send`.
    unsafe { main.perform_block(kCFRunLoopCommonModes.map(|mode| mode.as_ref()), Some(&block)) };
    main.wake_up();
    result.recv_timeout(TIMEOUT).map_err(|_| Error::new(ErrorKind::TimedOut, "the app was too busy for Bluetooth"))
}

/// Runs the main run loop for up to `wait`. For a caller on the main thread that must wait for
/// something which needs it.
pub fn pump_main(wait: Duration) {
    // SAFETY: the mode is a constant.
    let mode = unsafe { kCFRunLoopDefaultMode };
    CFRunLoop::run_in_mode(mode, wait.as_secs_f64(), false);
}
