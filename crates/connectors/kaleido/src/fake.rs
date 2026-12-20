//! A pretend M2 Lite that speaks the wire protocol, for tests and for developing without a
//! roaster. Its curves follow `docs/spec/assets/mock-data.js`.

use crate::codec::KaleidoProtocol;
use caldera_core::session::Reading;
use caldera_machine::conformance::FakeMachine;
use caldera_machine::line::{handshake, LineConnector, Timing};
use caldera_machine::transport::Transport;
use caldera_machine::Connector;
use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const AMBIENT_BT: f64 = 24.6;
const AMBIENT_ET: f64 = 25.1;

#[derive(Debug)]
struct State {
    heater_on: bool,
    cooling: bool,
    heat: f64,
    air: f64,
    drum: f64,
    target: f64,
    bt: f64,
    et: f64,
    updated: Instant,
    /// Simulated seconds per real second.
    speed: f64,
    charged: Option<f64>,
    dropped: bool,
    clock: f64,
    unplugged: bool,
    ignore_writes: bool,
    writes: usize,
}

/// Controls the fake from outside; clones share the same machine.
#[derive(Debug, Clone)]
pub struct FakeKaleido(Arc<Mutex<State>>);

fn mock_bt(t: f64) -> f64 {
    if t <= 68.0 {
        return 91.0 + 109.0 * (1.0 - t / 68.0).powf(2.2);
    }
    let (mut temp, mut x) = (91.0, 68.0);
    while x < t {
        let m: f64 = (x - 68.0) / 60.0;
        let mut r = 26.0 * (-0.14 * m).exp() * (1.0 - (-m / 0.35).exp());
        if x > 477.0 {
            r *= 0.82;
        }
        temp += r / 60.0;
        x += 1.0;
    }
    temp
}

fn mock_et(t: f64) -> f64 {
    let m = t / 60.0;
    if m < 0.6 {
        228.0 - 55.0 * (m / 0.6)
    } else {
        173.0 + 75.0 * (1.0 - (-(m - 0.6) / 1.9).exp()) - 3.0 * (-((m - 8.25) / 0.35).powi(2)).exp()
    }
}

impl State {
    fn advance(&mut self) {
        let dt = self.updated.elapsed().as_secs_f64() * self.speed;
        self.updated = Instant::now();
        self.clock += dt;
        if let (Some(at), false) = (self.charged, self.dropped) {
            let t = self.clock - at;
            self.bt = mock_bt(t.min(900.0));
            self.et = mock_et(t);
            return;
        }
        // Like the real one: switch, level and a target above the beans.
        let heating = self.heater_on && self.heat > 0.0 && self.target > self.bt;
        let (bt_to, et_to, tau) = if heating {
            (self.target, self.target + 20.0, 70.0)
        } else {
            (30.0_f64.min(AMBIENT_BT), 30.0_f64.min(AMBIENT_ET), 220.0)
        };
        let k = 1.0 - (-dt / tau).exp();
        self.bt += (bt_to - self.bt) * k;
        self.et += (et_to - self.et) * k;
    }

    fn status(&self) -> String {
        format!(
            "{{0,BT:{:.1},ET:{:.1},HP:{:.0},FC:{:.0},RC:{:.0},TS:{:.1}}}",
            self.bt, self.et, self.heat, self.air, self.drum, self.target
        )
    }

    fn receive(&mut self, line: &str) -> Option<String> {
        let body = line.trim().strip_prefix("{[")?.strip_suffix("]}")?;
        let (tag, value) = body.split_once(' ').unwrap_or((body, ""));
        self.advance();
        let number = value.parse::<f64>().ok();
        let slot = match tag {
            "PI" | "CL" => return Some("{0}".into()),
            "RD" => return Some(self.status()),
            "CS" => {
                if let (Some(v), false) = (number, self.ignore_writes) {
                    self.cooling = v > 0.0;
                }
                self.writes += 1;
                return Some(format!("{{0,CS:{}}}", u8::from(self.cooling)));
            }
            "HP" => &mut self.heat,
            "FC" => &mut self.air,
            "RC" => &mut self.drum,
            "TS" => &mut self.target,
            "HS" => {
                if let (Some(v), false) = (number, self.ignore_writes) {
                    self.heater_on = v > 0.0;
                }
                return Some(format!("{{0,HS:{}}}", u8::from(self.heater_on)));
            }
            _ => return None,
        };
        if let (Some(v), false) = (number, self.ignore_writes) {
            *slot = v;
        }
        self.writes += 1;
        Some(self.status())
    }
}

