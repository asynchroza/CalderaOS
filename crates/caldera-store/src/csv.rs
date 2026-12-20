//! The log file.

use caldera_core::maths::compute_ror;
use caldera_core::model::{EventType, Roast};
use std::fmt::Write;

pub fn log(r: &Roast, ror_window: f64) -> String {
    let ror = r.event(EventType::Tp).map(|tp| compute_ror(&r.samples, ror_window, tp.t)).unwrap_or_default();
    let mut ror = ror.iter().peekable();

    // Each event goes on the first sample at or after it; any later than all go on the last.
    let mut names = vec![Vec::new(); r.samples.len()];
    for e in &r.events {
        let i = r.samples.iter().position(|s| s.t >= e.t).unwrap_or(r.samples.len().saturating_sub(1));
        if let Some(slot) = names.get_mut(i) {
            slot.push(e.kind.key());
        }
    }

    // The readings before charge are in the JSON file; this is the summary of them.
    let before = r.pre_charge.as_ref().map_or_else(String::new, |p| {
        let or_none = |v: Option<f64>| v.map_or_else(|| "none".into(), |v| v.to_string());
        format!(
            "# setpoint_c={} soak_s={} since_drop_s={} batch_in_session={} ready={}\n",
            or_none(p.setpoint),
            or_none(p.soak_seconds),
            or_none(p.seconds_since_last_drop),
            p.batch_in_session,
            p.ready
        )
    });
    let mut out = format!(
        "# CalderaOS roast log v1\n# roast={} machine={} started={}\n{before}t_s,bt_c,et_c,ror_c_per_min,heat_pct,air_pct,drum_pct,target_c,event\n",
        r.id, r.machine.id, r.started_at
    );
    for (s, events) in r.samples.iter().zip(names) {
        let rate = ror.next_if(|p| p.t <= s.t).map(|p| format!("{:.1}", p.v)).unwrap_or_default();
        let _ = writeln!(
            out,
            "{},{},{},{},{},{},{},{},{}",
            s.t,
            s.bt,
            s.et,
            rate,
            s.heat,
            s.air,
            s.drum,
            s.target,
            events.join(" ")
        );
    }
    out
}
