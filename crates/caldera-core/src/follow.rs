//! Running a profile: spotting the beans going in, the Auto heat controller, and the state of a
//! followed roast. The session decides what to send; nothing here does I/O.

pub use crate::model::Held;
use crate::model::{Channel, EventType, FollowLog, FollowMode, PausedSpan, Segment};
use crate::profile::{planned_time, value_at, Curve, Profile, StepValue};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::fmt::Debug;
use ts_rs::TS;

/// A false alarm is one where the bean temperature comes back to within this of where it was...
pub const RECOVERY_C: f64 = 3.0;
/// ...within this long of the charge.
pub const RECOVERY_S: f64 = 20.0;
/// Charge is only looked for when the drum is within this of the profile's charge temperature,
/// so that a probe cooling for another reason cannot start the heater.
pub const CHARGE_WINDOW_C: f64 = 20.0;
/// A fall this small is noise, not the start of the drop.
const NOISE_C: f64 = 0.5;
pub const DROP_REPEAT_S: f64 = 60.0;

// ----- charge detection -----

/// One reading taken before charge.
#[derive(Debug, Clone, Copy)]
pub struct Recent {
    pub now: f64,
    pub bt: f64,
    pub et: f64,
}

/// The last readings before charge, so the roast can start from when the fall began.
#[derive(Debug, Default)]
pub struct ChargeDetector {
    readings: VecDeque<Recent>,
}

impl ChargeDetector {
    const KEPT_S: f64 = 30.0;

    pub fn clear(&mut self) {
        self.readings.clear();
    }

    pub fn push(&mut self, r: Recent) {
        self.readings.push_back(r);
        while self.readings.front().is_some_and(|first| r.now - first.now > Self::KEPT_S) {
            self.readings.pop_front();
        }
    }

    /// Has the bean temperature fallen by `drop_c` within `within_s`? If so, the readings from
    /// the last one before the fall began, which is when the beans went in.
    pub fn detect(&self, drop_c: f64, within_s: f64) -> Option<Vec<Recent>> {
        let latest = *self.readings.back()?;
        let window: Vec<usize> =
            (0..self.readings.len()).filter(|&i| latest.now - self.readings[i].now <= within_s).collect();
        let peak = window.iter().map(|&i| self.readings[i].bt).fold(f64::MIN, f64::max);
        if peak - latest.bt < drop_c {
            return None;
        }
        let from = window.into_iter().rev().find(|&i| self.readings[i].bt >= peak - NOISE_C)?;
        Some(self.readings.range(from..).copied().collect())
    }
}

// ----- Auto heat -----

pub struct HeatInput<'a> {
    pub curve: &'a Curve,
    /// Seconds since charge.
    pub t: f64,
    pub bt: f64,
    /// The measured rate of rise, °C per minute, once there is one.
    pub ror: Option<f64>,
    /// What the driven control is set to now.
    pub current: f64,
    pub max_heat: f64,
}

/// Keeps the beans on the curve by driving one control. Driving the machine's Target along the
/// curve instead of its Heat would be another implementation of this.
pub trait AutoHeat: Debug + Send {
    fn channel(&self) -> Channel;
    /// The next value for that control.
    fn drive(&mut self, input: &HeatInput) -> f64;
}

/// Drives Heat %: a level estimated from the rise the curve needs, corrected by how far off the
/// curve the beans will be shortly. The gains are a first estimate and have not been tuned on a
/// real roaster.
#[derive(Debug, Default)]
pub struct HeatPercent {
    integral: f64,
    last: Option<(f64, f64)>,
}

impl HeatPercent {
    /// The probe lags, so reacting to now would overshoot.
    const AHEAD_S: f64 = 20.0;
    const FF_WINDOW_S: f64 = 30.0;
    const BASE: f64 = 50.0;
    const PER_ROR: f64 = 0.8;
    const KP: f64 = 3.0;
    const KI: f64 = 0.05;
    const INTEGRAL_LIMIT: f64 = 25.0;
    pub const MAX_CHANGE_PER_S: f64 = 10.0;
}

impl AutoHeat for HeatPercent {
    fn channel(&self) -> Channel {
        Channel::Heat
    }

    fn drive(&mut self, i: &HeatInput) -> f64 {
        let (last_t, last) = self.last.unwrap_or((i.t - 1.0, i.current));
        let dt = (i.t - last_t).clamp(0.0, 5.0);
        let needed = (i.curve.at(i.t + Self::FF_WINDOW_S) - i.curve.at(i.t)) * (60.0 / Self::FF_WINDOW_S);
        let rate = i.ror.unwrap_or_else(|| i.curve.ror(i.t));
        let ahead = i.bt + rate * Self::AHEAD_S / 60.0;
        let error = i.curve.at(i.t + Self::AHEAD_S) - ahead;
        let integral = self.integral + Self::KI * (i.curve.at(i.t) - i.bt) * dt;
        let wanted = Self::BASE + Self::PER_ROR * needed + Self::KP * error + integral;
        // Not integrated while the heater is already at its limit.
        if (0.0..=i.max_heat).contains(&wanted) {
            self.integral = integral.clamp(-Self::INTEGRAL_LIMIT, Self::INTEGRAL_LIMIT);
        }
        let step = Self::MAX_CHANGE_PER_S * dt;
        let next = wanted.clamp(last - step, last + step).clamp(0.0, i.max_heat);
        self.last = Some((i.t, next));
        next.round()
    }
}