impl FakeKaleido {
    pub fn new(speed: f64) -> Self {
        FakeKaleido(Arc::new(Mutex::new(State {
            heater_on: false,
            cooling: false,
            heat: 0.0,
            air: 0.0,
            drum: 0.0,
            target: 0.0,
            bt: AMBIENT_BT,
            et: AMBIENT_ET,
            updated: Instant::now(),
            speed,
            charged: None,
            dropped: false,
            clock: 0.0,
            unplugged: false,
            ignore_writes: false,
            writes: 0,
        })))
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().expect("fake roaster lock")
    }

    /// Beans go in: the probes start following the mock roast.
    pub fn charge(&self) {
        let mut s = self.state();
        s.advance();
        s.charged = Some(s.clock);
        s.dropped = false;
    }

    pub fn drop_beans(&self) {
        let mut s = self.state();
        s.advance();
        s.dropped = true;
    }

    pub fn connector(&self) -> Box<dyn Connector> {
        let fake = self.clone();
        let timing = Timing {
            reply: Duration::from_millis(100),
            handshake: Duration::from_millis(500),
            retry: Duration::from_millis(100),
        };
        Box::new(LineConnector::new(
            KaleidoProtocol::default(),
            timing,
            Box::new(move |protocol, timing| {
                let mut t = FakeTransport { fake: fake.clone(), inbox: VecDeque::new() };
                handshake(protocol, &mut t, timing)?;
                Ok(Box::new(t) as Box<dyn Transport>)
            }),
        ))
    }
}

struct FakeTransport {
    fake: FakeKaleido,
    inbox: VecDeque<String>,
}

fn unplugged() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "unplugged")
}

impl Transport for FakeTransport {
    fn send(&mut self, line: &str) -> io::Result<()> {
        let mut s = self.fake.state();
        if s.unplugged {
            return Err(unplugged());
        }
        // Like the real one: a command arriving before the last has been answered is lost.
        if !self.inbox.is_empty() {
            return Ok(());
        }
        let reply = s.receive(line);
        drop(s);
        self.inbox.extend(reply);
        Ok(())
    }

    fn read_line(&mut self, timeout: Duration) -> io::Result<Option<String>> {
        if self.fake.state().unplugged {
            return Err(unplugged());
        }
        let line = self.inbox.pop_front();
        if line.is_none() {
            std::thread::sleep(timeout);
        }
        Ok(line)
    }

    fn name(&self) -> String {
        "Simulated roaster".into()
    }
}

impl FakeMachine for FakeKaleido {
    fn controls(&self) -> Reading {
        let s = self.state();
        Reading {
            bt: s.bt,
            et: s.et,
            heat: Some(s.heat),
            air: Some(s.air),
            drum: Some(s.drum),
            target: Some(s.target),
            cooling: Some(f64::from(u8::from(s.cooling))),
        }
    }

    fn writes(&self) -> usize {
        self.state().writes
    }

    fn set_unplugged(&self, unplugged: bool) {
        self.state().unplugged = unplugged;
    }

    fn set_ignore_writes(&self, ignore: bool) {
        self.state().ignore_writes = ignore;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use caldera_core::model::Channel;

    #[test]
    fn a_fresh_roaster_heats_when_heat_is_turned_up() {
        let fake = FakeKaleido::new(100.0);
        let mut roaster = fake.connector();
        roaster.open().unwrap();
        let cold = roaster.poll().unwrap().bt;
        roaster.write(Channel::Heat, 50.0).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let warm = roaster.poll().unwrap();
        assert!(warm.bt > cold + 5.0, "{cold} then {}", warm.bt);
        assert_eq!(warm.target, Some(250.0));
    }

    #[test]
    fn settings_sent_together_all_arrive() {
        let fake = FakeKaleido::new(1.0);
        let mut roaster = fake.connector();
        roaster.open().unwrap();
        for (channel, value) in [(Channel::Target, 200.0), (Channel::Air, 30.0), (Channel::Drum, 60.0)] {
            roaster.write(channel, value).unwrap();
        }
        let got = fake.controls();
        assert_eq!((got.target, got.air, got.drum), (Some(200.0), Some(30.0), Some(60.0)));
    }
}
