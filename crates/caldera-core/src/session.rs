//! The roast state machine (spec §4). Pure: every method takes the current time in seconds
//! from any monotonic clock and returns the side effects the caller must carry out.

use crate::maths::{phases, Phases, TP_RISE_C};
use crate::model::*;
use crate::quick;
use crate::rules::{active_rules, Action, Firing, Level, Rule, Scope};
use crate::settings::Settings;
use crate::tracker::{next_stage, Tracker};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use ts_rs::TS;

const STEADY_WINDOW_S: f64 = 60.0;
const STEADY_RANGE_C: f64 = 2.0;
/// If preheat never settles, the timeout counts from this long after it started.
const PREHEAT_SETTLE_LIMIT_S: f64 = 900.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Idle,
    Preheating,
    Roasting,
    Cooling,
}

/// One reading from a machine. Controls it has not reported are `None`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Reading {
    pub bt: f64,
    pub et: f64,
    pub heat: Option<f64>,
    pub air: Option<f64>,
    pub drum: Option<f64>,
    pub target: Option<f64>,
    pub cooling: Option<f64>,
}

impl Reading {
    pub fn control(&self, c: Channel) -> Option<f64> {
        match c {
            Channel::Heat => self.heat,
            Channel::Air => self.air,
            Channel::Drum => self.drum,
            Channel::Target => self.target,
            Channel::Cooling => self.cooling,
        }
    }

    pub fn set_control(&mut self, c: Channel, v: f64) {
        let slot = match c {
            Channel::Heat => &mut self.heat,
            Channel::Air => &mut self.air,
            Channel::Drum => &mut self.drum,
            Channel::Target => &mut self.target,
            Channel::Cooling => &mut self.cooling,
        };
        *slot = Some(v);
    }
}

/// Something to tell the user. The UI words it, so temperatures can follow the chosen unit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Notice {
    TurningPoint {
        t: f64,
        bt: f64,
    },
    /// The user marked a stage, `t` seconds into the roast.
    Marked {
        event: EventType,
        t: f64,
        bt: Option<f64>,
    },
    RuleFired {
        rule: Rule,
    },
    Alert {
        message: String,
        level: Level,
    },
    PreheatReady {
        target: f64,
    },
    PreheatTimedOut,
    QuickApplied {
        command: String,
    },
    WriteFailed {
        channel: Channel,
    },
    NotConnected,
    Saved {
        batch: u32,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Write { channel: Channel, value: f64 },
    Notice(Notice),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    pub profile_id: Option<String>,
    /// The profile's reference roast, recorded in the roast file.
    pub reference_roast_id: Option<String>,
    pub coffee: String,
    pub green_weight_g: f64,
}

