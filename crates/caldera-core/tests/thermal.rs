//! Keeping one batch like the next: what is recorded before charge, when the machine is ready,
//! the next batch's preheat, and warnings against the reference roast.

use caldera_core::model::*;
use caldera_core::profile::Profile;
use caldera_core::session::*;
use caldera_core::settings::Settings;
use caldera_core::thermal::{Drift, Readiness, Reference};

fn example() -> Profile {
    serde_json::from_str(include_str!("fixtures/ethiopia_light.json")).unwrap()
}

struct Rig {
    s: Session,
    now: f64,
    notices: Vec<Notice>,
}

impl Rig {
    fn with(settings: Settings) -> Rig {
        Rig { s: Session::new(default_control_specs(), settings, Vec::new()), now: 0.0, notices: Vec::new() }
    }

    fn new() -> Rig {
        Rig::with(Settings::default())
    }

    fn take(&mut self, effects: Vec<Effect>) -> Vec<(Channel, f64)> {
        let mut writes = Vec::new();
        for e in effects {
            match e {
                Effect::Write { channel, value } => {
                    self.s.write_confirmed(channel, value);
                    writes.push((channel, value));
                }
                Effect::Notice(n) => self.notices.push(n),
            }
        }
        writes
    }

    fn read(&mut self, bt: f64, et: f64) {
        self.now += 1.0;
        let effects = self.s.on_reading(self.now, Reading { bt, et, ..Reading::default() });
        self.take(effects);
    }

    fn hold(&mut self, seconds: u32, bt: f64, et: f64) {
        for _ in 0..seconds {
            self.read(bt, et);
        }
    }

    fn toggle_preheat(&mut self) -> Vec<(Channel, f64)> {
        let effects = self.s.toggle_preheat(self.now);
        self.take(effects)
    }

    fn charge(&mut self) {
        let effects = self.s.charge(self.now);
        self.take(effects);
    }

    fn drop_and_reset(&mut self) {
        let effects = self.s.drop_beans(self.now);
        self.take(effects);
        self.s.reset();
    }

    fn preheat(&self) -> PreheatView {
        self.s.view(self.now).preheat.unwrap()
    }

    fn roast(&self) -> Roast {
        let m = MachineRef { id: "m".into(), name: "m".into(), connection: LinkKind::Usb };
        self.s.roast_so_far("r_001".into(), 1, "now".into(), m)
    }

    /// Follows the example profile, whose reference roast was charged with this air temperature.
    fn follow(&mut self, reference: Option<Roast>) {
        let p = example();
        let mut setup = self.s.setup().clone();
        setup.profile_id = Some(p.id.clone());
        setup.reference_roast_id = reference.as_ref().map(|r| r.id.clone());
        self.s.set_reference(reference.as_ref().and_then(Reference::from_roast));
        self.s.set_setup(setup, Some(p));
    }

    fn drifts(&self) -> Vec<Drift> {
        let found = self.notices.iter().filter_map(|n| match n {
            Notice::Drifting { drift } => Some(*drift),
            _ => None,
        });
        found.collect()
    }
}

/// A roast that turns at 90 °C at 1:00 and then climbs 0.5 °C a second, air 40 °C above.
fn bean(t: f64) -> f64 {
    if t <= 60.0 {
        200.0 - 110.0 * t / 60.0
    } else {
        90.0 + 0.5 * (t - 60.0)
    }
}

fn reference(charge_et: f64) -> Roast {
    let mut rig = Rig::new();
    rig.read(200.0, charge_et);
    rig.charge();
    for t in 1..=300 {
        rig.read(bean(f64::from(t)), bean(f64::from(t)) + 40.0);
    }
    rig.roast()
}

#[test]
fn a_bean_probe_at_temperature_is_not_enough_while_the_air_is_still_moving() {
    let mut rig = Rig::new();
    rig.read(200.0, 200.0);
    rig.toggle_preheat();
    for i in 0..120 {
        rig.read(200.0, 200.0 + f64::from(i) * 0.1);
    }
    assert_eq!(rig.preheat().readiness, Readiness::Soaking);
    assert!(!rig.preheat().ready);
    assert!(rig.notices.is_empty());
    rig.hold(70, 200.0, 212.0);
    assert!(rig.preheat().ready);
    assert_eq!(rig.notices, [Notice::PreheatReady { target: 200.0 }]);
    // It can stop being ready, and is only announced once.
    rig.hold(5, 200.0, 225.0);
    assert!(!rig.preheat().ready);
    rig.hold(70, 200.0, 212.0);
    assert_eq!(rig.notices.len(), 1);
}

#[test]
fn ready_needs_the_air_the_reference_roast_was_charged_at() {
    let mut rig = Rig::new();
    rig.follow(Some(reference(210.0)));
    rig.read(200.0, 216.0);
    rig.toggle_preheat();
    rig.hold(90, 200.0, 216.0);
    assert_eq!(rig.preheat().air_target, Some(210.0));
    assert_eq!(rig.preheat().readiness, Readiness::AirOff { by_c: 6.0 });
    rig.hold(90, 200.0, 211.0);
    assert!(rig.preheat().ready);
}

