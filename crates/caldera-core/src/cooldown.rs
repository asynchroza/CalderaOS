//! Cooling the machine itself, not the beans: heat off at once, then Air and Drum easing down as
//! the air temperature falls, and everything off at the finish temperature. Pure: the session
//! feeds it readings and sends what it asks for.

use crate::model::{Channel, ControlSpec, Controls};
use crate::settings::CooldownSettings;
use std::collections::VecDeque;

/// No more than one command a second, across all controls.
const SPACING_S: f64 = 1.0;
/// A command the machine has not reported back after this long is sent again...
const ANSWER_S: f64 = 3.0;
/// ...this many times, before saying that the machine is not responding.
const RESENDS: u8 = 3;
/// How much cooling the time left is estimated from, and the least needed to estimate at all.
const ETA_WINDOW_S: f64 = 60.0;
const ETA_AFTER_S: f64 = 20.0;
/// °C per second. Slower than this, there is no estimate.
const ETA_MIN_RATE: f64 = 0.01;

/// Heat first: it is the one that must not wait.
const CHANNELS: [Channel; 3] = [Channel::Heat, Channel::Air, Channel::Drum];

/// Is this one of the controls a cool down owns?
pub fn owns(channel: Channel) -> bool {
    CHANNELS.contains(&channel)
}

/// What Air and Drum should be at, at one air temperature. Heat is always 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Levels {
    pub air: f64,
    pub drum: f64,
    /// 0 at the start, 1 at the finish.
    pub progress: f64,
    pub done: bool,
}

/// The plan of one run, fixed when it starts.
#[derive(Debug, Clone, Copy)]
pub struct Schedule {
    pub start_c: f64,
    pub finish_c: f64,
    /// Values follow the lowest temperature seen, so they never go back up.
    lowest_c: f64,
    air_start: f64,
    air_min: f64,
    drum_start: f64,
    drum_min: f64,
}

impl Schedule {
    pub fn new(mut settings: CooldownSettings, et: f64, drum_now: f64) -> Schedule {
        settings.sanitise();
        let drum_start = settings.drum_start.unwrap_or(drum_now);
        Schedule {
            start_c: et.max(settings.finish_c + 1.0),
            finish_c: settings.finish_c,
            lowest_c: et,
            air_start: settings.air_start,
            air_min: settings.air_min,
            drum_start,
            // A drum already slower than the lowest setting is not sped up.
            drum_min: settings.drum_min.min(drum_start),
        }
    }

    pub fn values(&mut self, et: f64) -> Levels {
        self.lowest_c = self.lowest_c.min(et);
        if self.lowest_c <= self.finish_c {
            return Levels { air: 0.0, drum: 0.0, progress: 1.0, done: true };
        }
        let left = ((self.lowest_c - self.finish_c) / (self.start_c - self.finish_c)).clamp(0.0, 1.0);
        let at = |from: f64, to: f64| (to + (from - to) * left).round();
        Levels {
            air: at(self.air_start, self.air_min),
            drum: at(self.drum_start, self.drum_min),
            progress: 1.0 - left,
            done: false,
        }
    }
}

/// Seconds until the finish temperature at the recent rate of cooling, or `None` while there is
/// too little to go on. `history` is `(seconds, air temperature)`, oldest first.
pub fn eta(history: &VecDeque<(f64, f64)>, finish_c: f64) -> Option<f64> {
    let (&(from, was), &(to, is)) = (history.front()?, history.back()?);
    if to - from < ETA_AFTER_S {
        return None;
    }
    let rate = (was - is) / (to - from);
    (rate > ETA_MIN_RATE).then(|| ((is - finish_c) / rate).max(0.0).round())
}

/// One control the run is driving.
#[derive(Debug)]
struct Line {
    spec: ControlSpec,
    wanted: f64,
    /// The last value sent, or what the machine already had. `None` to send whatever is wanted.
    sent: Option<f64>,
    sent_at: f64,
    /// Since when the machine has not been reporting what was sent.
    unanswered: Option<f64>,
    resends: u8,
}

impl Line {
    fn answered(&mut self) {
        self.unanswered = None;
        self.resends = 0;
    }

    fn overdue(&self, now: f64) -> bool {
        self.unanswered.is_some_and(|since| now - since >= ANSWER_S)
    }
}

