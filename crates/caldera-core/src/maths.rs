//! Roast maths.

use crate::model::{Event, EventType, Sample};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const ROR_SMOOTH: usize = 5;
pub const TP_RISE_C: f64 = 1.0;
pub const TP_HOLD_S: f64 = 10.0;
/// Charged below this, the drum is cold: temperature only rises and there is no dip to wait for.
pub const COLD_CHARGE_C: f64 = 100.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct RorPoint {
    pub t: f64,
    /// °C per minute.
    pub v: f64,
}

/// Rate of rise over `window` seconds, then a centred moving average over 5 points.
/// Nothing is produced before `start_t + window`.
pub fn compute_ror(samples: &[Sample], window: f64, start_t: f64) -> Vec<RorPoint> {
    let mut raw = Vec::new();
    for (i, s) in samples.iter().enumerate() {
        if s.t < start_t + window {
            continue;
        }
        let mut j = i;
        while j > 0 && samples[j].t > s.t - window {
            j -= 1;
        }
        let dt = s.t - samples[j].t;
        if dt <= 0.0 {
            continue;
        }
        raw.push(RorPoint { t: s.t, v: (s.bt - samples[j].bt) * 60.0 / dt });
    }
    let half = ROR_SMOOTH / 2;
    (0..raw.len())
        .map(|k| {
            let a = k.saturating_sub(half);
            let b = (k + half).min(raw.len() - 1);
            let sum: f64 = raw[a..=b].iter().map(|p| p.v).sum();
            RorPoint { t: raw[k].t, v: sum / (b - a + 1) as f64 }
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TurningPoint {
    pub t: f64,
    pub bt: f64,
    pub confirmed_at: f64,
}

/// The lowest bean temperature after charge, confirmed once BT has stayed at least 1 °C above
/// it for 10 s. A flat bottom (several equal readings) is marked at its middle.
///
/// On a hot drum the temperature must first have fallen. Otherwise a slight rise before the
/// beans land would count as the turning point and arm bean rules against the drum's heat.
pub fn detect_tp(samples: &[Sample]) -> Option<TurningPoint> {
    let mut first = 0;
    let mut last = 0;
    let mut above_since: Option<f64> = None;
    for (i, s) in samples.iter().enumerate() {
        let min = samples[first].bt;
        if i == 0 || s.bt < min {
            first = i;
            last = i;
            above_since = None;
        } else if s.bt == min && last + 1 == i {
            last = i;
        } else if s.bt >= min + TP_RISE_C {
            let since = *above_since.get_or_insert(s.t);
            let charged_at = samples[0].bt;
            let turned = charged_at - min >= TP_RISE_C || charged_at < COLD_CHARGE_C;
            if s.t - since >= TP_HOLD_S && turned {
                let mid = &samples[first + (last - first) / 2];
                return Some(TurningPoint { t: mid.t, bt: mid.bt, confirmed_at: s.t });
            }
        } else {
            above_since = None;
        }
    }
    None
}

/// Which phase a roast is in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum PhaseName {
    #[default]
    Drying,
    Maillard,
    Development,
}

/// The phase times of a roast and each one's share of it. Everything that shows phases (the live
/// screen, History, the graph dialog, the exports) reads this, so the numbers always agree.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Phases {
    /// Seconds since charge: now, or the drop once dropped.
    pub total: f64,
    /// Dropped, so none of this changes any more.
    pub finished: bool,
    pub current: PhaseName,
    pub drying: Option<f64>,
    pub maillard: Option<f64>,
    /// `None` until first crack, whether it was tapped or the profile marked it.
    pub development: Option<f64>,
    /// Each phase's part of `total`, in percent. After rounding for display they may not add up
    /// to 100, and that is fine.
    pub drying_share: Option<f64>,
    pub maillard_share: Option<f64>,
    pub development_share: Option<f64>,
    /// Development time ratio, 0..1.
    pub dtr: Option<f64>,
}

/// Drying = charge→dry end, Maillard = dry end→first crack, Development = first crack→drop
/// (or `now_t` while the roast is running). A stage marked after the end is ignored.
pub fn phases(events: &[Event], now_t: f64) -> Phases {
    let end = events.iter().find(|e| e.kind == EventType::Drop).map_or(now_t, |e| e.t);
    let at = |k: EventType| events.iter().find(|e| e.kind == k && e.t <= end).map(|e| e.t);
    let total = end.max(0.0);
    let (dry, fc) = (at(EventType::DryEnd), at(EventType::FcStart));
    let share = |seconds: Option<f64>| seconds.filter(|_| total > 0.0).map(|s| s / total * 100.0);
    let drying = Some(dry.unwrap_or(total));
    let maillard = dry.map(|d| fc.unwrap_or(total) - d);
    let development = fc.map(|f| total - f);
    Phases {
        total,
        finished: events.iter().any(|e| e.kind == EventType::Drop),
        current: match (dry, fc) {
            (_, Some(_)) => PhaseName::Development,
            (Some(_), None) => PhaseName::Maillard,
            (None, None) => PhaseName::Drying,
        },
        drying,
        maillard,
        development,
        drying_share: share(drying),
        maillard_share: share(maillard),
        development_share: share(development),
        dtr: share(development).map(|v| v / 100.0),
    }
}

/// Weight loss in percent, to one decimal place.
pub fn weight_loss(green_g: f64, roasted_g: f64) -> Option<f64> {
    if green_g <= 0.0 || roasted_g <= 0.0 {
        return None;
    }
    Some(((green_g - roasted_g) / green_g * 1000.0).round() / 10.0)
}

/// `m:ss`
pub fn fmt_time(sec: f64) -> String {
    let s = sec.round().max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}
