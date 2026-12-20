//! Automation rules and the engine that evaluates them.

use crate::model::{Channel, EventType, Probe};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use ts_rs::TS;

pub const SET_SAFETY: &str = "safety";
pub const SET_ALWAYS: &str = "always";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
pub enum Op {
    #[serde(rename = ">=")]
    #[ts(rename = ">=")]
    Ge,
    #[serde(rename = "<=")]
    #[ts(rename = "<=")]
    Le,
}

impl Op {
    fn holds(self, v: f64, limit: f64) -> bool {
        match self {
            Op::Ge => v >= limit,
            Op::Le => v <= limit,
        }
    }

    /// Has the value moved far enough back across the limit to fire again?
    fn rearms(self, v: f64, limit: f64, hysteresis: f64) -> bool {
        match self {
            Op::Ge => v < limit - hysteresis,
            Op::Le => v > limit + hysteresis,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Trigger {
    Event { event: EventType },
    Temp { probe: Probe, op: Op, value: f64 },
    Time { after: EventType, seconds: f64 },
    Ror { op: Op, value: f64, after: EventType },
}

impl Trigger {
    /// Is this a stage, or something counted from a stage?
    pub fn waits_for(&self, kind: EventType) -> bool {
        match self {
            Trigger::Event { event } => *event == kind,
            Trigger::Time { after, .. } | Trigger::Ror { after, .. } => *after == kind,
            Trigger::Temp { .. } => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    #[default]
    Info,
    Danger,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    Set {
        channel: Channel,
        value: f64,
    },
    Alert {
        message: String,
        #[serde(default)]
        level: Level,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    #[default]
    Once,
    While,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct Rule {
    pub id: String,
    /// `safety`, `always` or a profile id.
    pub set: String,
    pub name: String,
    pub enabled: bool,
    #[serde(default)]
    pub locked: bool,
    pub trigger: Trigger,
    pub actions: Vec<Action>,
    #[serde(default)]
    pub repeat: Repeat,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hysteresis: Option<f64>,
}

impl Rule {
    pub fn is_safety(&self) -> bool {
        self.set == SET_SAFETY
    }

    /// Safety rules cannot be turned off.
    pub fn is_on(&self) -> bool {
        self.enabled || self.is_safety()
    }
}

pub fn default_safety_rule() -> Rule {
    Rule {
        id: "safety_et".into(),
        set: SET_SAFETY.into(),
        name: "Air temperature limit".into(),
        enabled: true,
        locked: true,
        trigger: Trigger::Temp { probe: Probe::Et, op: Op::Ge, value: 270.0 },
        actions: vec![
            Action::Set { channel: Channel::Heat, value: 0.0 },
            Action::Alert { message: "Air temperature limit reached, heat cut to 0%".into(), level: Level::Danger },
        ],
        repeat: Repeat::While,
        hysteresis: Some(5.0),
    }
}

/// In the order a roast reaches them.
pub fn default_always_rules() -> Vec<Rule> {
    let at_charge = Rule {
        id: "g_charge_target".into(),
        set: SET_ALWAYS.into(),
        name: "Target at charge".into(),
        enabled: true,
        locked: false,
        trigger: Trigger::Event { event: EventType::Charge },
        actions: vec![Action::Set { channel: Channel::Target, value: 230.0 }],
        repeat: Repeat::Once,
        hysteresis: None,
    };
    let after_drop = Rule {
        id: "g_drop_cool".into(),
        set: SET_ALWAYS.into(),
        name: "Cool down after drop".into(),
        enabled: true,
        locked: false,
        trigger: Trigger::Event { event: EventType::Drop },
        actions: vec![
            Action::Set { channel: Channel::Heat, value: 0.0 },
            Action::Set { channel: Channel::Air, value: 100.0 },
            Action::Set { channel: Channel::Drum, value: 100.0 },
            Action::Set { channel: Channel::Cooling, value: 1.0 },
        ],
        repeat: Repeat::Once,
        hysteresis: None,
    };
    vec![at_charge, after_drop]
}

/// Safety, then every roast, then the selected profile; each in list order.
pub fn active_rules<'a>(all: &'a [Rule], profile_id: Option<&str>) -> Vec<&'a Rule> {
    let sets = [Some(SET_SAFETY), Some(SET_ALWAYS), profile_id];
    sets.iter().flatten().flat_map(|set| all.iter().filter(move |r| r.set == *set)).filter(|r| r.is_on()).collect()
}

/// Which rules may run right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Idle and preheating: safety rules only.
    SafetyOnly,
    Roasting,
    /// The moment of drop and afterwards: safety rules and `drop` rules.
    Cooling,
}

#[derive(Debug, Clone)]
pub struct EvalContext<'a> {
    pub scope: Scope,
    /// Set when this evaluation was caused by an event being marked.
    pub cause: Option<EventType>,
    pub t: f64,
    pub bt: Option<f64>,
    pub et: Option<f64>,
    pub ror: Option<f64>,
    /// Times of the events that have happened. Includes the turning point even when
    /// automatic marking is off, which is what arms bean-temperature rules.
    pub event_times: &'a HashMap<EventType, f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Firing {
    pub rule: Rule,
    pub t: f64,
}

#[derive(Debug, Clone, Copy, Default)]
struct RuleState {
    fired_at: Option<f64>,
    /// Set after firing; a `while` rule clears it once its condition has re-armed.
    latched: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Engine {
    state: HashMap<String, RuleState>,
}

impl Engine {
    pub fn fired_at(&self, rule_id: &str) -> Option<f64> {
        self.state.get(rule_id).and_then(|s| s.fired_at)
    }

    /// Fired, and its condition has not yet moved back far enough to fire again.
    pub fn is_latched(&self, rule_id: &str) -> bool {
        self.state.get(rule_id).is_some_and(|s| s.latched)
    }

    /// As if the rule had never run.
    pub fn forget(&mut self, rule_id: &str) {
        self.state.remove(rule_id);
    }

    /// Checks `rules` (already filtered and ordered) and returns those that fire now.
    pub fn evaluate(&mut self, rules: &[&Rule], ctx: &EvalContext) -> Vec<Firing> {
        let mut out = Vec::new();
        for rule in rules {
            let allowed = rule.is_safety()
                || match ctx.scope {
                    Scope::SafetyOnly => false,
                    Scope::Roasting => true,
                    Scope::Cooling => {
                        matches!(rule.trigger, Trigger::Event { event: EventType::Drop })
                    }
                };
            if !allowed {
                continue;
            }
            let state = self.state.entry(rule.id.clone()).or_default();
            let (hit, rearm) = check(rule, ctx);
            if rule.repeat == Repeat::While && state.latched && rearm {
                state.latched = false;
            }
            if hit && !state.latched {
                state.latched = true;
                state.fired_at = Some(ctx.t);
                out.push(Firing { rule: (*rule).clone(), t: ctx.t });
            }
        }
        out
    }
}

/// (condition holds, condition has moved back far enough to re-arm)
fn check(rule: &Rule, ctx: &EvalContext) -> (bool, bool) {
    let hysteresis = rule.hysteresis.unwrap_or(0.0);
    match &rule.trigger {
        Trigger::Event { event } => (ctx.cause == Some(*event), false),
        Trigger::Temp { probe, op, value } => {
            let reading = match probe {
                // At charge the probe still reads the hot drum, so bean rules wait for TP.
                Probe::Bt if ctx.scope == Scope::Roasting && !ctx.event_times.contains_key(&EventType::Tp) => None,
                Probe::Bt => ctx.bt,
                Probe::Et => ctx.et,
            };
            reading.map_or((false, false), |v| (op.holds(v, *value), op.rearms(v, *value, hysteresis)))
        }
        Trigger::Time { after, seconds } => {
            let hit = ctx.event_times.get(after).is_some_and(|at| ctx.t - at >= *seconds);
            (hit, false)
        }
        Trigger::Ror { op, value, after } => {
            let started = ctx.event_times.get(after).is_some_and(|at| ctx.t >= *at);
            match ctx.ror {
                Some(v) if started => (op.holds(v, *value), op.rearms(v, *value, hysteresis)),
                _ => (false, false),
            }
        }
    }
}
