//! The roast state machine. Pure: every method takes the current time in seconds
//! from any monotonic clock and returns the side effects the caller must carry out.

use crate::cooldown;
use crate::follow::{
    ChargeDetector, DropDue, DropReason, Follow, HeatInput, HeatPercent, Held, Recent, CHARGE_WINDOW_C, DROP_REPEAT_S,
    RECOVERY_C, RECOVERY_S,
};
use crate::maths::{phases, Phases, TP_RISE_C};
use crate::model::*;
use crate::profile::{Profile, Role, StepValue, PLANNED};
use crate::quick;
use crate::rules::{active_rules, Action, Firing, Level, Rule, Scope};
use crate::settings::Settings;
use crate::thermal::{self, Drift, DriftWatch, PreCharge, Readiness, Reference};
use crate::tracker::{next_stage, Tracker};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use ts_rs::TS;

const STEADY_WINDOW_S: f64 = 60.0;
const STEADY_RANGE_C: f64 = 2.0;
/// This close to the preheat target counts as being at it: a bean probe wanders a degree or two
/// either side while the roaster holds.
const AT_TARGET_C: f64 = 3.0;
/// If preheat never settles, the timeout counts from this long after it started.
const PREHEAT_SETTLE_LIMIT_S: f64 = 900.0;
/// While following, the target is kept this far above the profile's drop temperature, because
/// some machines stop heating at it.
const TARGET_HEADROOM_C: f64 = 10.0;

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
        auto: bool,
        estimated: bool,
    },
    FollowStarted {
        profile: String,
        /// The beans were spotted going in, rather than Charge pressed.
        detected: bool,
    },
    /// The temperature came straight back, so it was not a charge.
    ChargeCancelled,
    /// The roaster was lost, so the profile stopped until asked to follow again.
    FollowStopped,
    ControlPaused {
        channel: Channel,
    },
    DropDue {
        t: f64,
        bt: f64,
        reason: DropReason,
    },
    RuleFired {
        rule: Rule,
    },
    /// A stage was undone, but automations had already run for it, and what they set stays.
    UndoneKeptRules {
        event: EventType,
        /// The names of those automations.
        rules: Vec<String>,
    },
    Alert {
        message: String,
        level: Level,
    },
    PreheatReady {
        target: f64,
    },
    PreheatTimedOut,
    /// Charge was pressed before the machine was ready, so this roast may not repeat.
    ChargedEarly {
        waiting: Readiness,
    },
    /// A followed roast is off its reference.
    Drifting {
        drift: Drift,
    },
    CooldownStarted,
    /// Stop cooling was pressed; Air and Drum are where they were.
    CooldownStopped {
        air: f64,
        drum: f64,
    },
    /// A change made by hand ended the cool down.
    CooldownInterrupted {
        channel: Channel,
    },
    CooldownDone,
    CooldownStalled,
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
    /// Follow the profile's curve and plan, rather than only showing it.
    #[serde(default = "yes")]
    pub follow: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone)]
struct Preheat {
    started: f64,
    start_bt: Option<f64>,
    /// When the bean probe first settled. The timeout counts from here.
    settled_at: Option<f64>,
    history: VecDeque<(f64, f64)>,
    /// When the bean probe first got to the target.
    at_target_since: Option<f64>,
    /// Taken off the target, for a batch after the first.
    offset_c: f64,
    readiness: Readiness,
    announced: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PreheatView {
    /// Ready to charge. It can stop being true again.
    pub ready: bool,
    pub readiness: Readiness,
    /// The air temperature the reference roast was charged at, when there is one to match.
    pub air_target: Option<f64>,
    pub offset_c: f64,
    pub batch_in_session: u32,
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

/// What the plan is doing with one control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ControlMode {
    Auto,
    Plan,
    Paused,
    Manual,
    /// A safety rule is holding it.
    Safety,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct ControlState {
    pub channel: Channel,
    pub mode: ControlMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DropView {
    /// Why it is due now; `None` if it is not yet.
    pub due: Option<DropReason>,
    pub remaining_s: f64,
    pub progress: f64,
    pub t: f64,
    pub bt: f64,
}

/// The machine being cooled.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CooldownView {
    pub start_c: f64,
    pub finish_c: f64,
    /// 0..1 of the way from the starting air temperature to the finish.
    pub progress: f64,
    pub eta_s: Option<f64>,
    /// The roaster is not reporting back what it was sent.
    pub stalled: bool,
}

/// A roast that is following a profile, or was until it was taken over.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FollowView {
    pub mode: FollowMode,
    pub profile_id: String,
    pub name: String,
    pub tolerance_c: f64,
    /// Bean temperature less the curve's at this moment.
    pub deviation: Option<f64>,
    pub controls: Vec<ControlState>,
    pub drop: DropView,
    pub dry_t: f64,
    pub dry_bt: f64,
    pub fc_t: f64,
    pub fc_bt: f64,
    /// Stages the user undid: not marked until they do it, the controls held as they were.
    pub waiting: Vec<EventType>,
    /// The latest warning that this roast is off its reference.
    pub drift: Option<Drift>,
}

/// A profile selected and waiting for the beans.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArmedView {
    pub profile_id: String,
    pub name: String,
    pub charge_bt: f64,
    pub tolerance_c: f64,
    /// Charge is detected: the profile asks for it and the roaster is preheating.
    pub detect: bool,
    pub auto_detect: bool,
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
    pub armed: Option<ArmedView>,
    pub follow: Option<FollowView>,
    /// Connected, idle enough and above the temperature that counts as hot.
    pub hot: bool,
    /// The machine is warm enough for a cool down to do anything.
    pub can_cool_down: bool,
    pub cooldown: Option<CooldownView>,
}

/// An automatic charge that may yet turn out to be a false alarm.
#[derive(Debug)]
struct Unproven {
    bt_before: f64,
    preheat: Option<Preheat>,
}

