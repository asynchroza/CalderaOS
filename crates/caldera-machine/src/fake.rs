//! A pretend roaster that speaks whatever a definition describes, for tests and for developing
//! without the real one.

use crate::conformance::FakeMachine;
use crate::definition::{Definition, When};
use crate::line::{handshake, LineConnector, Timing};
use crate::text::{number, TextProtocol};
use crate::transport::Transport;
use crate::Connector;
use caldera_core::model::Channel;
use caldera_core::session::Reading;
use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const AMBIENT_BT: f64 = 24.6;
const AMBIENT_ET: f64 = 25.1;

#[derive(Debug)]
struct State {
    definition: Arc<Definition>,
    /// What each tag currently holds.
    values: BTreeMap<String, f64>,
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
pub struct FakeRoaster(Arc<Mutex<State>>);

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
    fn value(&self, tag: &str) -> f64 {
        self.values.get(tag).copied().unwrap_or(0.0)
    }

    fn holds(&self, channel: Channel) -> Option<f64> {
        self.definition.control(channel).map(|c| self.value(&c.tag))
    }

    /// Like a real roaster: the level, whatever switches it on, and a target above the beans.
    fn heating(&self) -> bool {
        let Some(heat) = self.definition.control(Channel::Heat) else { return false };
        let switches_on = heat
            .write
            .iter()
            .filter(|w| w.when == Some(When::On) && w.if_reads.is_empty())
            .all(|w| self.value(&w.tag) > 0.0);
        let below_target = self.holds(Channel::Target).is_none_or(|target| target > self.bt);
        self.value(&heat.tag) > 0.0 && switches_on && below_target
    }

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
        let (bt_to, et_to, tau) = if self.heating() {
            let target = self.holds(Channel::Target).unwrap_or(250.0);
            (target, target + 20.0, 70.0)
        } else {
            (30.0_f64.min(AMBIENT_BT), 30.0_f64.min(AMBIENT_ET), 220.0)
        };
        let k = 1.0 - (-dt / tau).exp();
        self.bt += (bt_to - self.bt) * k;
        self.et += (et_to - self.et) * k;
    }

    /// A reply carrying these fields.
    fn reply(&self, fields: &[(&str, String)]) -> String {
        let shape = &self.definition.protocol.reply;
        let status = shape.numbered_status.then(|| "0".to_string());
        let fields = fields.iter().map(|(tag, value)| format!("{tag}{}{value}", shape.assign));
        let body: Vec<String> = status.into_iter().chain(fields).collect();
        format!("{}{}{}", shape.start, body.join(&shape.separator), shape.end)
    }

    fn status(&self) -> String {
        let p = &self.definition.protocol;
        let mut fields =
            vec![(p.bean_temp.as_str(), format!("{:.1}", self.bt)), (p.air_temp.as_str(), format!("{:.1}", self.et))];
        for c in self.definition.controls.iter().filter(|c| c.in_status) {
            fields.push((c.tag.as_str(), number(self.value(&c.tag), c.decimals)));
        }
        self.reply(&fields)
    }

    /// The tag and value of a command, read with the definition's own templates.
    fn read<'a>(&self, line: &'a str) -> Option<(&'a str, Option<&'a str>)> {
        let p = &self.definition.protocol;
        let line = line.trim_end_matches(['\r', '\n']);
        let around = |template: &str| {
            let template = template.trim_end_matches(['\r', '\n']);
            template.split_once("$tag").map(|(a, b)| (a.to_string(), b.to_string()))
        };
        if let Some((before, rest)) = around(&p.command) {
            if let Some((between, after)) = rest.split_once("$value") {
                let body = line.strip_prefix(&before).and_then(|l| l.strip_suffix(after));
                if let Some((tag, value)) = body.and_then(|b| b.split_once(between)) {
                    return Some((tag, Some(value)));
                }
            }
        }
        let (before, after) = around(&p.bare_command)?;
        Some((line.strip_prefix(&before)?.strip_suffix(&after)?, None))
    }

    fn receive(&mut self, line: &str) -> Option<String> {
        let (tag, value) = self.read(line)?;
        self.advance();
        let definition = self.definition.clone();
        let p = &definition.protocol;
        if tag == p.poll.tag {
            return Some(self.status());
        }
        if p.connect.iter().chain(&p.disconnect).any(|m| m.tag == tag && !self.values.contains_key(tag)) {
            return Some(if p.reply.numbered_status { self.reply(&[]) } else { self.status() });
        }
        if !self.values.contains_key(tag) {
            return None;
        }
        if let (Some(v), false) = (value.and_then(|v| v.parse::<f64>().ok()), self.ignore_writes) {
            self.values.insert(tag.to_string(), v);
        }
        self.writes += 1;
        Some(self.reply(&[(tag, number(self.value(tag), 1))]))
    }
}

impl FakeRoaster {
    pub fn new(definition: Arc<Definition>, speed: f64) -> Self {
        let tags =
            definition.controls.iter().flat_map(|c| std::iter::once(&c.tag).chain(c.write.iter().map(|w| &w.tag)));
        let values = tags.map(|tag| (tag.clone(), 0.0)).collect();
        FakeRoaster(Arc::new(Mutex::new(State {
            definition,
            values,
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

    /// Beans go in: the probes start following the mock roast. Does nothing if they are already
    /// in, so that the roast starting cannot restart it.
    pub fn charge(&self) {
        let mut s = self.state();
        s.advance();
        if s.charged.is_none() || s.dropped {
            s.charged = Some(s.clock);
            s.dropped = false;
        }
    }

    /// As if the beans never went in.
    pub fn remove_beans(&self) {
        let mut s = self.state();
        s.advance();
        s.charged = None;
        s.dropped = false;
    }

    pub fn drop_beans(&self) {
        let mut s = self.state();
        s.advance();
        s.dropped = true;
    }

    pub fn connector(&self) -> Box<dyn Connector> {
        let fake = self.clone();
        let definition = self.state().definition.clone();
        let timing = Timing {
            reply: Duration::from_millis(100),
            handshake: Duration::from_millis(500),
            retry: Duration::from_millis(100),
        };
        Box::new(LineConnector::new(
            TextProtocol::new(definition),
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
    fake: FakeRoaster,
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

impl FakeMachine for FakeRoaster {
    fn controls(&self) -> Reading {
        let s = self.state();
        let mut reading = Reading { bt: s.bt, et: s.et, ..Reading::default() };
        for control in &s.definition.controls {
            reading.set_control(control.channel, s.value(&control.tag));
        }
        reading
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