/// A cool down in progress.
#[derive(Debug)]
pub struct Run {
    schedule: Schedule,
    lines: Vec<Line>,
    last_write: Option<f64>,
    history: VecDeque<(f64, f64)>,
    pub progress: f64,
    finishing: bool,
    pub stalled: bool,
}

impl Run {
    /// `current` is what the machine is set to now. Controls it does not have are left out.
    pub fn new(settings: CooldownSettings, specs: &[ControlSpec], current: Controls, et: f64) -> Run {
        let lines = CHANNELS
            .iter()
            .filter_map(|&c| specs.iter().find(|s| s.channel == c))
            .map(|&spec| Line {
                spec,
                wanted: spec.clamp(0.0),
                // Heat off is always sent, whatever the machine says it is at.
                sent: (spec.channel != Channel::Heat).then(|| current.get(spec.channel)),
                sent_at: f64::NEG_INFINITY,
                unanswered: None,
                resends: 0,
            })
            .collect();
        Run {
            schedule: Schedule::new(settings, et, current.drum),
            lines,
            last_write: None,
            history: VecDeque::new(),
            progress: 0.0,
            finishing: false,
            stalled: false,
        }
    }

    pub fn start_c(&self) -> f64 {
        self.schedule.start_c
    }

    pub fn finish_c(&self) -> f64 {
        self.schedule.finish_c
    }

    pub fn eta_s(&self) -> Option<f64> {
        eta(&self.history, self.schedule.finish_c)
    }

    pub fn reading(&mut self, now: f64, et: f64) {
        self.history.push_back((now, et));
        while self.history.front().is_some_and(|&(t, _)| now - t > ETA_WINDOW_S) {
            self.history.pop_front();
        }
        let levels = self.schedule.values(et);
        self.progress = levels.progress;
        self.finishing = levels.done;
        for line in &mut self.lines {
            line.wanted = line.spec.clamp(match line.spec.channel {
                Channel::Air => levels.air,
                Channel::Drum => levels.drum,
                _ => 0.0,
            });
        }
    }

    /// The machine took a command, even if a newer one is already on its way.
    pub fn answered(&mut self, channel: Channel) {
        self.lines.iter_mut().filter(|l| l.spec.channel == channel).for_each(Line::answered);
    }

    /// At the finish temperature, with the machine reporting everything off.
    pub fn done(&self, confirmed: Controls) -> bool {
        self.finishing
            && self.lines.iter().all(|l| l.sent == Some(l.wanted) && same(confirmed.get(l.spec.channel), l.wanted))
    }

    /// The command to send now, if any. A control `held` by a safety rule is left to it.
    pub fn next_write(&mut self, now: f64, confirmed: Controls, held: &[Channel]) -> Option<(Channel, f64)> {
        for line in &mut self.lines {
            match line.sent {
                Some(sent) if same(confirmed.get(line.spec.channel), sent) => line.answered(),
                // Changed at the roaster after it was confirmed.
                Some(_) => {
                    line.unanswered.get_or_insert(now);
                }
                None => {}
            }
        }
        self.stalled = self.lines.iter().any(|l| l.resends >= RESENDS && l.overdue(now));
        if self.last_write.is_some_and(|at| now - at < SPACING_S) {
            return None;
        }
        let due = |l: &&mut Line| {
            !held.contains(&l.spec.channel)
                && (l.sent.is_none_or(|sent| (l.wanted - sent).abs() >= 1.0) || (l.overdue(now) && l.resends < RESENDS))
        };
        // Heat before anything; otherwise whichever has waited longest.
        let line = self.lines.iter_mut().filter(due).min_by(|a, b| {
            let rank = |l: &Line| if l.spec.channel == Channel::Heat { f64::NEG_INFINITY } else { l.sent_at };
            rank(a).total_cmp(&rank(b))
        })?;
        if line.overdue(now) {
            line.resends = line.resends.saturating_add(1);
            line.unanswered = Some(now);
        } else {
            line.unanswered.get_or_insert(now);
        }
        line.sent = Some(line.wanted);
        line.sent_at = now;
        self.last_write = Some(now);
        Some((line.spec.channel, line.wanted))
    }

    /// Tries again with whatever has gone unanswered.
    pub fn retry(&mut self) {
        for line in self.lines.iter_mut().filter(|l| l.unanswered.is_some()) {
            line.answered();
            line.sent = None;
        }
        self.stalled = false;
    }
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.5
}