#[derive(Debug)]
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
    /// The selected profile.
    profile: Option<Profile>,
    /// The saved profile selected at charge, and its version then.
    charged_profile: Option<(String, u32)>,
    /// The profile this roast is following.
    follow: Option<Follow>,
    follow_log: FollowLog,
    undone: Vec<UndoneMark>,
    charge_detected: Option<ChargeSource>,
    detector: ChargeDetector,
    unproven: Option<Unproven>,
    /// Cooling the machine, alongside whatever phase the roast is in.
    cooldown: Option<cooldown::Run>,
    /// The last few minutes of readings, whatever the phase.
    before: thermal::History,
    /// The selected profile's reference roast.
    reference: Option<Reference>,
    /// When beans last came out, and how many batches this session had made by then.
    last_drop: Option<(f64, u32)>,
    pre_charge: Option<PreCharge>,
    drift_watch: DriftWatch,
    drift: Option<Drift>,
}

impl Session {
    pub fn new(specs: Vec<ControlSpec>, settings: Settings, rules: Vec<Rule>) -> Self {
        let setup = Setup {
            profile_id: None,
            reference_roast_id: None,
            coffee: String::new(),
            green_weight_g: settings.batch_g,
            follow: true,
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
            profile: None,
            charged_profile: None,
            follow: None,
            follow_log: FollowLog::default(),
            undone: Vec::new(),
            charge_detected: None,
            detector: ChargeDetector::default(),
            unproven: None,
            cooldown: None,
            before: thermal::History::default(),
            reference: None,
            last_drop: None,
            pre_charge: None,
            drift_watch: DriftWatch::default(),
            drift: None,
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

    /// The roast the selected profile was made from, which the caller looks up.
    pub fn set_reference(&mut self, reference: Option<Reference>) {
        self.reference = reference;
    }

    /// Beans came out at `at`, on this session's clock, before the app was started.
    pub fn remember_drop(&mut self, at: f64, batch_in_session: u32) {
        self.last_drop = Some((at, batch_in_session));
    }

    /// Another machine does not hold this one's heat.
    pub fn forget_heat(&mut self) {
        self.last_drop = None;
        self.before.clear();
    }

    /// Which batch of the session a charge now would be.
    fn batch_in_session(&self, now: f64) -> u32 {
        match self.last_drop {
            Some((at, batches)) if now - at < thermal::SESSION_GAP_S => batches + 1,
            _ => 1,
        }
    }

    /// The setup and the profile it names, which the caller looks up.
    pub fn set_setup(&mut self, setup: Setup, profile: Option<Profile>) -> Vec<Effect> {
        let before = self.preheat_values().target;
        self.setup = setup;
        self.profile = profile;
        let mut out = Vec::new();
        let target = self.preheat_values().target;
        if self.phase == Phase::Preheating && target != before && self.connected {
            self.write(Channel::Target, target, &mut out);
            if let Some(p) = self.preheat.as_mut() {
                p.settled_at = None;
                p.history.clear();
                p.at_target_since = None;
                p.readiness = Readiness::Heating;
                p.announced = false;
            }
        }
        out
    }

    pub fn set_roasted_weight(&mut self, g: Option<f64>) {
        self.roasted_weight_g = g;
    }

    pub fn set_notes(&mut self, notes: String) {
        self.notes = notes;
    }

    // ----- machine input -----

    /// A lost roaster takes over from the profile, so that nothing is sent when it comes back
    /// until asked: connecting never heats or changes a control.
    pub fn on_connection(&mut self, now: f64, connected: bool) -> Vec<Effect> {
        let mut out = Vec::new();
        self.connected = connected;
        if !connected {
            self.detector.clear();
            self.before.clear();
            self.live = None;
            self.pending.clear();
            // Machines may not report this one back, and "off" is the safer thing to assume.
            self.confirmed.cooling = 0.0;
            // Cancelling a charge would write the preheat settings on reconnect.
            self.unproven = None;
            // Not picked up again: connecting never changes a control.
            self.cooldown = None;
            if self.following() {
                self.take_over(now);
                out.push(Effect::Notice(Notice::FollowStopped));
            }
        }
        out
    }

    fn following(&self) -> bool {
        self.phase == Phase::Roasting && self.follow.as_ref().is_some_and(|f| f.mode == FollowMode::Following)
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
        self.before.push(now, r.bt, r.et);
        match self.phase {
            Phase::Idle => self.evaluate_standby(&mut out),
            Phase::Preheating => {
                self.detector.push(Recent { now, bt: r.bt, et: r.et });
                if let Some(since) = self.spot_charge() {
                    self.start_roast(now, ChargeSource::Auto, &since, &mut out);
                } else {
                    self.watch_preheat(now, r.bt, &mut out);
                    self.evaluate_standby(&mut out);
                    self.check_preheat_timeout(now, &mut out);
                }
            }
            Phase::Roasting => {
                if !self.cancel_false_charge(now, r.bt, &mut out) {
                    self.record(now, r, &mut out);
                }
            }
            Phase::Cooling => self.evaluate(Scope::Cooling, None, self.dropped_at - self.charged_at, &mut out),
        }
        self.drive_cooldown(now, r.et, &mut out);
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
        if let Some(run) = self.cooldown.as_mut() {
            run.answered(channel);
        }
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
        // A cool down sends again by itself, and says so only once that has not worked.
        if self.cooldown.is_some() && cooldown::owns(channel) {
            return Vec::new();
        }
        vec![Effect::Notice(Notice::WriteFailed { channel })]
    }

    // ----- user intents -----

    pub fn charge(&mut self, now: f64) -> Vec<Effect> {
        let mut out = Vec::new();
        if matches!(self.phase, Phase::Idle | Phase::Preheating) {
            self.start_roast(now, ChargeSource::Manual, &[], &mut out);
        }
        out
    }

    /// The large button and the space bar.
    pub fn next_stage(&mut self, now: f64) -> Vec<Effect> {
        match self.phase {
            Phase::Idle | Phase::Preheating => self.charge(now),
            Phase::Roasting => match self.upcoming() {
                EventType::Drop => self.drop_beans(now),
                EventType::FcStart => self.first_crack(now),
                kind => {
                    let mut out = Vec::new();
                    self.mark(kind, now - self.charged_at, Scope::Roasting, &mut out);
                    self.drive(now - self.charged_at, &mut out);
                    out
                }
            },
            Phase::Cooling => Vec::new(),
        }
    }

    /// First crack as heard. Replaces an estimate; nothing happens if it is already marked.
    pub fn first_crack(&mut self, now: f64) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.phase != Phase::Roasting {
            return out;
        }
        if let Some(i) = self.tracker.events.iter().position(|e| e.kind == EventType::FcStart) {
            if !self.tracker.events[i].estimated {
                return out;
            }
            self.tracker.events.remove(i);
        }
        self.mark(EventType::FcStart, now - self.charged_at, Scope::Roasting, &mut out);
        self.drive(now - self.charged_at, &mut out);
        out
    }

    pub fn drop_beans(&mut self, now: f64) -> Vec<Effect> {
        if self.phase != Phase::Roasting {
            return Vec::new();
        }
        self.phase = Phase::Cooling;
        self.dropped_at = now;
        let batch = self.pre_charge.as_ref().map_or(1, |p| p.batch_in_session);
        self.last_drop = Some((now, batch));
        self.unproven = None;
        let t = now - self.charged_at;
        self.follow_log.close(round1(t));
        let mut out = Vec::new();
        self.mark(EventType::Drop, t, Scope::Cooling, &mut out);
        out
    }

    /// Removes the last mark, and keeps a record of having done so. Following, an undone dry end
    /// or first crack is not marked again until the user does it, and Heat, Air and Drum go back
    /// to what they were just before it.
    pub fn undo(&mut self, now: f64) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.phase != Phase::Roasting {
            return out;
        }
        let Some(mistake) = self.tracker.undo() else { return out };
        // What its rules set stays set. They run again when the stage is marked for real.
        let kept = self.rules_that_ran_for(&mistake);
        for rule in self.rules.iter().filter(|r| r.trigger.waits_for(mistake.kind)) {
            self.tracker.engine.forget(&rule.id);
        }
        let waits = matches!(mistake.kind, EventType::DryEnd | EventType::FcStart) && self.follow.is_some();
        let held = waits.then(|| self.controls_before(mistake.t));
        self.undone.push(UndoneMark {
            event: mistake,
            undone_at: round1(now - self.charged_at),
            held,
            released_at: None,
            not_reverted: kept.iter().map(|(id, _)| id.clone()).collect(),
        });
        if !kept.is_empty() {
            let rules = kept.into_iter().map(|(_, name)| name).collect();
            out.push(Effect::Notice(Notice::UndoneKeptRules { event: mistake.kind, rules }));
        }
        if let Some(held) = held {
            if let Some(follow) = self.follow.as_mut() {
                follow.wait_for(mistake.kind, held);
            }
            self.drive(now - self.charged_at, &mut out);
        }
        out
    }

