//! Profiles and following them: the file, its maths, charge detection and the followed roast.

use caldera_core::follow::{AutoHeat, DropReason, HeatInput, HeatPercent};
use caldera_core::model::*;
use caldera_core::profile::*;
use caldera_core::rules::*;
use caldera_core::session::*;
use caldera_core::settings::Settings;

const ID: &str = "p_ethiopia_light";

fn example() -> Profile {
    serde_json::from_str(include_str!("fixtures/ethiopia_light.json")).unwrap()
}

fn curve() -> Curve {
    Curve::new(&example().curve.unwrap().points)
}

fn planned(channel: Channel, t: f64) -> StepValue {
    let p = example();
    let (spec, plan) = p.followable().unwrap();
    value_at(plan.steps(channel), &|e| planned_time(&spec.points, e), t).unwrap()
}

// ----- the maths -----

#[test]
fn the_example_plan_gives_the_stated_values() {
    assert_eq!(planned(Channel::Heat, 30.0), StepValue::Percent(100.0));
    assert_eq!(planned(Channel::Heat, 70.0), StepValue::Percent(80.0));
    assert_eq!(planned(Channel::Heat, 90.0), StepValue::Percent(90.0));
    assert_eq!(planned(Channel::Heat, 180.0), AUTO);
    assert_eq!(planned(Channel::Drum, 135.0), StepValue::Percent(63.0));
    assert_eq!(planned(Channel::Air, 375.0), StepValue::Percent(50.0));
}

#[test]
fn the_curve_passes_through_its_points_without_overshooting() {
    let points = example().curve.unwrap().points;
    let c = curve();
    for p in &points {
        assert!((c.at(p.t) - p.bt).abs() < 1e-9, "{p:?}");
    }
    for w in points.windows(2) {
        let (lo, hi) = (w[0].bt.min(w[1].bt), w[0].bt.max(w[1].bt));
        let mut t = w[0].t;
        while t <= w[1].t {
            assert!(c.at(t) >= lo - 1e-9 && c.at(t) <= hi + 1e-9, "{t}");
            t += 1.0;
        }
    }
    assert_eq!(c.at(-10.0), 200.0);
    assert_eq!(c.at(2000.0), 208.0);
}

#[test]
fn the_preview_has_what_the_editor_draws() {
    let v = preview(&example()).unwrap();
    assert_eq!((v.tp_t, v.dry_t, v.fc_t, v.drop_t, v.drop_bt), (70.0, 270.0, 480.0, 585.0, 208.0));
    assert_eq!(v.curve.last().unwrap().t, 585.0);
    assert_eq!(v.ror.first().unwrap().t, 100.0);
    assert!((v.dtr - 105.0 / 585.0).abs() < 1e-9);
    let auto = v.lanes.heat.last().unwrap();
    assert_eq!((auto.from, auto.to, auto.start), (120.0, 585.0, None));
    let ramp = v.lanes.drum[0];
    assert_eq!((ramp.from, ramp.to, ramp.start, ramp.end), (0.0, 270.0, Some(70.0), Some(55.0)));
}