#[derive(Debug, Clone)]
struct Preheat {
    started: f64,
    start_bt: Option<f64>,
    ready_at: Option<f64>,
    history: VecDeque<(f64, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PreheatView {
    pub ready: bool,
    pub eta_s: Option<f64>,
    /// 0..1 of the way from the starting temperature to the target.
    pub progress: f64,
    pub target: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RuleState {
    AlwaysOn,
    Off,
    Armed,
    Ran { t: f64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct RuleStatus {
    pub rule: Rule,
    pub status: RuleState,
}

/// Everything the Roast screen shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    pub phase: Phase,
    pub connected: bool,
    pub bt: Option<f64>,
    pub et: Option<f64>,
    pub ror: Option<f64>,
    pub controls: Controls,
    /// Seconds since charge; frozen at drop.
    pub t: f64,
    pub cooling_s: f64,
    pub events: Vec<Event>,
    pub phases: Phases,
    pub next_stage: Option<EventType>,
    pub can_undo: bool,
    pub setup: Setup,
    pub preheat: Option<PreheatView>,
    pub rules: Vec<RuleStatus>,
    pub roasted_weight_g: Option<f64>,
    pub notes: String,
}

#[derive(Debug, Clone)]
pub struct Session {
    specs: Vec<ControlSpec>,
    settings: Settings,
    rules: Vec<Rule>,
    phase: Phase,
    connected: bool,
    live: Option<(f64, f64)>,
    /// Last values the machine reported.
    confirmed: Controls,
    /// Values written but not yet read back.
    pending: BTreeMap<Channel, f64>,
    setup: Setup,
    tracker: Tracker,
    /// Holds safety-rule state outside a roast.
    standby: Tracker,
    charged_at: f64,
    dropped_at: f64,
    preheat: Option<Preheat>,
    roasted_weight_g: Option<f64>,
    notes: String,
}

impl Session {
    pub fn new(specs: Vec<ControlSpec>, settings: Settings, rules: Vec<Rule>) -> Self {
        let setup = Setup {
            profile_id: None,
            reference_roast_id: None,
            coffee: String::new(),
            green_weight_g: settings.batch_g,
        };
        Session {
            specs,
            settings,
            rules,
            phase: Phase::Idle,
            connected: false,
            live: None,
            confirmed: Controls::default(),
            pending: BTreeMap::new(),
            setup,
            tracker: Tracker::default(),
            standby: Tracker::default(),
            charged_at: 0.0,
            dropped_at: 0.0,
            preheat: None,
            roasted_weight_g: None,
            notes: String::new(),
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn setup(&self) -> &Setup {
        &self.setup
    }

    pub fn samples(&self) -> &[Sample] {
        &self.tracker.samples
    }

    pub fn ror_series(&self) -> Vec<crate::maths::RorPoint> {
        self.tracker.ror(self.settings.ror_window_s)
    }

    /// The values shown on the control rows.
    pub fn controls(&self) -> Controls {
        let mut c = self.confirmed;
        for (&channel, &v) in &self.pending {
            c.set(channel, v);
        }
        c
    }

    pub fn set_rules(&mut self, rules: Vec<Rule>) {
        self.rules = rules;
    }

    pub fn set_settings(&mut self, settings: Settings) {
        if self.phase == Phase::Idle && settings.batch_g != self.settings.batch_g {
            self.setup.green_weight_g = settings.batch_g;
        }
        self.settings = settings;
    }

    pub fn set_specs(&mut self, specs: Vec<ControlSpec>) {
        self.specs = specs;
    }

    pub fn set_setup(&mut self, setup: Setup) {
        self.setup = setup;
    }

    pub fn set_roasted_weight(&mut self, g: Option<f64>) {
        self.roasted_weight_g = g;
    }

    pub fn set_notes(&mut self, notes: String) {
        self.notes = notes;
    }

    // ----- machine input -----

    pub fn on_connection(&mut self, connected: bool) {
        self.connected = connected;
        if !connected {
            self.live = None;
            self.pending.clear();
            // Machines may not report this one back, and "off" is the safer thing to assume.
            self.confirmed.cooling = 0.0;
        }
    }

    pub fn on_reading(&mut self, now: f64, r: Reading) -> Vec<Effect> {
        self.connected = true;
        self.live = Some((r.bt, r.et));
        for c in Channel::ALL {
            if let Some(v) = r.control(c) {
                self.confirmed.set(c, v);
            }
        }
        let mut out = Vec::new();
        match self.phase {
            Phase::Idle => self.evaluate_standby(&mut out),
            Phase::Preheating => {
                self.watch_preheat(now, r.bt, &mut out);
                self.evaluate_standby(&mut out);
                self.check_preheat_timeout(now, &mut out);
            }
            Phase::Roasting => self.record(now, r, &mut out),
            Phase::Cooling => self.evaluate(Scope::Cooling, None, self.dropped_at - self.charged_at, &mut out),
        }
        out
    }

    pub fn on_tick(&mut self, now: f64) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.phase == Phase::Preheating {
            self.check_preheat_timeout(now, &mut out);
        }
        out
    }

    pub fn write_confirmed(&mut self, channel: Channel, value: f64) {
        self.confirmed.set(channel, value);
        if self.pending.get(&channel) == Some(&value) {
            self.pending.remove(&channel);
        }
    }

    /// The control falls back to the last value the machine reported.
    pub fn write_failed(&mut self, channel: Channel, value: f64) -> Vec<Effect> {
        // A newer write to the same control is still in flight; let that one decide.
        if self.pending.get(&channel) != Some(&value) {
            return Vec::new();
        }
        self.pending.remove(&channel);
        vec![Effect::Notice(Notice::WriteFailed { channel })]
    }

    // ----- user intents -----

    pub fn charge(&mut self, now: f64) -> Vec<Effect> {
        if !matches!(self.phase, Phase::Idle | Phase::Preheating) {
            return Vec::new();
        }
        self.phase = Phase::Roasting;
        self.preheat = None;
        self.tracker = Tracker::default();
        self.charged_at = now;
        self.roasted_weight_g = None;
        self.notes = String::new();
        if let Some((bt, et)) = self.live {
            self.push_sample(0.0, bt, et);
        }
        let mut out = Vec::new();
        self.mark(EventType::Charge, 0.0, Scope::Roasting, &mut out);
        out
    }

    /// The large button and the space bar.
    pub fn next_stage(&mut self, now: f64) -> Vec<Effect> {
        match self.phase {
            Phase::Idle | Phase::Preheating => self.charge(now),
            Phase::Roasting => match next_stage(self.tracker.last_manual()) {
                EventType::Drop => self.drop_beans(now),
                kind => {
                    let mut out = Vec::new();
                    self.mark(kind, now - self.charged_at, Scope::Roasting, &mut out);
                    out
                }
            },
            Phase::Cooling => Vec::new(),
        }
    }

    pub fn drop_beans(&mut self, now: f64) -> Vec<Effect> {
        if self.phase != Phase::Roasting {
            return Vec::new();
        }
        self.phase = Phase::Cooling;
        self.dropped_at = now;
        let mut out = Vec::new();
        self.mark(EventType::Drop, now - self.charged_at, Scope::Cooling, &mut out);
        out
    }

    pub fn undo(&mut self) {
        if self.phase != Phase::Roasting {
            return;
        }
        if let Some(mistake) = self.tracker.undo() {
            // Its rules run again when the stage is marked for real. Values already sent stay.
            for rule in self.rules.iter().filter(|r| r.trigger.waits_for(mistake.kind)) {
                self.tracker.engine.forget(&rule.id);
            }
        }
    }

    pub fn toggle_preheat(&mut self, now: f64) -> Vec<Effect> {
        let mut out = Vec::new();
        match self.phase {
            Phase::Idle if !self.connected => out.push(Effect::Notice(Notice::NotConnected)),
            Phase::Idle => {
                self.phase = Phase::Preheating;
                self.preheat = Some(Preheat {
                    started: now,
                    start_bt: self.live.map(|l| l.0),
                    ready_at: None,
                    history: VecDeque::new(),
                });
                let p = self.settings.preheat;
                // Heat goes last, so the fan and drum are already turning.
                for c in [Channel::Target, Channel::Air, Channel::Drum, Channel::Heat] {
                    self.write(c, p.get(c), &mut out);
                }
            }
            Phase::Preheating => self.stop_preheat(&mut out),
            _ => {}
        }
        out
    }

    /// A change made by hand, from a control row.
    pub fn set_control(&mut self, channel: Channel, value: f64) -> Vec<Effect> {
        let mut out = Vec::new();
        if !self.connected {
            out.push(Effect::Notice(Notice::NotConnected));
        } else {
            self.write(channel, value, &mut out);
        }
        out
    }

    pub fn quick(&mut self, command: &str) -> Vec<Effect> {
        let settings = quick::parse(command, &self.specs, self.settings.unit);
        if settings.is_empty() {
            return Vec::new();
        }
        if !self.connected {
            return vec![Effect::Notice(Notice::NotConnected)];
        }
        let mut out = Vec::new();
        for s in settings {
            self.write(s.channel, s.value, &mut out);
        }
        out.push(Effect::Notice(Notice::QuickApplied { command: command.to_string() }));
        out
    }

    pub fn cool_down(&mut self) -> Vec<Effect> {
        let mut out = Vec::new();
        if !self.connected {
            out.push(Effect::Notice(Notice::NotConnected));
            return out;
        }
        let cooling = [(Channel::Heat, 0.0), (Channel::Air, 100.0), (Channel::Drum, 100.0), (Channel::Cooling, 1.0)];
        for (c, v) in cooling {
            self.write(c, v, &mut out);
        }
        out
    }

    // ----- finishing -----

    /// The finished roast, or `None` outside cooling.
    pub fn finish(&self, id: String, batch: u32, started_at: String, machine: MachineRef) -> Option<Roast> {
        (self.phase == Phase::Cooling).then(|| self.roast_so_far(id, batch, started_at, machine))
    }

    /// Used for autosave while the roast is still running.
    pub fn roast_so_far(&self, id: String, batch: u32, started_at: String, machine: MachineRef) -> Roast {
        Roast {
            format: ROAST_FORMAT.into(),
            version: ROAST_VERSION,
            id,
            batch,
            started_at,
            machine,
            coffee: self.setup.coffee.clone(),
            green_weight_g: self.setup.green_weight_g,
            roasted_weight_g: self.roasted_weight_g,
            profile_id: self.setup.profile_id.clone(),
            reference_roast_id: self.setup.reference_roast_id.clone(),
            units: Units::default(),
            events: self.tracker.events.clone(),
            automations_run: self.tracker.automations_run.clone(),
            samples: self.tracker.samples.clone(),
            notes: self.notes.clone(),
        }
    }

    /// Brings an autosaved roast back so it can be saved or discarded.
    pub fn restore(&mut self, now: f64, roast: Roast) {
        let end =
            roast.event(EventType::Drop).map(|e| e.t).or_else(|| roast.samples.last().map(|s| s.t)).unwrap_or(0.0);
        self.phase = Phase::Cooling;
        self.preheat = None;
        self.charged_at = now - end;
        self.dropped_at = now;
        self.setup = Setup {
            profile_id: roast.profile_id,
            reference_roast_id: roast.reference_roast_id,
            coffee: roast.coffee,
            green_weight_g: roast.green_weight_g,
        };
        self.roasted_weight_g = roast.roasted_weight_g;
        self.notes = roast.notes;
        self.tracker = Tracker {
            samples: roast.samples,
            events: roast.events,
            automations_run: roast.automations_run,
            ..Tracker::default()
        };
        self.tracker.update_turning_point();
    }

    /// Back to idle after saving or discarding.
    pub fn reset(&mut self) {
        self.phase = Phase::Idle;
        self.tracker = Tracker::default();
        self.standby = Tracker::default();
        self.preheat = None;
        self.roasted_weight_g = None;
        self.notes = String::new();
        self.setup.green_weight_g = self.settings.batch_g;
    }

    // ----- view -----

    pub fn view(&self, now: f64) -> SessionView {
        let t = match self.phase {
            Phase::Roasting => now - self.charged_at,
            Phase::Cooling => self.dropped_at - self.charged_at,
            _ => 0.0,
        };
        let recording = matches!(self.phase, Phase::Roasting | Phase::Cooling);
        let events = if recording { self.tracker.events.clone() } else { Vec::new() };
        let profile = self.setup.profile_id.as_deref();
        let rules = [Some(crate::rules::SET_SAFETY), Some(crate::rules::SET_ALWAYS), profile]
            .iter()
            .flatten()
            .flat_map(|set| self.rules.iter().filter(move |r| r.set == *set))
            .map(|rule| {
                let fired = recording.then(|| self.tracker.engine.fired_at(&rule.id)).flatten();
                let status = if rule.is_safety() {
                    RuleState::AlwaysOn
                } else if !rule.enabled {
                    RuleState::Off
                } else {
                    fired.map_or(RuleState::Armed, |t| RuleState::Ran { t })
                };
                RuleStatus { rule: rule.clone(), status }
            })
            .collect();
        SessionView {
            phase: self.phase,
            connected: self.connected,
            bt: self.live.map(|l| l.0),
            et: self.live.map(|l| l.1),
            ror: if self.phase == Phase::Roasting && self.connected {
                self.ror_series().last().map(|p| p.v)
            } else {
                None
            },
            controls: self.controls(),
            t,
            cooling_s: if self.phase == Phase::Cooling { now - self.dropped_at } else { 0.0 },
            phases: phases(&events, t),
            next_stage: match self.phase {
                Phase::Idle | Phase::Preheating => Some(EventType::Charge),
                Phase::Roasting => Some(next_stage(self.tracker.last_manual())),
                Phase::Cooling => None,
            },
            can_undo: self.phase == Phase::Roasting && events.iter().any(|e| !e.auto && e.kind != EventType::Charge),
            events,
            setup: self.setup.clone(),
            preheat: self.preheat_view(),
            rules,
            roasted_weight_g: self.roasted_weight_g,
            notes: self.notes.clone(),
        }
    }

    fn preheat_view(&self) -> Option<PreheatView> {
        let p = self.preheat.as_ref()?;
        let target = self.settings.preheat.target;
        let ready = p.ready_at.is_some();
        let bt = self.live.map(|l| l.0);
        let progress = match (p.start_bt, bt) {
            _ if ready => 1.0,
            (Some(start), Some(bt)) if target > start => ((bt - start) / (target - start)).clamp(0.0, 1.0),
            _ => 0.0,
        };
        // Heating rate over the last 30 s.
        let eta_s = p.history.back().and_then(|&(now, bt)| {
            let &(then, was) = p.history.iter().find(|&&(at, _)| now - at <= 30.0)?;
            let rate = (bt - was) / (now - then);
            (!ready && now - then >= 10.0 && rate > 0.05 && bt < target).then(|| (target - bt) / rate)
        });
        Some(PreheatView { ready, eta_s, progress, target })
    }

    // ----- internals -----

    fn write(&mut self, channel: Channel, value: f64, out: &mut Vec<Effect>) {
        let Some(spec) = self.specs.iter().find(|s| s.channel == channel) else {
            return;
        };
        let value = spec.clamp(value);
        self.pending.insert(channel, value);
        out.push(Effect::Write { channel, value });
    }

    fn stop_preheat(&mut self, out: &mut Vec<Effect>) {
        self.phase = Phase::Idle;
        self.preheat = None;
        if self.connected {
            for c in [Channel::Heat, Channel::Air, Channel::Drum] {
                self.write(c, 0.0, out);
            }
        }
    }

    fn watch_preheat(&mut self, now: f64, bt: f64, out: &mut Vec<Effect>) {
        let notify = self.settings.preheat_notify;
        let target = self.settings.preheat.target;
        let Some(p) = self.preheat.as_mut() else { return };
        let start_bt = *p.start_bt.get_or_insert(bt);
        p.history.push_back((now, bt));
        // Keep one point at or just before the window's start.
        while p.history.len() > 2 && p.history[1].0 <= now - STEADY_WINDOW_S {
            p.history.pop_front();
        }
        if p.ready_at.is_some() || now - p.history[0].0 < STEADY_WINDOW_S {
            return;
        }
        let (lo, hi) = p.history.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &(_, v)| (lo.min(v), hi.max(v)));
        let warmed = bt >= target - 15.0 || bt - start_bt >= 30.0;
        if hi - lo <= STEADY_RANGE_C && warmed {
            p.ready_at = Some(now);
            if notify {
                out.push(Effect::Notice(Notice::PreheatReady { target }));
            }
        }
    }

    /// Only while connected: switching off is meaningless if the command cannot arrive.
    fn check_preheat_timeout(&mut self, now: f64, out: &mut Vec<Effect>) {
        let (Some(p), Some(minutes), true) = (&self.preheat, self.settings.preheat_timeout_min, self.connected) else {
            return;
        };
        let from = p.ready_at.unwrap_or(p.started + PREHEAT_SETTLE_LIMIT_S);
        if now - from >= f64::from(minutes) * 60.0 {
            self.stop_preheat(out);
            out.push(Effect::Notice(Notice::PreheatTimedOut));
        }
    }

    fn push_sample(&mut self, t: f64, bt: f64, et: f64) {
        let c = self.controls();
        self.tracker.push_sample(Sample {
            t: (t * 100.0).round() / 100.0,
            bt,
            et,
            heat: c.heat,
            air: c.air,
            drum: c.drum,
            target: c.target,
        });
    }

    fn record(&mut self, now: f64, r: Reading, out: &mut Vec<Effect>) {
        let t = now - self.charged_at;
        self.push_sample(t, r.bt, r.et);
        if let Some(tp) = self.tracker.update_turning_point() {
            // A cold charge has no dip, so there is nothing to put a marker on.
            let dipped = self.tracker.samples.first().is_some_and(|first| first.bt - tp.bt >= TP_RISE_C);
            if self.settings.auto_tp && dipped {
                self.tracker.add_event(Event { kind: EventType::Tp, t: tp.t, bt: Some(tp.bt), auto: true });
                out.push(Effect::Notice(Notice::TurningPoint { t: tp.t, bt: tp.bt }));
            }
            self.evaluate(Scope::Roasting, Some(EventType::Tp), t, out);
        }
        self.evaluate(Scope::Roasting, None, t, out);
    }

    fn mark(&mut self, kind: EventType, t: f64, scope: Scope, out: &mut Vec<Effect>) {
        let t = (t * 10.0).round() / 10.0;
        let bt = self.live.map(|l| l.0);
        self.tracker.add_event(Event { kind, t, bt, auto: false });
        out.push(Effect::Notice(Notice::Marked { event: kind, t, bt }));
        self.evaluate(scope, Some(kind), t, out);
    }

    fn evaluate(&mut self, scope: Scope, cause: Option<EventType>, t: f64, out: &mut Vec<Effect>) {
        let rules = active_rules(&self.rules, self.setup.profile_id.as_deref());
        let firings = self.tracker.evaluate(&rules, scope, cause, t, self.live, self.settings.ror_window_s);
        self.apply(firings, out);
    }

    fn evaluate_standby(&mut self, out: &mut Vec<Effect>) {
        let rules = active_rules(&self.rules, self.setup.profile_id.as_deref());
        let firings =
            self.standby.evaluate(&rules, Scope::SafetyOnly, None, 0.0, self.live, self.settings.ror_window_s);
        self.apply(firings, out);
    }

    fn apply(&mut self, firings: Vec<Firing>, out: &mut Vec<Effect>) {
        // Later actions win when two rules set the same control in one evaluation.
        let mut writes: Vec<(Channel, f64)> = Vec::new();
        for firing in firings {
            let mut alerted = false;
            for action in &firing.rule.actions {
                match action {
                    Action::Set { channel, value } => {
                        writes.retain(|w| w.0 != *channel);
                        writes.push((*channel, *value));
                    }
                    Action::Alert { message, level } => {
                        alerted = true;
                        out.push(Effect::Notice(Notice::Alert { message: message.clone(), level: *level }));
                    }
                }
            }
            if !alerted {
                out.push(Effect::Notice(Notice::RuleFired { rule: firing.rule }));
            }
        }
        if self.connected {
            for (channel, value) in writes {
                self.write(channel, value, out);
            }
        } else if !writes.is_empty() {
            out.push(Effect::Notice(Notice::NotConnected));
        }
    }
}
