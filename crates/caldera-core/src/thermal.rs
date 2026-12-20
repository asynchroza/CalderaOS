//! The machine's heat from one batch to the next: what was recorded before charge, whether it
//! is ready for beans, and whether a followed roast is drifting from the one it copies.
//!
//! The bean probe settles long before the drum does, so readiness looks at the air temperature,
//! the closest a machine without a drum probe comes to the heat stored in its walls.

use crate::maths::{detect_tp, TurningPoint};
use crate::model::{EventType, Roast, Sample};
use crate::profile::{Curve, Profile, Role};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use ts_rs::TS;

/// How much of the time before charge is recorded.
pub const KEPT_S: f64 = 180.0;
/// Roasts further apart than this do not warm each other up enough to count as one session.
pub const SESSION_GAP_S: f64 = 3600.0;
/// Steady air may wander this much, peak to trough...
const WANDER_C: f64 = 4.0;
/// ...but not drift by more than this a minute.
const DRIFT_C_PER_MIN: f64 = 1.0;
/// A reference roast says nothing about this preheat if it was charged further off than this.
pub const REFERENCE_CHARGE_C: f64 = 5.0;
/// Bean temperatures at which a followed roast is compared with its reference.
const CHECKPOINTS_C: [f64; 4] = [120.0, 150.0, 170.0, 190.0];

// ----- before charge -----

/// One reading taken before charge. `t` is negative: seconds before the beans went in.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct PreSample {
    pub t: f64,
    pub bt: f64,
    pub et: f64,
}

/// What state the machine was in when a roast was charged.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PreCharge {
    pub samples: Vec<PreSample>,
    /// The preheat temperature asked for; empty if there was no preheat.
    pub setpoint: Option<f64>,
    /// How long the beans' probe had been at that temperature.
    pub soak_seconds: Option<f64>,
    pub seconds_since_last_drop: Option<f64>,
    /// 1 for the first roast of a session.
    pub batch_in_session: u32,
    /// Was the machine showing ready to charge?
    pub ready: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Before {
    pub now: f64,
    pub bt: f64,
    pub et: f64,
    pub ready: bool,
}

/// The last few minutes of readings.
#[derive(Debug, Default)]
pub struct History(VecDeque<Before>);

impl History {
    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn push(&mut self, now: f64, bt: f64, et: f64) {
        self.0.push_back(Before { now, bt, et, ready: false });
        while self.0.front().is_some_and(|first| now - first.now > KEPT_S) {
            self.0.pop_front();
        }
    }

    /// Notes what was shown for the latest reading.
    pub fn mark_ready(&mut self, ready: bool) {
        if let Some(last) = self.0.back_mut() {
            last.ready = ready;
        }
    }

    /// The readings up to the moment of charge, and whether the machine was ready then.
    pub fn until(&self, charged_at: f64) -> (Vec<PreSample>, bool) {
        let before = self.0.iter().filter(|r| r.now <= charged_at);
        let ready = before.clone().next_back().is_some_and(|r| r.ready);
        let round = |t: f64| (t * 100.0).round() / 100.0;
        (before.map(|r| PreSample { t: round(r.now - charged_at), bt: r.bt, et: r.et }).collect(), ready)
    }

    /// The air temperature, if it has held still for the last `hold_s`.
    pub fn steady_air(&self, hold_s: f64) -> Option<f64> {
        let now = self.0.back()?.now;
        let from = now - hold_s;
        // The readings have to reach back over the whole time, not just part of it.
        self.0.front().filter(|r| r.now <= from)?;
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        let mut halves = [(0.0, 0.0); 2];
        for r in self.0.iter().filter(|r| r.now >= from) {
            (lo, hi) = (lo.min(r.et), hi.max(r.et));
            let half = &mut halves[usize::from(r.now > now - hold_s / 2.0)];
            *half = (half.0 + r.et, half.1 + 1.0);
        }
        let [earlier, later] = halves.map(|(sum, n)| (n > 0.0).then(|| sum / n));
        let (earlier, later) = (earlier?, later?);
        // The halves' means are half the hold apart.
        let allowed = DRIFT_C_PER_MIN * hold_s / 2.0 / 60.0;
        (hi - lo <= WANDER_C && (later - earlier).abs() <= allowed).then_some(later)
    }
}

/// Whether the machine is ready for beans, and if not, what it is waiting for.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Readiness {
    /// The bean probe has not settled yet.
    #[default]
    Heating,
    /// The air temperature is still moving, so the drum is still taking up or giving off heat.
    Soaking,
    /// Steady, but not where the reference roast was at charge. Positive is hotter.
    AirOff {
        by_c: f64,
    },
    Ready,
}