#[test]
fn a_file_is_written_back_as_it_was_read() {
    let p = example();
    let text = serde_json::to_string(&p).unwrap();
    assert_eq!(serde_json::from_str::<Profile>(&text).unwrap(), p);
    assert!(text.contains(r#""value":"auto""#) && text.contains(r#""interpolation":"monotone-cubic""#), "{text}");
}

#[test]
fn a_profile_from_before_curves_still_loads() {
    let old = r#"{"id":"p_1","name":"Old","referenceRoastId":"r_001","createdAt":"2026-12-01T10:00:00+00:00"}"#;
    let p: Profile = serde_json::from_str(old).unwrap();
    assert_eq!(p.reference_roast_id.as_deref(), Some("r_001"));
    assert!(p.followable().is_none() && p.validate().is_ok());
}

#[test]
fn unsound_profiles_are_refused() {
    let broken: [fn(&mut Profile); 6] = [
        |p| p.curve.as_mut().unwrap().points[1].t = 280.0,
        |p| p.curve.as_mut().unwrap().points[4].bt = 300.0,
        |p| {
            p.curve.as_mut().unwrap().points.remove(3);
        },
        |p| p.plan.as_mut().unwrap().air[0].value = AUTO,
        |p| p.plan.as_mut().unwrap().drum.clear(),
        |p| p.plan = None,
    ];
    for (i, spoil) in broken.iter().enumerate() {
        let mut p = example();
        spoil(&mut p);
        assert!(p.validate().is_err(), "case {i}");
        assert!(p.followable().is_none(), "case {i}");
    }
}

#[test]
fn a_past_roast_becomes_a_curve_and_the_controls_used() {
    let c = curve();
    let sample = |i: u32| {
        let t = f64::from(i);
        // A kink at 6:00 that the named points alone do not describe.
        let kink = if t > 270.0 && t < 480.0 { 6.0 * (1.0 - (t - 360.0).abs() / 100.0).max(0.0) } else { 0.0 };
        let heat = if t < 100.0 {
            100.0
        } else if t < 104.0 {
            90.0
        } else if t < 400.0 {
            70.0
        } else {
            50.0
        };
        Sample { t, bt: c.at(t) + kink, et: 220.0, heat, air: 30.0, drum: 60.0, target: 230.0 }
    };
    let event = |kind, t: f64| Event { kind, t, bt: Some(c.at(t)), auto: false, estimated: false };
    let roast = Roast {
        format: ROAST_FORMAT.into(),
        version: ROAST_VERSION,
        id: "r_001".into(),
        batch: 1,
        started_at: "now".into(),
        machine: MachineRef { id: "m".into(), name: "m".into(), connection: LinkKind::Usb },
        coffee: "Guji".into(),
        green_weight_g: 150.0,
        roasted_weight_g: None,
        profile_id: None,
        profile_revision: None,
        reference_roast_id: None,
        charge_detected: None,
        follow: None,
        pre_charge: None,
        units: Units::default(),
        events: vec![
            event(EventType::Charge, 0.0),
            event(EventType::Tp, 71.0),
            event(EventType::DryEnd, 270.0),
            event(EventType::FcStart, 480.0),
            event(EventType::Drop, 584.0),
        ],
        automations_run: Vec::new(),
        undone: Vec::new(),
        samples: (0..=584).map(sample).collect(),
        notes: String::new(),
    };
    let spec = curve_from_roast(&roast).unwrap();
    let named: Vec<(Role, f64)> =
        spec.points.iter().filter(|p| p.role != Role::Custom).map(|p| (p.role, p.t)).collect();
    assert_eq!(
        named,
        [(Role::Charge, 0.0), (Role::Tp, 70.0), (Role::DryEnd, 270.0), (Role::FcStart, 480.0), (Role::Drop, 585.0)]
    );
    let custom = spec.points.iter().filter(|p| p.role == Role::Custom).count();
    assert!((1..=4).contains(&custom), "{custom}");
    assert!(spec.points.iter().any(|p| (p.t - 360.0).abs() <= 15.0), "{:?}", spec.points);

    let plan = plan_from_roast(&roast, 585.0);
    let heat: Vec<(StepAt, StepValue)> = plan.heat.iter().map(|s| (s.at, s.value)).collect();
    // The 90% passed through on the way to 70% is one adjustment.
    assert_eq!(
        heat,
        [(0.0, 100.0), (100.0, 70.0), (400.0, 50.0)].map(|(t, v)| (StepAt::Time { t }, StepValue::Percent(v))).to_vec()
    );
    assert_eq!(plan.air.len(), 1);
    let mut p = example();
    p.curve = Some(spec);
    p.plan = Some(plan);
    p.validate().unwrap();

    // Heat eased down a percent at a time is one ramp; a wavering control is left where it was.
    let mut eased = roast.clone();
    for s in &mut eased.samples {
        s.heat = (80.0 - (s.t - 200.0).clamp(0.0, 120.0) / 3.0).round();
        s.air = if s.t as i64 % 2 == 0 { 42.0 } else { 43.0 };
    }
    let plan = plan_from_roast(&eased, 585.0);
    let heat: Vec<(f64, Transition)> = plan
        .heat
        .iter()
        .map(|s| match s.value {
            StepValue::Percent(v) => (v, s.transition),
            StepValue::Auto(_) => unreachable!(),
        })
        .collect();
    assert_eq!(heat, [(80.0, Transition::Hold), (75.0, Transition::Ramp), (40.0, Transition::Hold)]);
    assert_eq!(plan.air.len(), 1);
}

#[test]
fn auto_heat_changes_slowly_and_stays_in_range() {
    let c = curve();
    let mut heat = HeatPercent::default();
    let mut drive =
        |t: f64, bt: f64, current: f64| heat.drive(&HeatInput { curve: &c, t, bt, ror: None, current, max_heat: 80.0 });
    // Far too cold: up, but by no more than 10 % a second, and not past the limit.
    let mut at = 40.0;
    for i in 0..20 {
        let next = drive(200.0 + f64::from(i), c.at(200.0) - 40.0, at);
        assert!(next >= at && next - at <= 10.0 && next <= 80.0, "{at} -> {next}");
        at = next;
    }
    assert_eq!(at, 80.0);
    // Far too hot: down to nothing.
    for i in 20..40 {
        let next = drive(200.0 + f64::from(i), c.at(250.0) + 60.0, at);
        assert!(next <= at && at - next <= 10.0 && next >= 0.0, "{at} -> {next}");
        at = next;
    }
    assert_eq!(at, 0.0);
}

// ----- the followed roast -----

struct Rig {
    s: Session,
    now: f64,
    notices: Vec<Notice>,
}

impl Rig {
    fn new(profile: Profile, rules: Vec<Rule>) -> Rig {
        let mut s = Session::new(default_control_specs(), Settings::default(), rules);
        let mut setup = s.setup().clone();
        setup.profile_id = Some(profile.id.clone());
        s.set_setup(setup, Some(profile));
        Rig { s, now: 0.0, notices: Vec::new() }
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

    fn read(&mut self, dt: f64, bt: f64) -> Vec<(Channel, f64)> {
        self.now += dt;
        let effects = self.s.on_reading(self.now, Reading { bt, et: bt + 20.0, ..Reading::default() });
        self.take(effects)
    }

    /// Preheat, then hold steady at `bt`.
    fn preheat(&mut self, bt: f64) {
        self.read(0.5, bt);
        let effects = self.s.toggle_preheat(self.now);
        self.take(effects);
        for _ in 0..20 {
            self.read(0.5, bt);
        }
    }

    fn charge(&mut self) -> Vec<(Channel, f64)> {
        let effects = self.s.charge(self.now);
        self.take(effects)
    }

    fn view(&self) -> SessionView {
        self.s.view(self.now)
    }

    fn t(&self) -> f64 {
        self.view().t
    }

    /// A machine that does exactly what the profile says, until `t` seconds after charge.
    fn follow_to(&mut self, t: f64) {
        let c = curve();
        while self.t() < t {
            let bt = c.at(self.t() + 1.0);
            self.read(1.0, bt);
        }
    }

    fn controls(&self) -> (f64, f64, f64) {
        let c = self.view().controls;
        (c.heat, c.air, c.drum)
    }

    fn mode(&self, channel: Channel) -> ControlMode {
        self.view().follow.unwrap().controls.into_iter().find(|c| c.channel == channel).unwrap().mode
    }

    fn roast(&self) -> Roast {
        let m = MachineRef { id: "m".into(), name: "m".into(), connection: LinkKind::Usb };
        self.s.roast_so_far("r_001".into(), 1, "now".into(), m)
    }
}

fn following() -> Rig {
    let mut rig = Rig::new(example(), default_always_rules());
    rig.preheat(200.0);
    rig.charge();
    rig
}

#[test]
fn preheat_heats_to_the_charge_point() {
    let mut p = example();
    p.curve.as_mut().unwrap().points[0].bt = 210.0;
    let mut rig = Rig::new(p, Vec::new());
    rig.read(0.5, 100.0);
    let effects = rig.s.toggle_preheat(rig.now);
    let writes = rig.take(effects);
    assert!(writes.contains(&(Channel::Target, 210.0)), "{writes:?}");
    assert_eq!(rig.view().preheat.unwrap().target, 210.0);
    assert_eq!(rig.view().armed.unwrap().charge_bt, 210.0);
}

#[test]
fn the_beans_going_in_start_the_roast_from_that_moment() {
    let mut rig = Rig::new(example(), default_always_rules());
    rig.preheat(199.8);
    let went_in = rig.now;
    let mut bt = 199.8;
    while rig.s.phase() == Phase::Preheating {
        bt -= 2.0;
        rig.read(0.5, bt);
        assert!(rig.now - went_in < 5.0, "not detected");
    }
    assert_eq!(rig.now - went_in, 2.5, "the first reading 10° down");
    assert_eq!(rig.t(), 2.5, "0:00 is when the fall began");
    assert_eq!(rig.s.samples().first().unwrap().bt, 199.8);
    assert_eq!(rig.s.samples().len(), 6, "the readings during the fall are kept");
    assert!(rig
        .notices
        .contains(&Notice::FollowStarted { profile: "Ethiopia light – filter".into(), detected: true }));
    assert_eq!(rig.roast().charge_detected, Some(ChargeSource::Auto));
    // The charge steps and the every-roast target rule ran.
    assert_eq!(rig.controls(), (100.0, 30.0, 70.0));
    assert_eq!(rig.view().controls.target, 230.0);
}

#[test]
fn a_temperature_that_comes_back_was_not_a_charge() {
    let mut rig = Rig::new(example(), default_always_rules());
    rig.preheat(200.0);
    for bt in [196.0, 192.0, 188.0] {
        rig.read(1.0, bt);
    }
    assert_eq!(rig.s.phase(), Phase::Roasting);
    rig.read(5.0, 193.0);
    assert_eq!(rig.s.phase(), Phase::Roasting);
    rig.read(5.0, 198.0);
    assert_eq!(rig.s.phase(), Phase::Preheating);
    assert!(rig.notices.contains(&Notice::ChargeCancelled));
    assert_eq!(rig.controls(), (100.0, 30.0, 60.0), "back to the preheat values");
    assert!(rig.s.samples().is_empty());
}

#[test]
fn nothing_is_detected_unless_preheating_and_hot() {
    // Idle: nothing may start the heater on its own.
    let mut idle = Rig::new(example(), Vec::new());
    for bt in [200.0, 200.0, 190.0, 180.0, 170.0] {
        idle.read(1.0, bt);
    }
    assert_eq!(idle.s.phase(), Phase::Idle);
    // Preheating, but the drum is nowhere near the charge temperature.
    let mut cold = Rig::new(example(), Vec::new());
    cold.preheat(150.0);
    for bt in [145.0, 138.0, 130.0] {
        cold.read(1.0, bt);
    }
    assert_eq!(cold.s.phase(), Phase::Preheating);
    // Switched off in the profile.
    let mut p = example();
    p.charge.auto_detect.enabled = false;
    let mut off = Rig::new(p, Vec::new());
    off.preheat(200.0);
    for bt in [190.0, 180.0, 170.0] {
        off.read(1.0, bt);
    }
    assert_eq!(off.s.phase(), Phase::Preheating);
}

#[test]
fn slow_drift_is_not_a_charge() {
    let mut rig = Rig::new(example(), Vec::new());
    rig.preheat(200.0);
    for i in 0..60 {
        rig.read(1.0, 200.0 - f64::from(i) * 0.3);
    }
    assert_eq!(rig.s.phase(), Phase::Preheating);
}

#[test]
fn roasting_without_following_is_the_ordinary_screen() {
    let mut rig = Rig::new(example(), Vec::new());
    let mut setup = rig.s.setup().clone();
    setup.follow = false;
    rig.s.set_setup(setup, Some(example()));
    assert!(rig.view().armed.is_none());
    rig.preheat(200.0);
    assert!(rig.charge().is_empty());
    assert!(rig.view().follow.is_none() && rig.roast().follow.is_none());
}

#[test]
fn the_plan_is_carried_out_and_stages_are_marked() {
    let mut rig = following();
    rig.follow_to(30.0);
    assert_eq!(rig.controls(), (100.0, 30.0, 68.0));
    assert_eq!(rig.mode(Channel::Heat), ControlMode::Plan);
    rig.follow_to(90.0);
    assert_eq!(rig.controls().0, 90.0);
    rig.follow_to(200.0);
    assert_eq!(rig.mode(Channel::Heat), ControlMode::Auto);
    assert!(rig.view().follow.unwrap().deviation.unwrap().abs() < 0.01);

    rig.follow_to(275.0);
    let events = rig.view().events;
    let dry = events.iter().find(|e| e.kind == EventType::DryEnd).unwrap();
    assert!(dry.auto && !dry.estimated && (dry.t - 270.0).abs() <= 1.0, "{dry:?}");
    assert_eq!(rig.controls().1, 40.0);

    rig.follow_to(485.0);
    let fc = *rig.view().events.iter().find(|e| e.kind == EventType::FcStart).unwrap();
    assert!(fc.auto && fc.estimated && (fc.t - 480.0).abs() <= 1.0, "{fc:?}");
    assert_eq!(rig.view().next_stage, Some(EventType::FcStart), "a tap can still replace it");
    assert_eq!((rig.controls().1, rig.controls().2), (60.0, 45.0));

    // The tap replaces the estimate.
    let effects = rig.s.next_stage(rig.now);
    rig.take(effects);
    let tapped = *rig.view().events.iter().find(|e| e.kind == EventType::FcStart).unwrap();
    assert!(!tapped.auto && !tapped.estimated && tapped.t > fc.t);
    assert_eq!(rig.view().events.iter().filter(|e| e.kind == EventType::FcStart).count(), 1);
    assert_eq!(rig.view().next_stage, Some(EventType::Drop), "second crack is not offered");
}

fn first_crack(rig: &Rig) -> Option<Event> {
    rig.view().events.into_iter().find(|e| e.kind == EventType::FcStart)
}

fn dry_end(rig: &Rig) -> Option<Event> {
    rig.view().events.into_iter().find(|e| e.kind == EventType::DryEnd)
}

fn tap_first_crack(rig: &mut Rig) {
    let effects = rig.s.first_crack(rig.now);
    rig.take(effects);
}

/// The big button, which marks Dry end while that is the next stage.
fn tap_next(rig: &mut Rig) -> Vec<(Channel, f64)> {
    let effects = rig.s.next_stage(rig.now);
    rig.take(effects)
}

/// Heat is left out: on Auto it goes on moving.
fn air_drum(rig: &Rig) -> (f64, f64) {
    (rig.controls().1, rig.controls().2)
}

fn undo(rig: &mut Rig) -> Vec<(Channel, f64)> {
    assert!(rig.view().can_undo);
    let effects = rig.s.undo(rig.now);
    rig.take(effects)
}

#[test]
fn an_automatic_dry_end_is_undone_and_the_controls_go_back_until_it_is_marked() {
    let mut rig = following();
    rig.follow_to(275.0);
    assert!(dry_end(&rig).unwrap().auto);
    assert_eq!(rig.controls().1, 40.0, "air has moved on to the dry end step");
    let writes = undo(&mut rig);
    assert!(writes.contains(&(Channel::Air, 30.0)), "{writes:?}");
    assert_eq!(dry_end(&rig), None);
    assert_eq!(rig.view().next_stage, Some(EventType::DryEnd));
    assert_eq!(rig.view().follow.unwrap().waiting, [EventType::DryEnd]);
    // Neither the temperature nor the clock moves it on.
    rig.follow_to(420.0);
    assert_eq!((dry_end(&rig), rig.controls().1, rig.controls().2), (None, 30.0, 55.0));
    // Marked by hand, the plan's steps for it apply at once.
    let writes = tap_next(&mut rig);
    assert!(!dry_end(&rig).unwrap().auto);
    assert!(writes.contains(&(Channel::Air, 40.0)), "{writes:?}");
    assert!(rig.view().follow.unwrap().waiting.is_empty());
}

#[test]
fn undoing_mid_ramp_holds_the_value_it_had_not_the_ramps_end() {
    let mut rig = following();
    rig.follow_to(200.0);
    tap_next(&mut rig);
    assert_eq!((rig.controls().1, rig.controls().2), (40.0, 55.0), "an early dry end jumps");
    undo(&mut rig);
    let (_, air, drum) = rig.controls();
    assert_eq!(air, 30.0);
    assert!((58.0..=60.0).contains(&drum), "{drum}");
    rig.follow_to(260.0);
    assert_eq!((rig.controls().1, rig.controls().2), (air, drum));
}

#[test]
fn an_estimated_first_crack_is_undone_and_the_controls_wait_for_the_tap() {
    let mut rig = following();
    rig.follow_to(485.0);
    assert!(first_crack(&rig).unwrap().estimated);
    let before = air_drum(&rig);
    undo(&mut rig);
    assert_eq!((first_crack(&rig), air_drum(&rig)), (None, before));
    assert_eq!(rig.view().next_stage, Some(EventType::FcStart));
    rig.follow_to(505.0);
    assert_eq!((first_crack(&rig), air_drum(&rig)), (None, before));
    tap_first_crack(&mut rig);
    let heard = first_crack(&rig).unwrap();
    assert!(!heard.estimated && (heard.t - rig.t()).abs() <= 1.0, "{heard:?}");
}

#[test]
fn what_was_undone_and_held_is_in_the_roast() {
    let mut rig = following();
    rig.follow_to(275.0);
    let marked = dry_end(&rig).unwrap();
    let before = air_drum(&rig);
    undo(&mut rig);
    let at = rig.t();
    let log = rig.roast().undone;
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].event, marked, "the mark as it stood: automatic, with its time and bean temperature");
    assert_eq!(log[0].undone_at, at);
    let held = log[0].held.unwrap();
    assert_eq!((held.air, held.drum), (Some(30.0), Some(55.0)));
    assert_eq!(held.heat, None, "Heat was on Auto");
    assert_ne!(Some(before.0), held.air, "it records the values before the mark, not those after");
    assert_eq!(log[0].released_at, None);
    rig.follow_to(300.0);
    tap_next(&mut rig);
    let released = rig.roast().undone[0].released_at;
    assert_eq!(released, Some(rig.t()));
}

#[test]
fn marking_a_later_stage_ends_the_wait_of_an_earlier_one_in_the_record_too() {
    let mut rig = following();
    rig.follow_to(485.0);
    undo(&mut rig);
    undo(&mut rig);
    assert_eq!(rig.view().follow.unwrap().waiting.len(), 2);
    tap_first_crack(&mut rig);
    assert!(rig.view().follow.unwrap().waiting.is_empty());
    let log = rig.roast().undone;
    assert_eq!(log.iter().map(|u| u.event.kind).collect::<Vec<_>>(), [EventType::FcStart, EventType::DryEnd]);
    assert!(log.iter().all(|u| u.released_at == Some(rig.t())), "{log:?}");
}

#[test]
fn undoing_a_first_crack_tap_does_not_bring_back_the_estimate() {
    let mut rig = following();
    rig.follow_to(485.0);
    tap_first_crack(&mut rig);
    assert!(!first_crack(&rig).unwrap().estimated);
    undo(&mut rig);
    rig.follow_to(505.0);
    assert_eq!(first_crack(&rig), None);
}

#[test]
fn a_mistaken_early_tap_waits_for_the_real_one() {
    let mut rig = following();
    rig.follow_to(400.0);
    let before = air_drum(&rig);
    tap_first_crack(&mut rig);
    assert_eq!((rig.controls().1, rig.controls().2), (60.0, 45.0), "an early first crack jumps");
    undo(&mut rig);
    assert_eq!(air_drum(&rig), before);
    rig.follow_to(450.0);
    assert_eq!(air_drum(&rig), before);
    rig.follow_to(485.0);
    assert_eq!(first_crack(&rig), None, "no estimate while it waits for you");
    tap_first_crack(&mut rig);
    assert!(!first_crack(&rig).unwrap().auto);
}

#[test]
fn nothing_later_is_marked_while_dry_end_waits() {
    let mut rig = following();
    rig.follow_to(275.0);
    undo(&mut rig);
    rig.follow_to(490.0);
    assert_eq!(first_crack(&rig), None);
    tap_next(&mut rig);
    rig.follow_to(rig.t() + 2.0);
    assert!(first_crack(&rig).unwrap().estimated, "estimated once the way is clear");
}

#[test]
fn heat_on_auto_stays_on_auto_and_a_paused_control_is_left_alone() {
    let mut rig = following();
    rig.follow_to(275.0);
    assert_eq!(rig.mode(Channel::Heat), ControlMode::Auto);
    let effects = rig.s.set_control(rig.now, Channel::Air, 55.0);
    rig.take(effects);
    let writes = undo(&mut rig);
    assert_eq!(rig.mode(Channel::Heat), ControlMode::Auto);
    assert_eq!(rig.mode(Channel::Air), ControlMode::Paused);
    assert!(!writes.iter().any(|(c, _)| *c == Channel::Air), "{writes:?}");
    assert_eq!(rig.controls().1, 55.0);
}

#[test]
fn undoing_after_taking_over_sends_nothing() {
    let mut rig = following();
    rig.follow_to(275.0);
    rig.s.take_over(rig.now);
    let writes = undo(&mut rig);
    assert!(writes.is_empty(), "{writes:?}");
}

#[test]
fn a_late_stage_holds_the_ramp_and_an_early_one_jumps() {
    // Late: the beans stay under the dry end temperature past its planned time.
    let mut late = following();
    late.follow_to(100.0);
    while late.t() < 300.0 {
        let bt = curve().at(late.t().min(230.0));
        late.read(1.0, bt);
    }
    assert_eq!((late.controls().1, late.controls().2), (30.0, 55.0), "air waits, drum holds the ramp's end");
    late.read(1.0, 151.0);
    assert_eq!(late.controls().1, 40.0);
    // Early.
    let mut early = following();
    early.follow_to(200.0);
    early.read(1.0, 151.0);
    assert_eq!((early.controls().1, early.controls().2), (40.0, 55.0));
}

#[test]
fn drop_is_due_at_the_temperature_or_the_time_and_is_repeated() {
    let due = |rig: &Rig| rig.notices.iter().filter(|n| matches!(n, Notice::DropDue { .. })).count();
    let mut rig = following();
    rig.follow_to(500.0);
    rig.read(1.0, 208.2);
    assert_eq!(due(&rig), 1);
    assert_eq!(rig.view().follow.unwrap().drop.due, Some(DropReason::Bean));
    assert_eq!(rig.s.phase(), Phase::Roasting, "the drop itself is the user's");
    for _ in 0..59 {
        rig.read(1.0, 208.2);
    }
    assert_eq!(due(&rig), 1);
    rig.read(1.0, 208.2);
    assert_eq!(due(&rig), 2);

    let mut cool = following();
    cool.follow_to(100.0);
    while cool.t() < 585.0 {
        let bt = curve().at(cool.t()).min(200.0);
        cool.read(1.0, bt);
    }
    assert_eq!(cool.view().follow.unwrap().drop.due, Some(DropReason::Time));
}

#[test]
fn touching_a_control_pauses_only_that_one() {
    let mut rig = following();
    rig.follow_to(200.0);
    let effects = rig.s.set_control(rig.now, Channel::Air, 55.0);
    rig.take(effects);
    assert!(rig.notices.contains(&Notice::ControlPaused { channel: Channel::Air }));
    assert_eq!(rig.mode(Channel::Air), ControlMode::Paused);
    rig.follow_to(300.0);
    assert_eq!(rig.controls().1, 55.0, "stays where it was put");
    assert_eq!(rig.controls().2, 55.0, "the drum kept following");

    let effects = rig.s.resume_control(rig.now, Channel::Air);
    let writes = rig.take(effects);
    assert!(writes.iter().any(|w| w.0 == Channel::Air), "{writes:?}");
    assert_eq!(rig.mode(Channel::Air), ControlMode::Plan);
    let log = rig.roast().follow.unwrap();
    assert_eq!(log.paused_channels.len(), 1);
    assert!(log.paused_channels[0].to.is_some());
}

#[test]
fn take_over_and_follow_again() {
    let mut rig = following();
    rig.follow_to(200.0);
    let held = rig.controls();
    assert!(rig.s.take_over(rig.now).is_empty(), "the controls keep their values");
    rig.follow_to(300.0);
    assert_eq!(rig.controls(), held);
    assert_eq!(rig.mode(Channel::Drum), ControlMode::Manual);
    let samples = rig.s.samples().len();

    let effects = rig.s.follow_again(rig.now);
    let writes = rig.take(effects);
    assert!(writes.contains(&(Channel::Drum, 55.0)), "{writes:?}");
    assert_eq!(rig.controls().1, 43.0, "jumps to where the plan is now");
    assert_eq!(rig.s.samples().len(), samples);
    assert!(rig.s.samples().windows(2).all(|w| w[1].t - w[0].t <= 1.01), "no gap in the recording");

    let effects = rig.s.drop_beans(rig.now);
    rig.take(effects);
    let modes: Vec<FollowMode> = rig.roast().follow.unwrap().segments.iter().map(|s| s.mode).collect();
    assert_eq!(modes, [FollowMode::Following, FollowMode::Manual, FollowMode::Following]);
    assert_eq!(rig.controls(), (0.0, 100.0, 100.0), "the drop rule runs");
}

#[test]
fn cooling_the_machine_takes_over_so_the_heat_stays_off() {
    let mut rig = following();
    rig.follow_to(200.0);
    let effects = rig.s.start_cooldown(rig.now);
    rig.take(effects);
    rig.follow_to(260.0);
    assert_eq!(rig.controls().0, 0.0);
    assert_eq!(rig.mode(Channel::Heat), ControlMode::Manual);
}

fn rule(id: &str, trigger: Trigger, actions: Vec<Action>) -> Rule {
    Rule {
        id: id.into(),
        set: ID.into(),
        name: id.into(),
        enabled: true,
        locked: false,
        trigger,
        actions,
        repeat: Repeat::Once,
        hysteresis: None,
    }
}

#[test]
fn rules_leave_driven_controls_alone_but_safety_wins() {
    let dry = rule(
        "dry",
        Trigger::Event { event: EventType::DryEnd },
        vec![
            Action::Set { channel: Channel::Air, value: 90.0 },
            Action::Set { channel: Channel::Target, value: 240.0 },
            Action::Alert { message: "Dry".into(), level: Level::Info },
        ],
    );
    let mut rig = Rig::new(example(), vec![default_safety_rule(), dry]);
    rig.preheat(200.0);
    rig.charge();
    rig.follow_to(280.0);
    assert_eq!(rig.controls().1, 41.0, "the plan's air, not the rule's");
    assert_eq!(rig.view().controls.target, 240.0, "a control the plan does not drive is set");
    assert!(rig.notices.iter().any(|n| matches!(n, Notice::Alert { .. })));
    let runs = rig.roast().automations_run;
    let skipped = runs.iter().find(|r| r.skipped.as_deref() == Some("following")).unwrap();
    assert_eq!(skipped.actions, vec![Action::Set { channel: Channel::Air, value: 90.0 }]);
    assert_eq!(runs.iter().filter(|r| r.rule_id == "dry").count(), 2);

    // Air temperature over the limit: heat off, and the plan does not put it back.
    rig.now += 1.0;
    let effects = rig.s.on_reading(rig.now, Reading { bt: 160.0, et: 275.0, ..Reading::default() });
    rig.take(effects);
    assert_eq!(rig.controls().0, 0.0);
    assert_eq!(rig.mode(Channel::Heat), ControlMode::Safety);
    for _ in 0..5 {
        rig.now += 1.0;
        let effects = rig.s.on_reading(rig.now, Reading { bt: 160.0, et: 268.0, ..Reading::default() });
        rig.take(effects);
    }
    assert_eq!(rig.controls().0, 0.0, "still within the hysteresis");
    rig.read(1.0, 160.0);
    assert!(rig.controls().0 > 0.0, "Auto takes over again once it is clear");
}

#[test]
fn a_dropped_link_stops_the_plan_until_asked_to_follow_again() {
    let mut rig = following();
    rig.follow_to(200.0);
    let before = rig.controls();

    let effects = rig.s.on_connection(rig.now, false);
    rig.take(effects);
    assert!(rig.notices.contains(&Notice::FollowStopped));
    assert!(rig.s.on_tick(rig.now + 5.0).is_empty());

    let effects = rig.s.on_connection(rig.now, true);
    assert!(effects.is_empty());
    let c = curve();
    while rig.t() < 300.0 {
        let bt = c.at(rig.t() + 1.0);
        assert_eq!(rig.read(1.0, bt), vec![], "nothing is sent after reconnecting");
    }
    assert_eq!(rig.controls(), before);
    assert_eq!(rig.view().follow.unwrap().mode, FollowMode::Manual);

    let effects = rig.s.follow_again(rig.now);
    rig.take(effects);
    assert_eq!(rig.view().follow.unwrap().mode, FollowMode::Following);
    assert_eq!(rig.controls().2, 55.0);
}

#[test]
fn a_link_lost_just_after_charge_does_not_bring_the_preheat_back() {
    let mut rig = Rig::new(example(), default_always_rules());
    rig.preheat(200.0);
    for bt in [196.0, 190.0, 184.0] {
        rig.read(1.0, bt);
    }
    assert_eq!(rig.view().phase, Phase::Roasting);

    let effects = rig.s.on_connection(rig.now, false);
    rig.take(effects);
    rig.s.on_connection(rig.now, true);
    assert_eq!(rig.read(1.0, 200.0), vec![]);
    assert_eq!(rig.view().phase, Phase::Roasting);
}