    /// Rules, as (id, name), whose actions ran for the stage `mistake` marked. Alerts only
    /// speak, and a skipped action set nothing, so neither counts.
    fn rules_that_ran_for(&self, mistake: &Event) -> Vec<(String, String)> {
        let mut found: Vec<(String, String)> = Vec::new();
        for run in &self.tracker.automations_run {
            let sets = run.actions.iter().any(|a| matches!(a, Action::Set { .. }));
            // A mark's time is rounded to a tenth, a firing's is not.
            if run.skipped.is_some()
                || !sets
                || run.t < mistake.t - 0.05
                || found.iter().any(|(id, _)| *id == run.rule_id)
            {
                continue;
            }
            if let Some(rule) = self.rules.iter().find(|r| r.id == run.rule_id && r.trigger.waits_for(mistake.kind)) {
                found.push((rule.id.clone(), rule.name.clone()));
            }
        }
        found
    }

    /// The controls as the plan had them just before `t`, from the readings recorded then.
    fn controls_before(&self, t: f64) -> Held {
        // A mark's time is rounded to a tenth, the sample's to a hundredth.
        let Some(s) = self.tracker.samples.iter().rev().find(|s| s.t <= t + 0.05) else {
            return Held::default();
        };
        let on_auto = self.follow.as_ref().is_some_and(|f| {
            matches!(f.plan_value(Channel::Heat, t, &self.tracker.event_times()), Some(StepValue::Auto(_)))
        });
        Held { heat: (!on_auto).then_some(s.heat), air: Some(s.air), drum: Some(s.drum) }
    }

    // ----- following -----

    /// Stops the plan. The controls keep their values and become ordinary manual ones.
    pub fn take_over(&mut self, now: f64) -> Vec<Effect> {
        if self.phase == Phase::Roasting {
            let t = round1(now - self.charged_at);
            if let Some(follow) = self.follow.as_mut().filter(|f| f.mode == FollowMode::Following) {
                follow.mode = FollowMode::Manual;
                follow.paused.clear();
                self.follow_log.close(t);
                self.follow_log.mode(t, FollowMode::Manual);
            }
        }
        Vec::new()
    }

