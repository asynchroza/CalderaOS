//! Tests every connector must pass, run against a fake of its machine.

use crate::connector::Connector;
use crate::driver::{spawn, ConnectionState, DriverConfig, DriverEvent};
use caldera_core::model::{Channel, ControlSpec};
use caldera_core::session::Reading;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

/// What a fake machine must expose for the suite.
pub trait FakeMachine {
    /// The control values the machine actually holds.
    fn controls(&self) -> Reading;
    /// Control changes received since the start.
    fn writes(&self) -> usize;
    fn set_unplugged(&self, unplugged: bool);
    fn set_ignore_writes(&self, ignore: bool);
}

fn wait_for<T>(rx: &Receiver<DriverEvent>, what: &str, mut pick: impl FnMut(&DriverEvent) -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let event = rx.recv_timeout(left).unwrap_or_else(|_| panic!("timed out waiting for {what}"));
        if let Some(found) = pick(&event) {
            return found;
        }
    }
}

fn state_is(want: ConnectionState) -> impl FnMut(&DriverEvent) -> Option<()> {
    move |e| matches!(e, DriverEvent::State { state, .. } if *state == want).then_some(())
}

/// `controls` is what the machine's descriptor offers.
pub fn run(connector: Box<dyn Connector>, fake: &dyn FakeMachine, controls: &[ControlSpec]) {
    let config = DriverConfig {
        poll: Duration::from_millis(20),
        confirm: Duration::from_millis(200),
        retry: Duration::from_millis(50),
        max_timeouts: 3,
        give_up: Duration::from_secs(5),
    };
    let (tx, rx) = channel();
    let mut driver = spawn(connector, config, move |e| {
        let _ = tx.send(e);
    });

    wait_for(&rx, "connection", state_is(ConnectionState::Connected));
    wait_for(&rx, "a reading", |e| matches!(e, DriverEvent::Reading(_)).then_some(()));
    assert_eq!(fake.writes(), 0, "connecting and polling must not change any control");

    driver.write(Channel::Heat, 45.0);
    wait_for(&rx, "write confirmation", |e| {
        matches!(e, DriverEvent::WriteConfirmed { channel: Channel::Heat, value } if *value == 45.0).then_some(())
    });
    assert_eq!(fake.controls().heat, Some(45.0));

    // Everything the machine claims to offer can be set, is confirmed, and can be set back.
    for spec in controls {
        for value in [spec.max, spec.min] {
            driver.write(spec.channel, value);
            wait_for(&rx, "every control to be confirmed", |e| match e {
                DriverEvent::WriteConfirmed { channel, value: got } if *channel == spec.channel => {
                    (*got == value).then_some(())
                }
                DriverEvent::WriteFailed { channel, .. } => panic!("{channel:?} was not confirmed"),
                _ => None,
            });
            assert_eq!(fake.controls().control(spec.channel), Some(value));
        }
    }

    fake.set_ignore_writes(true);
    driver.write(Channel::Air, 80.0);
    wait_for(&rx, "write failure", |e| {
        matches!(e, DriverEvent::WriteFailed { channel: Channel::Air, .. }).then_some(())
    });
    fake.set_ignore_writes(false);

    fake.set_unplugged(true);
    wait_for(&rx, "reconnecting", state_is(ConnectionState::Reconnecting));
    driver.write(Channel::Heat, 10.0);
    wait_for(&rx, "write refused while unplugged", |e| {
        matches!(e, DriverEvent::WriteFailed { channel: Channel::Heat, .. }).then_some(())
    });
    fake.set_unplugged(false);
    wait_for(&rx, "reconnection", state_is(ConnectionState::Connected));
    wait_for(&rx, "a reading", |e| matches!(e, DriverEvent::Reading(_)).then_some(()));

    driver.shutdown();
}
