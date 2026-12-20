//! Replacing a driver while it is still connecting.

use caldera_core::model::Channel;
use caldera_core::session::Reading;
use caldera_machine::driver::{spawn, spawn_after};
use caldera_machine::{Connector, DriverConfig, MachineError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Log = Arc<Mutex<Vec<String>>>;

/// Takes a while to connect, as Bluetooth does, and notes what is done to it.
struct Slow(&'static str, Log);

impl Slow {
    fn note(&self, what: &str) {
        self.1.lock().unwrap().push(format!("{} {what}", self.0));
    }
}

impl Connector for Slow {
    fn open(&mut self) -> Result<(), MachineError> {
        self.note("opening");
        std::thread::sleep(Duration::from_millis(300));
        self.note("open");
        Ok(())
    }
    fn poll(&mut self) -> Result<Reading, MachineError> {
        Ok(Reading::default())
    }
    fn write(&mut self, _: Channel, _: f64) -> Result<(), MachineError> {
        Ok(())
    }
    fn close(&mut self) {
        self.note("closed");
    }
    fn endpoint(&self) -> Option<String> {
        None
    }
}

#[test]
fn replacing_a_driver_does_not_wait_and_only_the_last_one_connects() {
    let log = Log::default();
    let slow = |name| Box::new(Slow(name, log.clone()));
    let config = DriverConfig::default();
    let first = spawn(slow("first"), config, |_| {});
    std::thread::sleep(Duration::from_millis(50));

    let asked = Instant::now();
    let second = spawn_after(Some(first.retire()), slow("second"), config, |_| {});
    let mut third = spawn_after(Some(second.retire()), slow("third"), config, |_| {});
    assert!(asked.elapsed() < Duration::from_millis(100), "{:?}", asked.elapsed());

    let deadline = Instant::now() + Duration::from_secs(10);
    while !log.lock().unwrap().iter().any(|line| line == "third open") {
        assert!(Instant::now() < deadline, "{:?}", log.lock().unwrap());
        std::thread::sleep(Duration::from_millis(10));
    }
    third.shutdown();
    let want = ["first opening", "first open", "first closed", "third opening", "third open", "third closed"];
    assert_eq!(*log.lock().unwrap(), want);
}
