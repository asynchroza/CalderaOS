//! Roast maths (spec §5). Behaviour matches `docs/spec/assets/chart.js`.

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

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct Phases {
    pub total: f64,
    pub drying: Option<f64>,
    pub maillard: Option<f64>,
    pub development: Option<f64>,
    /// Development time ratio, 0..1.
    pub dtr: Option<f64>,
}

/// Drying = charge→dry end, Maillard = dry end→first crack, Development = first crack→drop
/// (or `now_t` while the roast is running).
pub fn phases(events: &[Event], now_t: f64) -> Phases {
    let at = |k: EventType| events.iter().find(|e| e.kind == k).map(|e| e.t);
    let end = at(EventType::Drop).unwrap_or(now_t);
    let dry = at(EventType::DryEnd);
    let fc = at(EventType::FcStart);
    let mut out = Phases { total: end, ..Phases::default() };
    out.drying = dry.or((end > 0.0).then_some(end));
    out.maillard = dry.map(|d| fc.unwrap_or(end) - d);
    if let Some(fc) = fc {
        out.development = Some(end - fc);
        if end > 0.0 {
            out.dtr = Some((end - fc) / end);
        }
    }
    out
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