    /// Picks the plan up from now, with no catching up on missed steps.
    pub fn follow_again(&mut self, now: f64) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.phase != Phase::Roasting {
            return out;
        }
        let t = now - self.charged_at;
        if self.follow.as_ref().is_none_or(|f| f.mode != FollowMode::Manual) {
            return out;
        }
        self.interrupt_cooldown(Channel::Heat, &mut out);
        let Some(follow) = self.follow.as_mut() else { return out };
        follow.mode = FollowMode::Following;
        follow.auto = Box::new(HeatPercent::default());
        self.follow_log.mode(round1(t), FollowMode::Following);
        self.drive(t, &mut out);
        out
    }

    /// Hands one paused control back to the plan.
    pub fn resume_control(&mut self, now: f64, channel: Channel) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.phase != Phase::Roasting {
            return out;
        }
        let t = now - self.charged_at;
        let Some(follow) = self.follow.as_mut() else { return out };
        if follow.paused.remove(&channel) {
            if channel == follow.auto.channel() {
                follow.auto = Box::new(HeatPercent::default());
            }
            self.follow_log.resume(round1(t), channel);
            self.drive(t, &mut out);
        }
        out
    }

    /// Changing a control by hand takes it, and only it, off the plan.
    fn pause_for_hand(&mut self, now: f64, channel: Channel, out: &mut Vec<Effect>) {
        if self.phase != Phase::Roasting {
            return;
        }
        let t = round1(now - self.charged_at);
        let Some(follow) = self.follow.as_mut().filter(|f| f.drives(channel)) else { return };
        follow.paused.insert(channel);
        self.follow_log.pause(t, channel);
        out.push(Effect::Notice(Notice::ControlPaused { channel }));
    }

    pub fn toggle_preheat(&mut self, now: f64) -> Vec<Effect> {
        let mut out = Vec::new();
        match self.phase {
            Phase::Idle if !self.connected => out.push(Effect::Notice(Notice::NotConnected)),
            Phase::Idle => {
                // The user clearly wants heat.
                self.cooldown = None;
                self.phase = Phase::Preheating;
                let later_batch = self.batch_in_session(now) > 1;
                self.preheat = Some(Preheat {
                    started: now,
                    start_bt: self.live.map(|l| l.0),
                    settled_at: None,
                    history: VecDeque::new(),
                    at_target_since: None,
                    offset_c: if later_batch { self.settings.consistency.next_batch_offset_c } else { 0.0 },
                    readiness: Readiness::Heating,
                    announced: false,
                });
                let p = self.preheat_values();
                self.detector.clear();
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
    pub fn set_control(&mut self, now: f64, channel: Channel, value: f64) -> Vec<Effect> {
        let mut out = Vec::new();
        if !self.connected {
            out.push(Effect::Notice(Notice::NotConnected));
        } else {
            if cooldown::owns(channel) {
                self.interrupt_cooldown(channel, &mut out);
            }
            self.pause_for_hand(now, channel, &mut out);
            self.write(channel, value, &mut out);
        }
        out
    }

    pub fn quick(&mut self, now: f64, command: &str) -> Vec<Effect> {
        let settings = quick::parse(command, &self.specs, self.settings.unit);
        if settings.is_empty() {
            return Vec::new();
        }
        if !self.connected {
            return vec![Effect::Notice(Notice::NotConnected)];
        }
        let mut out = Vec::new();
        if let Some(s) = settings.iter().find(|s| cooldown::owns(s.channel)) {
            self.interrupt_cooldown(s.channel, &mut out);
        }
        for s in settings {
            self.pause_for_hand(now, s.channel, &mut out);
            self.write(s.channel, s.value, &mut out);
        }
        out.push(Effect::Notice(Notice::QuickApplied { command: command.to_string() }));
        out
    }

    // ----- cooling the machine -----

    /// Heat off at once, then Air and Drum eased down until the machine is cool. A roast being
    /// recorded carries on; only the plan and the automations stop setting controls.
    pub fn start_cooldown(&mut self, now: f64) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.cooldown.is_some() {
            return out;
        }
        if !self.connected {
            out.push(Effect::Notice(Notice::NotConnected));
            return out;
        }
        let Some((_, et)) = self.live.filter(|l| l.1 > self.settings.cooldown.finish_c) else { return out };
        if self.phase == Phase::Preheating {
            self.phase = Phase::Idle;
            self.preheat = None;
            self.detector.clear();
        }
        out.extend(self.take_over(now));
        // A charge that turned out false would bring the preheat heat back.
        self.unproven = None;
        self.cooldown = Some(cooldown::Run::new(self.settings.cooldown, &self.specs, self.controls(), et));
        out.push(Effect::Notice(Notice::CooldownStarted));
        self.drive_cooldown(now, et, &mut out);
        out
    }

    /// Heat stays off; Air and Drum are left where they are rather than slammed off.
    pub fn stop_cooldown(&mut self) -> Vec<Effect> {
        let c = self.controls();
        let stopped = self.cooldown.take().map(|_| Notice::CooldownStopped { air: c.air, drum: c.drum });
        stopped.into_iter().map(Effect::Notice).collect()
    }

    pub fn retry_cooldown(&mut self) {
        if let Some(run) = self.cooldown.as_mut() {
            run.retry();
        }
    }

    fn interrupt_cooldown(&mut self, channel: Channel, out: &mut Vec<Effect>) {
        if self.cooldown.take().is_some() {
            out.push(Effect::Notice(Notice::CooldownInterrupted { channel }));
        }
    }

    fn drive_cooldown(&mut self, now: f64, et: f64, out: &mut Vec<Effect>) {
        let confirmed = self.confirmed;
        let held: Vec<Channel> = PLANNED.into_iter().filter(|&c| self.safety_holds(c)).collect();
        let Some(run) = self.cooldown.as_mut() else { return };
        run.reading(now, et);
        if run.done(confirmed) {
            self.cooldown = None;
            // A machine that has been cooled right down starts a new session.
            if let Some(last) = self.last_drop.as_mut() {
                last.1 = 0;
            }
            out.push(Effect::Notice(Notice::CooldownDone));
            return;
        }
        let was_stalled = run.stalled;
        let write = run.next_write(now, confirmed, &held);
        if run.stalled && !was_stalled {
            out.push(Effect::Notice(Notice::CooldownStalled));
        }
        if let Some((channel, value)) = write {
            self.write(channel, value, out);
        }
    }

    // ----- finishing -----

    /// The profile version the roast in progress, or waiting to be saved, was charged with.
    pub fn charged_profile(&self) -> Option<(&str, u32)> {
        let recording = matches!(self.phase, Phase::Roasting | Phase::Cooling);
        self.charged_profile.as_ref().filter(|_| recording).map(|(id, revision)| (id.as_str(), *revision))
    }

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
            profile_revision: self
                .charged_profile
                .as_ref()
                .filter(|(id, _)| Some(id) == self.setup.profile_id.as_ref())
                .map(|&(_, revision)| revision),
            reference_roast_id: self.setup.reference_roast_id.clone(),
            charge_detected: self.charge_detected,
            follow: self.follow_record(),
            pre_charge: self.pre_charge.clone(),
            units: Units::default(),
            events: self.tracker.events.clone(),
            automations_run: self.tracker.automations_run.clone(),
            undone: self.undone.clone(),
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
        self.charged_profile = roast.profile_id.clone().zip(roast.profile_revision);
        self.setup = Setup {
            profile_id: roast.profile_id,
            reference_roast_id: roast.reference_roast_id,
            coffee: roast.coffee,
            green_weight_g: roast.green_weight_g,
            follow: true,
        };
        self.profile = None;
        self.follow = None;
        self.follow_log = roast.follow.unwrap_or_default();
        self.undone = roast.undone;
        self.charge_detected = roast.charge_detected;
        self.pre_charge = roast.pre_charge;
        self.drift = None;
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
        self.follow = None;
        self.follow_log = FollowLog::default();
        self.undone.clear();
        self.charged_profile = None;
        self.charge_detected = None;
        self.unproven = None;
        self.pre_charge = None;
        self.drift = None;
        self.detector.clear();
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
                Phase::Roasting => Some(self.upcoming()),
                Phase::Cooling => None,
            },
            can_undo: self.phase == Phase::Roasting && events.iter().any(Event::can_undo),
            events,
            setup: self.setup.clone(),
            preheat: self.preheat_view(now),
            rules,
            roasted_weight_g: self.roasted_weight_g,
            notes: self.notes.clone(),
            armed: self.armed_view(),
            follow: self.follow_view(t),
            hot: self.connected
                && self.phase != Phase::Roasting
                && self.cooldown.is_none()
                && self.live.is_some_and(|l| l.1 >= self.settings.cooldown.hot_c),
            can_cool_down: self.connected
                && self.cooldown.is_none()
                && self.live.is_some_and(|l| l.1 > self.settings.cooldown.finish_c),
            cooldown: self.cooldown.as_ref().map(|run| CooldownView {
                start_c: run.start_c(),
                finish_c: run.finish_c(),
                progress: run.progress,
                eta_s: run.eta_s(),
                stalled: run.stalled,
            }),
        }
    }

    fn armed_view(&self) -> Option<ArmedView> {
        if !matches!(self.phase, Phase::Idle | Phase::Preheating) {
            return None;
        }
        let p = self.followable_profile()?;
        let auto_detect = p.charge.auto_detect.enabled;
        Some(ArmedView {
            profile_id: p.id.clone(),
            name: p.name.clone(),
            charge_bt: p.point(Role::Charge)?.bt,
            tolerance_c: p.follow.tolerance_c,
            detect: auto_detect && self.phase == Phase::Preheating,
            auto_detect,
        })
    }

    fn follow_view(&self, t: f64) -> Option<FollowView> {
        if self.phase != Phase::Roasting {
            return None;
        }
        let f = self.follow.as_ref()?;
        let (drop, fc, dry) =
            (f.profile.point(Role::Drop)?, f.profile.point(Role::FcStart)?, f.profile.point(Role::DryEnd)?);
        let happened = self.tracker.event_times();
        let controls = PLANNED
            .iter()
            .map(|&channel| {
                let mode = if f.mode == FollowMode::Manual {
                    ControlMode::Manual
                } else if f.paused.contains(&channel) {
                    ControlMode::Paused
                } else if self.safety_holds(channel) {
                    ControlMode::Safety
                } else if matches!(f.wanted(channel, t, &happened), Some(StepValue::Auto(_))) {
                    ControlMode::Auto
                } else {
                    ControlMode::Plan
                };
                ControlState { channel, mode }
            })
            .collect();
        Some(FollowView {
            mode: f.mode,
            profile_id: f.profile.id.clone(),
            name: f.profile.name.clone(),
            tolerance_c: f.profile.follow.tolerance_c,
            deviation: self.live.map(|l| l.0 - f.curve.at(t)),
            controls,
            drop: DropView {
                due: f.drop_due.map(|d| d.reason),
                remaining_s: (drop.t - t).max(0.0),
                progress: (t / drop.t).clamp(0.0, 1.0),
                t: drop.t,
                bt: drop.bt,
            },
            dry_t: dry.t,
            dry_bt: dry.bt,
            fc_t: fc.t,
            fc_bt: fc.bt,
            waiting: f.waiting.iter().map(|(kind, _)| *kind).collect(),
            drift: self.drift,
        })
    }

    fn preheat_view(&self, now: f64) -> Option<PreheatView> {
        let p = self.preheat.as_ref()?;
        let target = self.preheat_values().target;
        let settled = p.settled_at.is_some();
        let bt = self.live.map(|l| l.0);
        let progress = match (p.start_bt, bt) {
            _ if settled => 1.0,
            // Also covers a preheat that started hot, where there is next to nothing to measure.
            (_, Some(bt)) if bt >= target - AT_TARGET_C => 1.0,
            (Some(start), Some(bt)) if target > start => ((bt - start) / (target - start)).clamp(0.0, 1.0),
            _ => 0.0,
        };
        // Heating rate over the last 30 s.
        let eta_s = p.history.back().and_then(|&(now, bt)| {
            let &(then, was) = p.history.iter().find(|&&(at, _)| now - at <= 30.0)?;
            let rate = (bt - was) / (now - then);
            (!settled && now - then >= 10.0 && rate > 0.05 && bt < target).then(|| (target - bt) / rate)
        });
        Some(PreheatView {
            ready: p.readiness == Readiness::Ready,
            readiness: p.readiness,
            air_target: self.air_target(),
            offset_c: p.offset_c,
            batch_in_session: self.batch_in_session(now),
            eta_s,
            progress,
            target,
        })
    }

    // ----- internals -----

    /// The selected profile, if it is to be followed.
    fn followable_profile(&self) -> Option<&Profile> {
        let id = self.setup.profile_id.as_deref()?;
        self.profile.as_ref().filter(|p| self.setup.follow && p.id == id && p.followable().is_some())
    }

    /// A followed profile decides the preheat temperature: its charge point.
    fn base_preheat(&self) -> Controls {
        let mut values = self.settings.preheat;
        if let Some(charge) = self.followable_profile().and_then(|p| p.point(Role::Charge)) {
            let spec = self.specs.iter().find(|s| s.channel == Channel::Target);
            values.target = spec.map_or(charge.bt, |s| s.clamp(charge.bt));
        }
        values
    }

    /// What preheat sends: the base values, lower for a later batch if asked.
    fn preheat_values(&self) -> Controls {
        let mut values = self.base_preheat();
        if let Some(offset) = self.preheat.as_ref().map(|p| p.offset_c).filter(|&o| o > 0.0) {
            let spec = self.specs.iter().find(|s| s.channel == Channel::Target);
            let lower = values.target - offset;
            values.target = spec.map_or(lower, |s| s.clamp(lower));
        }
        values
    }

    /// Where the reference roast's air was at charge, if it was preheated like this one.
    fn air_target(&self) -> Option<f64> {
        let r = self.reference.as_ref().filter(|r| Some(&r.id) == self.setup.reference_roast_id.as_ref())?;
        let like = (r.charge_bt - self.base_preheat().target).abs() <= thermal::REFERENCE_CHARGE_C;
        like.then_some(r.charge_et)
    }

    /// The readings from the moment the beans went in, if they just did.
    fn spot_charge(&self) -> Option<Vec<Recent>> {
        let profile = self.followable_profile()?;
        let settings = profile.charge.auto_detect;
        let charge_bt = profile.point(Role::Charge)?.bt;
        let since = self.detector.detect(settings.drop_c, settings.within_s).filter(|_| settings.enabled)?;
        since.first().filter(|r| r.bt >= charge_bt - CHARGE_WINDOW_C)?;
        Some(since)
    }

    /// Charge, either pressed (`since` is empty) or spotted, in which case the roast starts at
    /// the first of the readings `since`.
    fn start_roast(&mut self, now: f64, source: ChargeSource, since: &[Recent], out: &mut Vec<Effect>) {
        let follow = self.followable_profile().cloned().and_then(Follow::new);
        self.charged_profile = self
            .profile
            .as_ref()
            .filter(|p| !p.temporary && Some(&p.id) == self.setup.profile_id.as_ref())
            .map(|p| (p.id.clone(), p.revision));
        let charged_at = since.first().map_or(now, |r| r.now);
        let pre_charge = self.pre_charge_record(charged_at);
        if let (ChargeSource::Manual, Some(p)) = (source, &self.preheat) {
            if !pre_charge.ready {
                out.push(Effect::Notice(Notice::ChargedEarly { waiting: p.readiness }));
            }
        }
        self.pre_charge = Some(pre_charge);
        self.drift = None;
        let reference = self.reference.as_ref().filter(|r| Some(&r.id) == self.setup.reference_roast_id.as_ref());
        self.drift_watch =
            follow.as_ref().map(|f| DriftWatch::new(&f.profile, &f.curve, reference)).unwrap_or_default();
        let preheat = self.preheat.take();
        self.cooldown = None;
        self.phase = Phase::Roasting;
        self.tracker = Tracker::default();
        self.charged_at = charged_at;
        self.charge_detected = Some(source);
        self.unproven = since.first().map(|r| Unproven { bt_before: r.bt, preheat });
        self.roasted_weight_g = None;
        self.notes = String::new();
        self.follow_log = FollowLog::default();
        self.undone.clear();
        if since.is_empty() {
            if let Some((bt, et)) = self.live {
                self.push_sample(0.0, bt, et);
            }
        } else {
            for r in since {
                self.push_sample(r.now - self.charged_at, r.bt, r.et);
            }
        }
        self.detector.clear();
        self.follow = follow;
        if let Some(follow) = &self.follow {
            self.follow_log.mode(0.0, FollowMode::Following);
            let profile = follow.profile.name.clone();
            out.push(Effect::Notice(Notice::FollowStarted { profile, detected: source == ChargeSource::Auto }));
        }
        let bt = since.first().map(|r| r.bt).or(self.live.map(|l| l.0));
        self.add_stage(EventType::Charge, 0.0, bt, Scope::Roasting, out);
        if self.follow.is_some() {
            self.make_headroom(out);
            self.drive(now - self.charged_at, out);
        }
    }

    fn pre_charge_record(&self, charged_at: f64) -> PreCharge {
        let (samples, ready) = self.before.until(charged_at);
        let tenths = |v: f64| round1(v.max(0.0));
        PreCharge {
            samples,
            setpoint: self.preheat.as_ref().map(|_| self.preheat_values().target),
            soak_seconds: self.preheat.as_ref().and_then(|p| p.at_target_since).map(|at| tenths(charged_at - at)),
            seconds_since_last_drop: self.last_drop.map(|(at, _)| tenths(charged_at - at)),
            batch_in_session: self.batch_in_session(charged_at),
            ready: ready && self.preheat.is_some(),
        }
    }

    /// Back to preheating if the temperature came straight back.
    fn cancel_false_charge(&mut self, now: f64, bt: f64, out: &mut Vec<Effect>) -> bool {
        let Some(unproven) = &self.unproven else { return false };
        if now - self.charged_at > RECOVERY_S {
            self.unproven = None;
            return false;
        }
        if bt < unproven.bt_before - RECOVERY_C {
            return false;
        }
        let preheat = self.unproven.take().and_then(|u| u.preheat);
        self.phase = Phase::Preheating;
        self.preheat = preheat;
        self.tracker = Tracker::default();
        self.follow = None;
        self.follow_log = FollowLog::default();
        self.charge_detected = None;
        self.pre_charge = None;
        self.drift = None;
        out.push(Effect::Notice(Notice::ChargeCancelled));
        let p = self.preheat_values();
        for c in [Channel::Target, Channel::Air, Channel::Drum, Channel::Heat] {
            self.write(c, p.get(c), out);
        }
        true
    }

    /// Some machines stop heating at their target, so it must be above where the profile goes.
    fn make_headroom(&mut self, out: &mut Vec<Effect>) {
        let Some(drop) = self.follow.as_ref().and_then(|f| f.profile.point(Role::Drop)) else { return };
        if self.connected && self.controls().target < drop.bt + TARGET_HEADROOM_C {
            self.write(Channel::Target, drop.bt + 2.0 * TARGET_HEADROOM_C, out);
        }
    }

    /// Is a safety rule's condition still holding this control?
    fn safety_holds(&self, channel: Channel) -> bool {
        self.rules
            .iter()
            .filter(|r| {
                r.is_safety() && (self.tracker.engine.is_latched(&r.id) || self.standby.engine.is_latched(&r.id))
            })
            .any(|r| r.actions.iter().any(|a| matches!(a, Action::Set { channel: c, .. } if *c == channel)))
    }

    /// Sends whatever the plan asks for that the roaster is not already set to.
    fn drive(&mut self, t: f64, out: &mut Vec<Effect>) {
        if self.phase != Phase::Roasting || !self.connected {
            return;
        }
        let happened = self.tracker.event_times();
        let current = self.controls();
        let ror = self.ror_series().last().map(|p| p.v);
        let bt = self.live.map(|l| l.0);
        let held: Vec<Channel> = PLANNED.into_iter().filter(|&c| self.safety_holds(c)).collect();
        let Some(follow) = self.follow.as_mut() else { return };
        let mut writes = Vec::new();
        // Heat goes last, so the fan and drum are already turning.
        for channel in [Channel::Drum, Channel::Air, Channel::Heat] {
            if !follow.drives(channel) || held.contains(&channel) {
                continue;
            }
            let (channel, value) = match follow.wanted(channel, t, &happened) {
                Some(StepValue::Percent(v)) => {
                    let limit = if channel == Channel::Heat { follow.profile.follow.max_heat } else { 100.0 };
                    if channel == follow.auto.channel() {
                        follow.auto = Box::new(HeatPercent::default());
                    }
                    (channel, v.min(limit))
                }
                Some(StepValue::Auto(_)) => {
                    // The plunge after charge is not controlled: wait for the turning point.
                    let tp = follow.profile.point(Role::Tp).map_or(0.0, |p| p.t);
                    let turned = happened.contains_key(&EventType::Tp) || t > tp + 60.0;
                    let Some(bt) = bt.filter(|_| turned) else { continue };
                    let driven = follow.auto.channel();
                    let input = HeatInput {
                        curve: &follow.curve,
                        t,
                        bt,
                        ror,
                        current: current.get(driven),
                        max_heat: follow.profile.follow.max_heat,
                    };
                    (driven, follow.auto.drive(&input))
                }
                None => continue,
            };
            if (current.get(channel) - value).abs() >= 0.5 {
                writes.push((channel, value));
            }
        }
        for (channel, value) in writes {
            self.write(channel, value, out);
        }
    }

    /// The next thing the big button marks. A followed roast goes from first crack to Drop.
    fn upcoming(&self) -> EventType {
        match next_stage(self.tracker.last_stage()) {
            EventType::ScStart if self.follow.is_some() => EventType::Drop,
            kind => kind,
        }
    }

    /// Dry end and first crack from the profile's temperatures, and when Drop is due.
    fn follow_stages(&mut self, t: f64, bt: f64, out: &mut Vec<Effect>) {
        let Some(follow) = &self.follow else { return };
        let turned = self.tracker.turning_point.is_some();
        let point = |role| follow.profile.point(role);
        let (Some(dry), Some(fc), Some(drop)) = (point(Role::DryEnd), point(Role::FcStart), point(Role::Drop)) else {
            return;
        };
        let has = |k| self.tracker.event(k).is_some();
        let mut reached = Vec::new();
        if turned
            && bt >= dry.bt
            && !has(EventType::DryEnd)
            && !has(EventType::FcStart)
            && !follow.blocks(EventType::DryEnd)
        {
            reached.push((EventType::DryEnd, false));
        }
        if turned
            && bt >= fc.bt
            && !has(EventType::FcStart)
            && !has(EventType::ScStart)
            && !follow.blocks(EventType::FcStart)
        {
            reached.push((EventType::FcStart, true));
        }
        for (kind, estimated) in reached {
            let t = round1(t);
            self.tracker.add_event(Event { kind, t, bt: Some(bt), auto: true, estimated });
            out.push(Effect::Notice(Notice::Marked { event: kind, t, bt: Some(bt), auto: true, estimated }));
            self.evaluate(Scope::Roasting, Some(kind), t, out);
        }

        let Some(follow) = self.follow.as_mut() else { return };
        let reason = match follow.drop_due {
            Some(due) if t - due.alerted_at < DROP_REPEAT_S => return,
            Some(due) => due.reason,
            None if turned && bt >= drop.bt => DropReason::Bean,
            None if t >= drop.t => DropReason::Time,
            None => return,
        };
        follow.drop_due = Some(DropDue { reason, alerted_at: t });
        out.push(Effect::Notice(Notice::DropDue { t, bt, reason }));
    }

    fn follow_record(&self) -> Option<FollowLog> {
        (!self.follow_log.segments.is_empty()).then(|| {
            let mut log = self.follow_log.clone();
            log.close(self.tracker.samples.last().map_or(0.0, |s| s.t));
            log
        })
    }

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
        let consistency = self.settings.consistency;
        let target = self.preheat_values().target;
        let air_target = self.air_target();
        let air = self.before.steady_air(consistency.ready_hold_s);
        let Some(p) = self.preheat.as_mut() else { return };
        let start_bt = *p.start_bt.get_or_insert(bt);
        if bt >= target - AT_TARGET_C {
            p.at_target_since.get_or_insert(now);
        }
        p.history.push_back((now, bt));
        // Keep one point at or just before the window's start.
        while p.history.len() > 2 && p.history[1].0 <= now - STEADY_WINDOW_S {
            p.history.pop_front();
        }
        if p.settled_at.is_none() && now - p.history[0].0 >= STEADY_WINDOW_S {
            let (lo, hi) = p.history.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &(_, v)| (lo.min(v), hi.max(v)));
            let warmed = bt >= target - 15.0 || bt - start_bt >= 30.0;
            // Steady wherever the roaster settled, or wandering around the target.
            let settled = hi - lo <= STEADY_RANGE_C && warmed;
            let at_target = lo >= target - AT_TARGET_C && hi <= target + AT_TARGET_C;
            if settled || at_target {
                p.settled_at = Some(now);
            }
        }
        p.readiness = match (p.settled_at, air) {
            (None, _) => Readiness::Heating,
            (_, None) => Readiness::Soaking,
            (_, Some(air)) => match air_target.map(|want| air - want) {
                Some(by) if by.abs() > consistency.ready_band_c => Readiness::AirOff { by_c: round1(by) },
                _ => Readiness::Ready,
            },
        };
        let ready = p.readiness == Readiness::Ready;
        if ready && !p.announced {
            p.announced = true;
            if notify {
                out.push(Effect::Notice(Notice::PreheatReady { target }));
            }
        }
        self.before.mark_ready(ready);
    }

    /// Only while connected: switching off is meaningless if the command cannot arrive.
    fn check_preheat_timeout(&mut self, now: f64, out: &mut Vec<Effect>) {
        let (Some(p), Some(minutes), true) = (&self.preheat, self.settings.preheat_timeout_min, self.connected) else {
            return;
        };
        let from = p.settled_at.unwrap_or(p.started + PREHEAT_SETTLE_LIMIT_S);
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
                let event = Event { kind: EventType::Tp, t: tp.t, bt: Some(tp.bt), auto: true, estimated: false };
                self.tracker.add_event(event);
                out.push(Effect::Notice(Notice::TurningPoint { t: tp.t, bt: tp.bt }));
            }
            self.evaluate(Scope::Roasting, Some(EventType::Tp), t, out);
        }
        self.follow_stages(t, r.bt, out);
        self.watch_drift(t, r.bt, r.et, out);
        self.evaluate(Scope::Roasting, None, t, out);
        self.drive(t, out);
    }

    /// Before the automations, so that a warning comes ahead of what they change.
    fn watch_drift(&mut self, t: f64, bt: f64, et: f64, out: &mut Vec<Effect>) {
        let allowed = self.settings.consistency;
        let tp = self.tracker.turning_point;
        if let Some(drift) = self.drift_watch.check(t, bt, et, tp, allowed.drift_s, allowed.drift_c) {
            self.drift = Some(drift);
            out.push(Effect::Notice(Notice::Drifting { drift }));
        }
    }

    fn mark(&mut self, kind: EventType, t: f64, scope: Scope, out: &mut Vec<Effect>) {
        let bt = self.live.map(|l| l.0);
        self.add_stage(kind, round1(t), bt, scope, out);
    }

    /// A stage the user marked.
    fn add_stage(&mut self, kind: EventType, t: f64, bt: Option<f64>, scope: Scope, out: &mut Vec<Effect>) {
        self.tracker.add_event(Event { kind, t, bt, auto: false, estimated: false });
        if let Some(follow) = self.follow.as_mut() {
            for over in follow.marked(kind) {
                let open = self.undone.iter_mut().rev().find(|u| u.event.kind == over && u.released_at.is_none());
                if let Some(undone) = open {
                    undone.released_at = Some(t);
                }
            }
        }
        out.push(Effect::Notice(Notice::Marked { event: kind, t, bt, auto: false, estimated: false }));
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

    /// Carries out what fired. A rule may not set a control the plan is driving, except a
    /// safety rule, which always wins. While the machine is being cooled, automations still
    /// alert but set nothing, and nothing turns the heat on.
    fn apply(&mut self, firings: Vec<Firing>, out: &mut Vec<Effect>) {
        // Later actions win when two rules set the same control in one evaluation.
        let mut writes: Vec<(Channel, f64)> = Vec::new();
        for mut firing in firings {
            let safety = firing.rule.is_safety();
            let cooling_down = self.cooldown.is_some();
            let driven = |action: &Action| {
                if let Action::Set { channel, value } = action {
                    // The bean tray fan is not part of cooling the machine.
                    let paused = !safety && *channel != Channel::Cooling;
                    let heats = *channel == Channel::Heat && *value > 0.0;
                    if cooling_down && (paused || heats) {
                        return true;
                    }
                }
                let following = self.follow.as_ref().filter(|_| !safety && self.phase == Phase::Roasting);
                matches!(action, Action::Set { channel, .. } if following.is_some_and(|f| f.drives(*channel)))
            };
            let (skipped, run): (Vec<Action>, Vec<Action>) = firing.rule.actions.iter().cloned().partition(driven);
            if !skipped.is_empty() {
                let why = if cooling_down { "cooling down" } else { "following" };
                self.log_skipped(&firing.rule.id, firing.t, why, skipped, &run);
                if run.is_empty() {
                    continue;
                }
                firing.rule.actions = run;
            }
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

    /// Splits the record of a firing into what ran and what was kept from it.
    fn log_skipped(&mut self, rule_id: &str, t: f64, why: &str, skipped: Vec<Action>, run: &[Action]) {
        let runs = &mut self.tracker.automations_run;
        let Some(i) = runs.iter().rposition(|r| r.rule_id == rule_id && r.t == t) else { return };
        let skipped = AutomationRun { rule_id: rule_id.into(), t, actions: skipped, skipped: Some(why.into()) };
        if run.is_empty() {
            runs[i] = skipped;
        } else {
            runs[i].actions = run.to_vec();
            runs.insert(i + 1, skipped);
        }
    }
}

fn round1(t: f64) -> f64 {
    (t * 10.0).round() / 10.0
}