#[test]
fn charging_early_is_allowed_but_said_and_recorded() {
    let mut rig = Rig::new();
    rig.read(200.0, 210.0);
    rig.toggle_preheat();
    rig.hold(10, 200.0, 210.0);
    rig.charge();
    assert_eq!(rig.s.phase(), Phase::Roasting);
    assert!(rig.notices.contains(&Notice::ChargedEarly { waiting: Readiness::Heating }));
    assert!(!rig.roast().pre_charge.unwrap().ready);
}

#[test]
fn the_time_before_charge_is_recorded_with_the_roast() {
    let mut rig = Rig::new();
    rig.hold(200, 150.0, 160.0);
    rig.toggle_preheat();
    rig.hold(100, 200.0, 210.0);
    rig.charge();
    let p = rig.roast().pre_charge.unwrap();
    assert_eq!((p.samples[0].t, p.samples.last().unwrap().t), (-180.0, 0.0));
    assert_eq!((p.setpoint, p.soak_seconds), (Some(200.0), Some(99.0)));
    assert_eq!((p.batch_in_session, p.seconds_since_last_drop, p.ready), (1, None, true));
    assert!(!rig.notices.iter().any(|n| matches!(n, Notice::ChargedEarly { .. })));
}

#[test]
fn later_batches_are_counted_and_can_preheat_lower() {
    let mut settings = Settings::default();
    settings.consistency.next_batch_offset_c = 3.0;
    let mut rig = Rig::with(settings);
    rig.read(200.0, 210.0);
    assert!(rig.toggle_preheat().contains(&(Channel::Target, 200.0)), "the first batch is as set");
    rig.charge();
    rig.drop_and_reset();
    rig.hold(600, 180.0, 190.0);
    assert!(rig.toggle_preheat().contains(&(Channel::Target, 197.0)));
    assert_eq!((rig.preheat().target, rig.preheat().offset_c, rig.preheat().batch_in_session), (197.0, 3.0, 2));
    rig.hold(5, 197.0, 210.0);
    rig.charge();
    let p = rig.roast().pre_charge.unwrap();
    assert_eq!((p.batch_in_session, p.seconds_since_last_drop, p.setpoint), (2, Some(605.0), Some(197.0)));
    // After a long enough break the machine is cold again.
    rig.drop_and_reset();
    rig.now += 3600.0;
    rig.read(20.0, 20.0);
    assert!(rig.toggle_preheat().contains(&(Channel::Target, 200.0)));
    assert_eq!(rig.preheat().batch_in_session, 1);
}

#[test]
fn a_drop_from_before_the_app_started_still_counts() {
    let mut rig = Rig::new();
    rig.s.remember_drop(-600.0, 2);
    rig.read(200.0, 210.0);
    rig.toggle_preheat();
    assert_eq!(rig.preheat().batch_in_session, 3);
}

#[test]
fn a_roast_like_its_reference_is_not_warned_about() {
    let mut rig = Rig::new();
    rig.follow(Some(reference(210.0)));
    rig.read(200.0, 210.0);
    rig.charge();
    for t in 1..=280 {
        rig.read(bean(f64::from(t)), bean(f64::from(t)) + 40.0);
    }
    assert_eq!(rig.drifts(), []);
}

#[test]
fn a_hotter_batch_is_warned_about_at_the_checkpoints() {
    let mut rig = Rig::new();
    rig.follow(Some(reference(210.0)));
    rig.read(200.0, 210.0);
    rig.charge();
    // 20 s ahead of the reference from the turning point on, with hotter air.
    for t in 1..=280 {
        let ahead = if t > 60 { bean(f64::from(t) + 20.0) } else { bean(f64::from(t)) };
        rig.read(ahead, ahead + 52.0);
    }
    let drifts = rig.drifts();
    let at_150 = drifts.iter().find(|d| d.checkpoint_c == Some(150.0)).unwrap();
    assert_eq!((at_150.late_s, at_150.reached), (-20.0, true));
    assert!(at_150.et_c.unwrap() > 5.0);
    assert_eq!(rig.s.view(rig.now).follow.unwrap().drift, drifts.last().copied());
}

#[test]
fn a_slow_batch_is_warned_about_before_it_gets_there() {
    let mut rig = Rig::new();
    rig.follow(Some(reference(210.0)));
    rig.read(200.0, 210.0);
    rig.charge();
    // Stuck at 100 °C after turning.
    for t in 1..=200 {
        let bt = bean(f64::from(t)).min(100.0);
        rig.read(bt, bt + 40.0);
    }
    let late = rig.drifts().into_iter().find(|d| d.checkpoint_c == Some(120.0)).unwrap();
    assert_eq!((late.reached, late.late_s), (false, 9.0));
}

#[test]
fn without_a_reference_roast_the_curve_is_compared() {
    let mut rig = Rig::new();
    rig.follow(None);
    rig.read(200.0, 210.0);
    rig.charge();
    for t in 1..=200 {
        let bt = bean(f64::from(t)).min(100.0);
        rig.read(bt, bt + 40.0);
    }
    assert!(rig.drifts().iter().any(|d| d.checkpoint_c == Some(120.0) && !d.reached && d.et_c.is_none()));
}
