//! A profile: the bean curve to aim for and the plan for Heat, Air and Drum. This is the file
//! `profiles/<id>.json`, and the maths that reads it. Temperatures are °C, times are seconds
//! since charge.

use crate::maths::{detect_tp, RorPoint};
use crate::model::{Channel, EventType, Roast, Sample};
use crate::rules::Rule;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const PROFILE_FORMAT: &str = "calderaos.profile";
pub const PROFILE_VERSION: u32 = 1;

/// Curve points stay at least this far apart.
pub const MIN_GAP_S: f64 = 15.0;
pub const MAX_DROP_S: f64 = 900.0;
pub const MIN_BT: f64 = 60.0;
pub const MAX_BT: f64 = 260.0;
/// The controls a plan can drive.
pub const PLANNED: [Channel; 3] = [Channel::Heat, Channel::Air, Channel::Drum];

const ROR_WINDOW_S: f64 = 30.0;
const PREVIEW_STEP_S: f64 = 2.0;
const MAX_CUSTOM_POINTS: usize = 4;
/// A past roast gets no extra point where the curve is already this close to it.
const FIT_C: f64 = 1.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Charge,
    Tp,
    DryEnd,
    FcStart,
    Custom,
    Drop,
}

impl Role {
    fn event(self) -> Option<EventType> {
        match self {
            Role::Charge => Some(EventType::Charge),
            Role::Tp => Some(EventType::Tp),
            Role::DryEnd => Some(EventType::DryEnd),
            Role::FcStart => Some(EventType::FcStart),
            Role::Drop => Some(EventType::Drop),
            Role::Custom => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct Point {
    pub role: Role,
    pub t: f64,
    pub bt: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
pub enum Interpolation {
    #[default]
    #[serde(rename = "monotone-cubic")]
    #[ts(rename = "monotone-cubic")]
    MonotoneCubic,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct CurveSpec {
    #[serde(default)]
    pub interpolation: Interpolation,
    pub points: Vec<Point>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StepAt {
    Time { t: f64 },
    Stage { event: EventType },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
pub enum AutoWord {
    #[serde(rename = "auto")]
    #[ts(rename = "auto")]
    Auto,
}

/// A percentage, or `"auto"`: CalderaOS keeps the beans on the curve.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(untagged)]
pub enum StepValue {
    Percent(f64),
    Auto(AutoWord),
}

pub const AUTO: StepValue = StepValue::Auto(AutoWord::Auto);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Transition {
    #[default]
    Hold,
    Ramp,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct Step {
    pub at: StepAt,
    pub value: StepValue,
    #[serde(default)]
    pub transition: Transition,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct Plan {
    pub heat: Vec<Step>,
    pub air: Vec<Step>,
    pub drum: Vec<Step>,
}

impl Plan {
    /// The steps for one control; empty for a control that is never planned.
    pub fn steps(&self, channel: Channel) -> &[Step] {
        match channel {
            Channel::Heat => &self.heat,
            Channel::Air => &self.air,
            Channel::Drum => &self.drum,
            Channel::Target | Channel::Cooling => &[],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct FollowSettings {
    /// How far the beans may drift from the curve, and the width of the band on the graph.
    pub tolerance_c: f64,
    pub max_heat: f64,
}

impl Default for FollowSettings {
    fn default() -> Self {
        FollowSettings { tolerance_c: 3.0, max_heat: 100.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct AutoDetect {
    pub enabled: bool,
    /// The bean temperature falling this far within `within_s` means the beans went in.
    pub drop_c: f64,
    pub within_s: f64,
}

impl Default for AutoDetect {
    fn default() -> Self {
        AutoDetect { enabled: true, drop_c: 10.0, within_s: 5.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct ChargeSettings {
    pub auto_detect: AutoDetect,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct Origin {
    /// `blank`, `template` or `roast`.
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub id: Option<String>,
}

fn format_name() -> String {
    PROFILE_FORMAT.into()
}

fn version() -> u32 {
    PROFILE_VERSION
}

fn first_revision() -> u32 {
    1
}

/// A set of automation rules, and, when it has a curve and a plan, something that can be
/// followed. Profiles made before curves existed have only a reference roast.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    #[serde(default = "format_name")]
    pub format: String,
    #[serde(default = "version")]
    pub version: u32,
    pub id: String,
    /// Which version of this profile this is, from 1. Not `version`, which is the file format.
    #[serde(default = "first_revision")]
    pub revision: u32,
    pub name: String,
    #[serde(default)]
    pub machine_id: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub created_from: Option<Origin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reference_roast_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub curve: Option<CurveSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub plan: Option<Plan>,
    #[serde(default)]
    pub follow: FollowSettings,
    #[serde(default)]
    pub charge: ChargeSettings,
    /// Made for one roast (Roast again) and never written to disk.
    #[serde(default)]
    pub temporary: bool,
}

impl Profile {
    /// A profile with rules and a reference roast only.
    pub fn reference_only(id: String, name: String, reference_roast_id: String, created_at: String) -> Self {
        Profile {
            format: format_name(),
            version: version(),
            id,
            revision: first_revision(),
            name,
            machine_id: None,
            created_at,
            created_from: None,
            reference_roast_id: Some(reference_roast_id),
            curve: None,
            plan: None,
            follow: FollowSettings::default(),
            charge: ChargeSettings::default(),
            temporary: false,
        }
    }

    pub fn point(&self, role: Role) -> Option<Point> {
        self.curve.as_ref()?.points.iter().find(|p| p.role == role).copied()
    }

    /// The curve and plan, if both are there and sound enough to run a roaster from.
    pub fn followable(&self) -> Option<(&CurveSpec, &Plan)> {
        match (&self.curve, &self.plan) {
            (Some(curve), Some(plan)) if self.validate().is_ok() => Some((curve, plan)),
            _ => None,
        }
    }

    /// Why this file may not be saved or followed.
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("Give the profile a name".into());
        }
        let (curve, plan) = match (&self.curve, &self.plan) {
            (Some(c), Some(p)) => (c, p),
            (None, None) => return Ok(()),
            _ => return Err("A profile needs both a curve and a plan".into()),
        };
        let points = &curve.points;
        for role in [Role::Charge, Role::Tp, Role::DryEnd, Role::FcStart, Role::Drop] {
            if points.iter().filter(|p| p.role == role).count() != 1 {
                return Err("A curve has one each of Charge, Turning point, Dry end, First crack and Drop".into());
            }
        }
        let named: Vec<Role> = points.iter().map(|p| p.role).filter(|r| *r != Role::Custom).collect();
        if named != [Role::Charge, Role::Tp, Role::DryEnd, Role::FcStart, Role::Drop]
            || points.first().is_none_or(|p| p.role != Role::Charge || p.t != 0.0)
            || points.last().is_none_or(|p| p.role != Role::Drop)
        {
            return Err("The named points are out of order".into());
        }
        if points.windows(2).any(|w| w[1].t.partial_cmp(&(w[0].t + MIN_GAP_S)).is_none_or(|o| o.is_lt())) {
            return Err("Curve points must be in time order, at least 15 s apart".into());
        }
        if points.iter().any(|p| !(MIN_BT..=MAX_BT).contains(&p.bt)) {
            return Err("Curve temperatures must be between 60 and 260 °C".into());
        }
        if points.last().is_some_and(|p| p.t > MAX_DROP_S) {
            return Err("Drop cannot be later than 15:00".into());
        }
        for channel in PLANNED {
            let steps = plan.steps(channel);
            if steps.is_empty() {
                return Err("Every plan keeps at least one step".into());
            }
            for step in steps {
                match step.value {
                    StepValue::Percent(v) if !(0.0..=100.0).contains(&v) => {
                        return Err("Plan values must be between 0 and 100".into())
                    }
                    StepValue::Auto(_) if channel != Channel::Heat => return Err("Only Heat can be on Auto".into()),
                    _ => {}
                }
                if let StepAt::Time { t } = step.at {
                    if !(0.0..=MAX_DROP_S).contains(&t) {
                        return Err("Plan times must be between 0:00 and 15:00".into());
                    }
                }
            }
        }
        let f = self.follow;
        if !(f.tolerance_c > 0.0 && (0.0..=100.0).contains(&f.max_heat)) {
            return Err("The following settings are out of range".into());
        }
        let a = self.charge.auto_detect;
        if !(a.drop_c > 0.0 && a.within_s > 0.0) {
            return Err("The charge detection settings are out of range".into());
        }
        Ok(())
    }
}

// ----- versions -----

/// Would a roast run the same from either? Names and where a profile came from change nothing.
pub fn runs_the_same((a, a_rules): (&Profile, &[Rule]), (b, b_rules): (&Profile, &[Rule])) -> bool {
    let rule = |r: &Rule| (r.enabled, r.trigger.clone(), r.actions.clone(), r.repeat, r.hysteresis);
    a.machine_id == b.machine_id
        && a.reference_roast_id == b.reference_roast_id
        && a.curve == b.curve
        && a.plan == b.plan
        && a.follow == b.follow
        && a.charge == b.charge
        && a_rules.iter().map(rule).eq(b_rules.iter().map(rule))
}

// ----- maths -----

/// Monotone cubic interpolation (Fritsch–Carlson). It never overshoots between points, so the
/// curve cannot invent a dip or bump that was not drawn.
#[derive(Debug, Clone)]
pub struct Curve {
    points: Vec<(f64, f64)>,
    slopes: Vec<f64>,
}

impl Curve {
    /// `points` must be sorted by time.
    pub fn new(points: &[Point]) -> Curve {
        let points: Vec<(f64, f64)> = points.iter().map(|p| (p.t, p.bt)).collect();
        let n = points.len();
        if n < 2 {
            return Curve { slopes: vec![0.0; n], points };
        }
        let d: Vec<f64> = points.windows(2).map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0)).collect();
        let mut m = Vec::with_capacity(n);
        m.push(d[0]);
        for i in 1..n - 1 {
            m.push(if d[i - 1] * d[i] <= 0.0 { 0.0 } else { (d[i - 1] + d[i]) / 2.0 });
        }
        m.push(d[n - 2]);
        for i in 0..n - 1 {
            if d[i] == 0.0 {
                m[i] = 0.0;
                m[i + 1] = 0.0;
                continue;
            }
            let (a, b) = (m[i] / d[i], m[i + 1] / d[i]);
            let s = a * a + b * b;
            if s > 9.0 {
                let k = 3.0 / s.sqrt();
                m[i] = k * a * d[i];
                m[i + 1] = k * b * d[i];
            }
        }
        Curve { points, slopes: m }
    }

    /// The bean temperature at `x`. Holds the end values outside the curve.
    pub fn at(&self, x: f64) -> f64 {
        let Some(&(first_t, first_bt)) = self.points.first() else { return 0.0 };
        if x <= first_t {
            return first_bt;
        }
        for (i, w) in self.points.windows(2).enumerate() {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            if x <= x1 {
                let h = x1 - x0;
                let t = (x - x0) / h;
                let (t2, t3) = (t * t, t * t * t);
                return (2.0 * t3 - 3.0 * t2 + 1.0) * y0
                    + (t3 - 2.0 * t2 + t) * h * self.slopes[i]
                    + (-2.0 * t3 + 3.0 * t2) * y1
                    + (t3 - t2) * h * self.slopes[i + 1];
            }
        }
        self.points[self.points.len() - 1].1
    }

    /// The rate of rise the curve implies at `t`, °C per minute over 30 s.
    pub fn ror(&self, t: f64) -> f64 {
        (self.at(t) - self.at(t - ROR_WINDOW_S)) * (60.0 / ROR_WINDOW_S)
    }
}

/// The planned time of a named stage.
pub fn planned_time(points: &[Point], event: EventType) -> Option<f64> {
    points.iter().find(|p| p.role.event() == Some(event)).map(|p| p.t)
}

/// Steps in the order they happen, with their times. Steps at the same moment keep their list
/// order; a step for a stage with no time is left out.
fn timeline(steps: &[Step], stage: &dyn Fn(EventType) -> Option<f64>) -> Vec<(f64, Step)> {
    let mut list: Vec<(f64, Step)> = steps
        .iter()
        .filter_map(|&s| {
            let t = match s.at {
                StepAt::Time { t } => Some(t),
                StepAt::Stage { event } => stage(event),
            }?;
            Some((t, s))
        })
        .collect();
    // Stable, so ties keep the list order.
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    list
}

/// The value of one plan at `t`. Before the first step its value applies. HOLD keeps a step's
/// value until the next; RAMP moves in a straight line to the next step's value, arriving at its
/// time. A RAMP into an Auto step holds.
pub fn value_at(steps: &[Step], stage: &dyn Fn(EventType) -> Option<f64>, t: f64) -> Option<StepValue> {
    let list = timeline(steps, stage);
    let k = list.iter().rposition(|&(at, _)| at <= t).unwrap_or(0);
    let &(at, step) = list.get(k)?;
    let StepValue::Percent(value) = step.value else { return Some(step.value) };
    if step.transition == Transition::Ramp && t >= at {
        if let Some(&(next_at, Step { value: StepValue::Percent(next), .. })) = list.get(k + 1) {
            if next_at > at {
                let p = ((t - at) / (next_at - at)).min(1.0);
                return Some(StepValue::Percent((value + (next - value) * p).round()));
            }
        }
    }
    Some(step.value)
}

// ----- what the screens draw -----

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct CurvePoint {
    pub t: f64,
    pub bt: f64,
}

/// One flat or sloped piece of a plan.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct LaneSegment {
    pub from: f64,
    pub to: f64,
    /// `None` while on Auto.
    pub start: Option<f64>,
    pub end: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct Lanes {
    pub heat: Vec<LaneSegment>,
    pub air: Vec<LaneSegment>,
    pub drum: Vec<LaneSegment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProfilePreview {
    pub curve: Vec<CurvePoint>,
    /// The rate of rise the curve implies, from 30 s after the turning point.
    pub ror: Vec<RorPoint>,
    pub tp_t: f64,
    pub dry_t: f64,
    pub fc_t: f64,
    pub fc_bt: f64,
    pub drop_t: f64,
    pub drop_bt: f64,
    /// Development time ratio, 0..1.
    pub dtr: f64,
    pub lanes: Lanes,
}

fn lane(steps: &[Step], points: &[Point], end: f64) -> Vec<LaneSegment> {
    let list = timeline(steps, &|e| planned_time(points, e));
    let mut out = Vec::new();
    for (i, &(at, step)) in list.iter().enumerate() {
        let from = if i == 0 { 0.0 } else { at.min(end) };
        let next = list.get(i + 1);
        let to = next.map_or(end, |n| n.0.min(end));
        if to <= from {
            continue;
        }
        let (start, finish) = match step.value {
            StepValue::Auto(_) => (None, None),
            StepValue::Percent(v) => {
                let toward = match next {
                    Some(&(_, Step { value: StepValue::Percent(n), .. })) if step.transition == Transition::Ramp => n,
                    _ => v,
                };
                (Some(v), Some(toward))
            }
        };
        out.push(LaneSegment { from, to, start, end: finish });
    }
    out
}

/// Everything the editor and the Roast screen draw from a profile.
pub fn preview(profile: &Profile) -> Result<ProfilePreview, String> {
    profile.validate()?;
    let (spec, plan) = profile.followable().ok_or("This profile has no curve")?;
    let points = &spec.points;
    let curve = Curve::new(points);
    let at = |role| profile.point(role).ok_or("This profile is missing a point");
    let (tp, dry, fc, drop) = (at(Role::Tp)?, at(Role::DryEnd)?, at(Role::FcStart)?, at(Role::Drop)?);
    let times = |from: f64| {
        let count = ((drop.t - from) / PREVIEW_STEP_S).floor().max(0.0) as usize;
        (0..=count).map(move |i| from + i as f64 * PREVIEW_STEP_S).filter(move |&t| t < drop.t).chain([drop.t])
    };
    Ok(ProfilePreview {
        curve: times(0.0).map(|t| CurvePoint { t, bt: curve.at(t) }).collect(),
        ror: times(tp.t + ROR_WINDOW_S).map(|t| RorPoint { t, v: curve.ror(t) }).collect(),
        tp_t: tp.t,
        dry_t: dry.t,
        fc_t: fc.t,
        fc_bt: fc.bt,
        drop_t: drop.t,
        drop_bt: drop.bt,
        dtr: (drop.t - fc.t) / drop.t,
        lanes: Lanes {
            heat: lane(&plan.heat, points, drop.t),
            air: lane(&plan.air, points, drop.t),
            drum: lane(&plan.drum, points, drop.t),
        },
    })
}

// ----- from a past roast -----

fn nearest(samples: &[Sample], t: f64) -> Option<&Sample> {
    samples.iter().min_by(|a, b| (a.t - t).abs().total_cmp(&(b.t - t).abs()))
}

fn round5(t: f64) -> f64 {
    (t / 5.0).round() * 5.0
}

/// The curve of a past roast: its marked events as the named points, and more points where the
/// curve bends most.
pub fn curve_from_roast(roast: &Roast) -> Result<CurveSpec, String> {
    let samples = &roast.samples;
    let too_short = || "That roast is too short to copy".to_string();
    let first = samples.first().ok_or_else(too_short)?;
    let last = samples.last().ok_or_else(too_short)?;
    let marked = |k| roast.event(k).map(|e| (e.t, e.bt.or_else(|| nearest(samples, e.t).map(|s| s.bt))));
    let clamp_bt = |bt: f64| bt.round().clamp(MIN_BT, MAX_BT);
    let (drop_t, drop_bt) = marked(EventType::Drop).unwrap_or((last.t, Some(last.bt)));
    let drop_t = round5(drop_t);
    if drop_t > MAX_DROP_S {
        return Err("That roast is longer than 15 minutes, the longest a profile can be".into());
    }
    if drop_t < 4.0 * MIN_GAP_S {
        return Err(too_short());
    }

    let tp = marked(EventType::Tp)
        .or_else(|| detect_tp(samples).map(|p| (p.t, Some(p.bt))))
        .or_else(|| samples.iter().min_by(|a, b| a.bt.total_cmp(&b.bt)).map(|s| (s.t, Some(s.bt))));
    // A stage that was never marked is put where the curve passed its usual temperature.
    let crossing =
        |limit: f64, after: f64| samples.iter().find(|s| s.t > after && s.bt >= limit).map(|s| (s.t, Some(s.bt)));
    let (tp_t, tp_bt) = tp.ok_or_else(too_short)?;
    let dry = marked(EventType::DryEnd).or_else(|| crossing(150.0, tp_t)).unwrap_or((drop_t * 0.45, None));
    let fc = marked(EventType::FcStart).or_else(|| crossing(196.0, dry.0)).unwrap_or((drop_t * 0.82, None));

    let mut named = [
        (Role::Charge, 0.0, marked(EventType::Charge).and_then(|c| c.1).unwrap_or(first.bt)),
        (Role::Tp, tp_t, tp_bt.unwrap_or(first.bt)),
        (Role::DryEnd, dry.0, dry.1.or_else(|| nearest(samples, dry.0).map(|s| s.bt)).unwrap_or(150.0)),
        (Role::FcStart, fc.0, fc.1.or_else(|| nearest(samples, fc.0).map(|s| s.bt)).unwrap_or(196.0)),
        (Role::Drop, drop_t, drop_bt.unwrap_or(last.bt)),
    ];
    // In order and far enough apart, leaving room for those still to come.
    for i in 1..named.len() - 1 {
        let earliest = named[i - 1].1 + MIN_GAP_S;
        let latest = drop_t - (named.len() - 1 - i) as f64 * MIN_GAP_S;
        named[i].1 = round5(named[i].1).clamp(earliest, latest.max(earliest));
    }
    let mut points: Vec<Point> = named.iter().map(|&(role, t, bt)| Point { role, t, bt: clamp_bt(bt) }).collect();

    let tp_at = points[1].t;
    for _ in 0..MAX_CUSTOM_POINTS {
        let curve = Curve::new(&points);
        let worst = samples
            .iter()
            .filter(|s| s.t > tp_at && s.t < drop_t)
            .filter(|s| points.iter().all(|p| (p.t - round5(s.t)).abs() >= MIN_GAP_S))
            .max_by(|a, b| (a.bt - curve.at(a.t)).abs().total_cmp(&(b.bt - curve.at(b.t)).abs()));
        let Some(s) = worst.filter(|s| (s.bt - curve.at(s.t)).abs() > FIT_C) else { break };
        let i = points.partition_point(|p| p.t < s.t);
        points.insert(i, Point { role: Role::Custom, t: round5(s.t), bt: clamp_bt(s.bt) });
    }
    Ok(CurveSpec { interpolation: Interpolation::MonotoneCubic, points })
}

/// The controls as they were run, on the plan's 5 % steps. A gradual change becomes one RAMP.
/// Nothing is set to Auto: the roast is replayed as it was.
pub fn plan_from_roast(roast: &Roast, end: f64) -> Plan {
    /// Changes closer together than this were one adjustment.
    const SETTLE_S: f64 = 10.0;
    const GRID: f64 = 5.0;
    /// A control wavering by less than this has not been moved.
    const MOVED: f64 = 4.0;
    /// Three or more small changes the same way, no further apart than this, are a ramp.
    const RAMP_GAP_S: f64 = 30.0;
    let steps = |value: &dyn Fn(&Sample) -> f64| {
        let mut changes: Vec<(f64, f64)> = Vec::new();
        for s in roast.samples.iter().filter(|s| s.t <= end) {
            let raw = value(s).clamp(0.0, 100.0);
            let v = (raw / GRID).round() * GRID;
            match changes.last_mut() {
                None => changes.push((0.0, v)),
                Some(last) if (raw - last.1).abs() < MOVED => {}
                Some(last) if s.t - last.0 < SETTLE_S => last.1 = v,
                Some(_) => changes.push((s.t, v)),
            }
        }
        changes.dedup_by(|b, a| a.1 == b.1);

        let small = |a: (f64, f64), b: (f64, f64)| b.0 - a.0 <= RAMP_GAP_S && (b.1 - a.1).abs() <= 2.0 * GRID;
        let step = |(t, v): (f64, f64), transition| Step {
            at: StepAt::Time { t: round5(t).min(MAX_DROP_S) },
            value: StepValue::Percent(v),
            transition,
        };
        let mut plan = Vec::new();
        let mut i = 0;
        while i < changes.len() {
            let mut j = i;
            while j + 1 < changes.len()
                && small(changes[j], changes[j + 1])
                && (j == i || (changes[j + 1].1 > changes[j].1) == (changes[j].1 > changes[j - 1].1))
            {
                j += 1;
            }
            if j >= i + 2 {
                plan.push(step(changes[i], Transition::Ramp));
                plan.push(step(changes[j], Transition::Hold));
                i = j + 1;
            } else {
                plan.push(step(changes[i], Transition::Hold));
                i += 1;
            }
        }
        plan
    };
    Plan { heat: steps(&|s| s.heat), air: steps(&|s| s.air), drum: steps(&|s| s.drum) }
}