// ----- the reference roast -----

/// What a past roast says a repeat of it should look like.
#[derive(Debug, Clone)]
pub struct Reference {
    pub id: String,
    pub charge_bt: f64,
    pub charge_et: f64,
    tp: Option<(f64, f64)>,
    samples: Vec<Sample>,
}

impl Reference {
    pub fn from_roast(roast: &Roast) -> Option<Reference> {
        let first = roast.samples.first()?;
        let tp = match roast.event(EventType::Tp) {
            Some(e) => e.bt.map(|bt| (e.t, bt)),
            None => detect_tp(&roast.samples).map(|tp| (tp.t, tp.bt)),
        };
        Some(Reference {
            id: roast.id.clone(),
            charge_bt: first.bt,
            charge_et: first.et,
            tp,
            samples: roast.samples.clone(),
        })
    }
}

// ----- drift -----

/// How a followed roast differed from its reference at one checkpoint.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Drift {
    /// The bean temperature of the checkpoint; empty for the turning point.
    pub checkpoint_c: Option<f64>,
    /// `false` when the reference was there by now and this roast is not.
    pub reached: bool,
    /// Positive is behind the reference, negative ahead.
    pub late_s: f64,
    /// How much hotter the beans turned. Turning point only.
    pub bt_c: Option<f64>,
    /// How much hotter the air is than the reference's was at this checkpoint.
    pub et_c: Option<f64>,
}

#[derive(Debug, Clone, Copy)]
struct Checkpoint {
    /// `None` is the turning point.
    at: Option<f64>,
    t: f64,
    bt: f64,
    et: Option<f64>,
}

/// The checkpoints a followed roast has still to pass.
#[derive(Debug, Default)]
pub struct DriftWatch(VecDeque<Checkpoint>);

impl DriftWatch {
    /// Compares with the roast the profile was made from, or with its curve if that is gone.
    pub fn new(profile: &Profile, curve: &Curve, reference: Option<&Reference>) -> DriftWatch {
        let mut points = VecDeque::new();
        if let Some(r) = reference {
            let Some((tp_t, tp_bt)) = r.tp else { return DriftWatch::default() };
            points.push_back(Checkpoint { at: None, t: tp_t, bt: tp_bt, et: None });
            for c in CHECKPOINTS_C {
                if let Some(s) = r.samples.iter().find(|s| s.t > tp_t && s.bt >= c) {
                    points.push_back(Checkpoint { at: Some(c), t: s.t, bt: c, et: Some(s.et) });
                }
            }
        } else if let (Some(tp), Some(drop)) = (profile.point(Role::Tp), profile.point(Role::Drop)) {
            points.push_back(Checkpoint { at: None, t: tp.t, bt: tp.bt, et: None });
            for c in CHECKPOINTS_C {
                let mut times = (tp.t as u32..=drop.t as u32).map(f64::from);
                if let Some(t) = times.find(|&t| curve.at(t) >= c) {
                    points.push_back(Checkpoint { at: Some(c), t, bt: c, et: None });
                }
            }
        }
        DriftWatch(points)
    }

    /// The next checkpoint this reading settles, if the roast is further off there than allowed.
    pub fn check(
        &mut self,
        t: f64,
        bt: f64,
        et: f64,
        tp: Option<TurningPoint>,
        allowed_s: f64,
        allowed_c: f64,
    ) -> Option<Drift> {
        // Nothing is compared before the beans turn: until then they read hotter than all of them.
        let tp = tp?;
        let next = *self.0.front()?;
        let drift = match next.at {
            None => Drift {
                checkpoint_c: None,
                reached: true,
                late_s: tp.t - next.t,
                bt_c: Some(tp.bt - next.bt),
                et_c: None,
            },
            Some(c) if bt >= c => Drift {
                checkpoint_c: next.at,
                reached: true,
                late_s: t - next.t,
                bt_c: None,
                et_c: next.et.map(|was| et - was),
            },
            // Said as soon as it is known, rather than when the beans at last get there.
            Some(_) if t - next.t > allowed_s => {
                Drift { checkpoint_c: next.at, reached: false, late_s: t - next.t, bt_c: None, et_c: None }
            }
            Some(_) => return None,
        };
        self.0.pop_front();
        let off =
            drift.late_s.abs() > allowed_s || [drift.bt_c, drift.et_c].iter().flatten().any(|v| v.abs() > allowed_c);
        off.then_some(drift)
    }
}
