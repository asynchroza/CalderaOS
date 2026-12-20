//! One roast's recording: samples, events, turning point and automations.
//! Both the live session and the rule preview are built on this, so they cannot drift apart.

use crate::maths::{compute_ror, detect_tp, RorPoint, TurningPoint};
use crate::model::{AutomationRun, Event, EventType, Sample};
use crate::rules::{Engine, EvalContext, Firing, Rule, Scope};
use std::collections::HashMap;

/// The order in which the next-stage button advances.
pub fn next_stage(last_marked: EventType) -> EventType {
    match last_marked {
        EventType::Charge | EventType::Tp => EventType::DryEnd,
        EventType::DryEnd => EventType::FcStart,
        EventType::FcStart => EventType::ScStart,
        EventType::ScStart | EventType::Drop => EventType::Drop,
    }
}

#[derive(Debug, Clone, Default)]
pub struct Tracker {
    pub samples: Vec<Sample>,
    pub events: Vec<Event>,
    pub engine: Engine,
    pub automations_run: Vec<AutomationRun>,
    pub turning_point: Option<TurningPoint>,
}

impl Tracker {
    pub fn event(&self, kind: EventType) -> Option<&Event> {
        self.events.iter().find(|e| e.kind == kind)
    }

    /// The latest stage reached, which decides what the next-stage button marks. An estimate
    /// does not count, so that the button can still record the real thing.
    pub fn last_stage(&self) -> EventType {
        let reached = self.events.iter().rev().find(|e| !e.estimated && e.kind != EventType::Tp);
        reached.map_or(EventType::Charge, |e| e.kind)
    }

    pub fn event_times(&self) -> HashMap<EventType, f64> {
        let mut times: HashMap<_, _> = self.events.iter().map(|e| (e.kind, e.t)).collect();
        if let Some(tp) = self.turning_point {
            times.entry(EventType::Tp).or_insert(tp.t);
        }
        times
    }

    /// Rate of rise, empty until `window` seconds after the turning point.
    pub fn ror(&self, window: f64) -> Vec<RorPoint> {
        match self.event_times().get(&EventType::Tp) {
            Some(tp) => compute_ror(&self.samples, window, *tp),
            None => Vec::new(),
        }
    }

    pub fn push_sample(&mut self, sample: Sample) {
        if self.samples.last().is_some_and(|s| sample.t <= s.t) {
            return;
        }
        self.samples.push(sample);
    }

    /// Runs turning-point detection. Returns the TP the first time it is confirmed.
    pub fn update_turning_point(&mut self) -> Option<TurningPoint> {
        if self.turning_point.is_some() {
            return None;
        }
        self.turning_point = detect_tp(&self.samples);
        self.turning_point
    }

    pub fn add_event(&mut self, event: Event) {
        self.events.push(event);
        // Stable: events that share a time keep the order they were marked in.
        self.events.sort_by(|a, b| a.t.total_cmp(&b.t));
    }

    /// Removes the most recent event the user marked, except charge.
    pub fn undo(&mut self) -> Option<Event> {
        let i = self.events.iter().rposition(|e| !e.auto && e.kind != EventType::Charge)?;
        Some(self.events.remove(i))
    }

    pub fn evaluate(
        &mut self,
        rules: &[&Rule],
        scope: Scope,
        cause: Option<EventType>,
        t: f64,
        latest: Option<(f64, f64)>,
        ror_window: f64,
    ) -> Vec<Firing> {
        let times = self.event_times();
        let ror = self.ror(ror_window).last().map(|p| p.v);
        let ctx =
            EvalContext { scope, cause, t, bt: latest.map(|l| l.0), et: latest.map(|l| l.1), ror, event_times: &times };
        let firings = self.engine.evaluate(rules, &ctx);
        if scope != Scope::SafetyOnly {
            self.automations_run.extend(firings.iter().map(|f| AutomationRun {
                rule_id: f.rule.id.clone(),
                t: f.t,
                actions: f.rule.actions.clone(),
                skipped: None,
            }));
        }
        firings
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Preview {
    Off,
    Never,
    At { t: f64, bt: f64 },
}

/// Where each rule would first fire on a recorded roast, found by replaying that roast
/// through the same tracker and engine the live roast uses.
pub fn preview(rules: &[Rule], samples: &[Sample], events: &[Event], ror_window: f64) -> Vec<Preview> {
    let on: Vec<&Rule> = rules.iter().filter(|r| r.is_on()).collect();
    let mut tracker = Tracker::default();
    let mut first: HashMap<String, (f64, f64)> = HashMap::new();
    // The turning point is detected from the samples, as it is live.
    let mut pending: Vec<&Event> = events.iter().filter(|e| e.kind != EventType::Tp).collect();
    pending.sort_by(|a, b| a.t.total_cmp(&b.t));
    let mut pending = pending.into_iter().peekable();
    let mut scope = Scope::Roasting;

    let record = |firings: Vec<Firing>, bt: f64, first: &mut HashMap<String, (f64, f64)>| {
        for f in firings {
            first.entry(f.rule.id).or_insert((f.t, bt));
        }
    };

    for s in samples {
        tracker.push_sample(*s);
        let latest = Some((s.bt, s.et));
        while pending.peek().is_some_and(|e| e.t <= s.t) {
            let e = pending.next().expect("peeked");
            tracker.add_event(*e);
            if e.kind == EventType::Drop {
                scope = Scope::Cooling;
            }
            let fired = tracker.evaluate(&on, scope, Some(e.kind), e.t, latest, ror_window);
            record(fired, s.bt, &mut first);
        }
        if scope == Scope::Cooling {
            break;
        }
        if tracker.update_turning_point().is_some() {
            let fired = tracker.evaluate(&on, scope, Some(EventType::Tp), s.t, latest, ror_window);
            record(fired, s.bt, &mut first);
        }
        let fired = tracker.evaluate(&on, scope, None, s.t, latest, ror_window);
        record(fired, s.bt, &mut first);
    }
    // Live, an event is marked between readings, so the last ones (usually Drop) can be
    // later than every sample.
    if let Some(s) = samples.last() {
        for e in pending {
            tracker.add_event(*e);
            if e.kind == EventType::Drop {
                scope = Scope::Cooling;
            }
            let fired = tracker.evaluate(&on, scope, Some(e.kind), e.t, Some((s.bt, s.et)), ror_window);
            record(fired, s.bt, &mut first);
        }
    }

    rules
        .iter()
        .map(|r| {
            if !r.is_on() {
                Preview::Off
            } else {
                first.get(&r.id).map_or(Preview::Never, |&(t, bt)| Preview::At { t, bt })
            }
        })
        .collect()
}