// ----- a followed roast -----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum DropReason {
    Bean,
    Time,
}

#[derive(Debug, Clone, Copy)]
pub struct DropDue {
    pub reason: DropReason,
    pub alerted_at: f64,
}

/// Where the stages come in a roast.
fn stage_rank(kind: EventType) -> u8 {
    match kind {
        EventType::Charge => 0,
        EventType::Tp => 1,
        EventType::DryEnd => 2,
        EventType::FcStart => 3,
        EventType::ScStart => 4,
        EventType::Drop => 5,
    }
}

/// The profile being run, as it was at charge: editing the file does not change this roast.
#[derive(Debug)]
pub struct Follow {
    pub profile: Profile,
    pub curve: Curve,
    pub mode: FollowMode,
    pub paused: BTreeSet<Channel>,
    pub auto: Box<dyn AutoHeat>,
    pub drop_due: Option<DropDue>,
    /// Stages the user has undone, with the controls as they were just before each was marked.
    /// Nothing marks them but the user, and the controls stay as they were until then.
    pub waiting: Vec<(EventType, Held)>,
}

impl Follow {
    pub fn new(profile: Profile) -> Option<Follow> {
        let curve = Curve::new(&profile.followable()?.0.points);
        Some(Follow {
            profile,
            curve,
            mode: FollowMode::Following,
            paused: BTreeSet::new(),
            auto: Box::new(HeatPercent::default()),
            drop_due: None,
            waiting: Vec::new(),
        })
    }

    /// Is the plan setting this control right now?
    pub fn drives(&self, channel: Channel) -> bool {
        self.mode == FollowMode::Following
            && crate::profile::PLANNED.contains(&channel)
            && !self.paused.contains(&channel)
    }

    /// What one control should be: held where it was while a stage waits, otherwise the plan's.
    pub fn wanted(&self, channel: Channel, t: f64, happened: &HashMap<EventType, f64>) -> Option<StepValue> {
        match self.holding(channel) {
            Some(v) => Some(StepValue::Percent(v)),
            None => self.plan_value(channel, t, happened),
        }
    }

    /// The value the earliest waiting stage holds a control at. `None` leaves it to the plan.
    pub fn holding(&self, channel: Channel) -> Option<f64> {
        let (_, held) = self.waiting.iter().min_by_key(|(kind, _)| stage_rank(*kind))?;
        match channel {
            Channel::Heat => held.heat,
            Channel::Air => held.air,
            Channel::Drum => held.drum,
            Channel::Target | Channel::Cooling => None,
        }
    }

    /// Is this stage, or an earlier one, waiting for the user? Then it is not marked by itself.
    pub fn blocks(&self, kind: EventType) -> bool {
        self.waiting.iter().any(|(k, _)| stage_rank(*k) <= stage_rank(kind))
    }

    pub fn wait_for(&mut self, kind: EventType, held: Held) {
        self.waiting.retain(|(k, _)| *k != kind);
        self.waiting.push((kind, held));
    }

    /// The user marked `kind`: it, and any earlier stage still waiting, are over. Returns them.
    pub fn marked(&mut self, kind: EventType) -> Vec<EventType> {
        let (over, still): (Vec<_>, Vec<_>) =
            self.waiting.drain(..).partition(|(k, _)| stage_rank(*k) <= stage_rank(kind));
        self.waiting = still;
        over.into_iter().map(|(k, _)| k).collect()
    }

    /// What the plan asks of one control. Stages that have happened use their actual time. One
    /// that has not is at its planned time, or still to come if that has passed, so that a ramp
    /// towards it holds its end value until it happens.
    pub fn plan_value(&self, channel: Channel, t: f64, happened: &HashMap<EventType, f64>) -> Option<StepValue> {
        let (spec, plan) = self.profile.followable()?;
        let stage = |event| {
            if event == EventType::Charge {
                return Some(0.0);
            }
            happened.get(&event).copied().or_else(|| planned_time(&spec.points, event).map(|p| p.max(t + 0.001)))
        };
        value_at(plan.steps(channel), &stage, t)
    }
}

/// Keeps the record of when the roast was following and what was paused.
impl FollowLog {
    pub fn mode(&mut self, t: f64, mode: FollowMode) {
        self.end_segment(t);
        self.segments.push(Segment { from: t, to: None, mode });
    }

    pub fn end_segment(&mut self, t: f64) {
        if let Some(open) = self.segments.last_mut().filter(|s| s.to.is_none()) {
            open.to = Some(t);
        }
    }

    pub fn pause(&mut self, t: f64, channel: Channel) {
        self.paused_channels.push(PausedSpan { channel, from: t, to: None });
    }

    pub fn resume(&mut self, t: f64, channel: Channel) {
        for span in self.paused_channels.iter_mut().filter(|p| p.channel == channel && p.to.is_none()) {
            span.to = Some(t);
        }
    }

    pub fn close(&mut self, t: f64) {
        self.end_segment(t);
        for span in self.paused_channels.iter_mut().filter(|p| p.to.is_none()) {
            span.to = Some(t);
        }
    }
}
