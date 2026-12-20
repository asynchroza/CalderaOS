//! Cooling the machine: the schedule, and when a run stops.

use caldera_core::cooldown::{eta, Schedule};
use caldera_core::model::*;
use caldera_core::rules::*;
use caldera_core::session::*;
use caldera_core::settings::{CooldownSettings, Settings};
use std::collections::VecDeque;

fn specs() -> Vec<ControlSpec> {
    let mut specs = default_control_specs();
    specs.push(ControlSpec::switch(Channel::Cooling));
    specs
}

/// A roaster that does what it is told, unless `deaf`.
struct Rig {
    s: Session,
    now: f64,
    et: f64,
    machine: Controls,
    deaf: bool,
    /// Every command sent to the machine, with when.
    sent: Vec<(f64, Channel, f64)>,
    notices: Vec<Notice>,
}

impl Rig {
    fn with(settings: Settings, rules: Vec<Rule>) -> Rig {
        let mut rig = Rig {
            s: Session::new(specs(), settings, rules),
            now: 0.0,
            et: 210.0,
            machine: Controls { heat: 60.0, air: 20.0, drum: 60.0, target: 200.0, cooling: 0.0 },
            deaf: false,
            sent: Vec::new(),
            notices: Vec::new(),
        };
        rig.read(0.5);
        rig
    }

    fn new() -> Rig {
        Rig::with(Settings::default(), Vec::new())
    }

    fn take(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Write { channel, value } => {
                    self.sent.push((self.now, channel, value));
                    if !self.deaf {
                        self.machine.set(channel, value);
                    }
                }
                Effect::Notice(n) => self.notices.push(n),
            }
        }
    }

    fn read(&mut self, dt: f64) {
        self.now += dt;
        let m = self.machine;
        let reading = Reading {
            bt: self.et - 18.0,
            et: self.et,
            heat: Some(m.heat),
            air: Some(m.air),
            drum: Some(m.drum),
            target: Some(m.target),
            cooling: Some(m.cooling),
        };
        let effects = self.s.on_reading(self.now, reading);
        self.take(effects);
    }

    /// Two readings a second while the air cools at `per_s`.
    fn run(&mut self, seconds: f64, per_s: f64) {
        for _ in 0..(seconds * 2.0) as usize {
            self.et -= per_s * 0.5;
            self.read(0.5);
        }
    }

    fn start(&mut self) {
        let effects = self.s.start_cooldown(self.now);
        self.take(effects);
    }

    fn cooling(&self) -> bool {
        self.s.view(self.now).cooldown.is_some()
    }

    fn to(&self, channel: Channel) -> Vec<f64> {
        self.sent.iter().filter(|w| w.1 == channel).map(|w| w.2).collect()
    }
}

fn levels(settings: CooldownSettings, drum_now: f64, temperatures: &[f64]) -> Vec<(f64, f64)> {
    let mut schedule = Schedule::new(settings, temperatures[0], drum_now);
    temperatures.iter().map(|&et| schedule.values(et)).map(|l| (l.air, l.drum)).collect()
}

#[test]
fn values_fall_linearly_and_never_rise_again() {
    // 210 → 50 is the whole way; 130 is half of it.
    let seen = levels(CooldownSettings::default(), 60.0, &[210.0, 130.0, 180.0, 90.0, 200.0]);
    assert_eq!(seen, [(100.0, 60.0), (65.0, 40.0), (65.0, 40.0), (48.0, 30.0), (48.0, 30.0)]);
}

#[test]
fn everything_is_off_at_the_finish_temperature_and_stays_off() {
    let seen = levels(CooldownSettings::default(), 60.0, &[210.0, 50.1, 50.0, 80.0]);
    assert_eq!(seen, [(100.0, 60.0), (30.0, 20.0), (0.0, 0.0), (0.0, 0.0)]);
}

#[test]
fn current_keeps_the_drums_speed_and_never_speeds_it_up() {
    let settings = CooldownSettings::default();
    assert_eq!(levels(settings, 85.0, &[210.0])[0].1, 85.0);
    // Slower than the lowest setting of 20 %: it stays where it is.
    assert_eq!(levels(settings, 5.0, &[210.0, 130.0]), [(100.0, 5.0), (65.0, 5.0)]);
    assert_eq!(levels(settings, 0.0, &[210.0])[0].1, 0.0);
}

#[test]
fn settings_are_held_to_their_limits() {
    let mut s = CooldownSettings {
        finish_c: 10.0,
        hot_c: 400.0,
        air_start: 20.0,
        air_min: 30.0,
        drum_start: Some(140.0),
        drum_min: 120.0,
        ..CooldownSettings::default()
    };
    s.sanitise();
    assert_eq!((s.finish_c, s.hot_c), (30.0, 150.0));
    // The lowest follows the start down.
    assert_eq!((s.air_start, s.air_min), (20.0, 20.0));
    assert_eq!((s.drum_start, s.drum_min), (Some(100.0), 100.0));
}

#[test]
fn time_left_needs_twenty_seconds_of_cooling() {
    let history = |points: &[(f64, f64)]| points.iter().copied().collect::<VecDeque<_>>();
    assert_eq!(eta(&history(&[(0.0, 200.0), (19.0, 190.0)]), 50.0), None);
    assert_eq!(eta(&history(&[(0.0, 200.0), (40.0, 180.0)]), 50.0), Some(260.0));
    assert_eq!(eta(&history(&[(0.0, 200.0), (40.0, 200.2)]), 50.0), None);
}

#[test]
fn heat_off_goes_first_and_commands_are_a_second_apart() {
    let mut rig = Rig::new();
    rig.start();
    rig.run(10.0, 1.0);
    let channels: Vec<_> = rig.sent.iter().take(2).map(|w| (w.1, w.2)).collect();
    assert_eq!(channels[0], (Channel::Heat, 0.0));
    assert_eq!(channels[1], (Channel::Air, 100.0));
    assert!(rig.sent.windows(2).all(|w| w[1].0 - w[0].0 >= 1.0), "{:?}", rig.sent);
    assert!(rig.to(Channel::Heat).iter().all(|&v| v == 0.0));
    // The drum was already at its starting speed, so it is first told something once it slows.
    assert!(rig.to(Channel::Drum).iter().all(|&v| v < 60.0));
    assert!(rig.notices.contains(&Notice::CooldownStarted));
}

#[test]
fn it_finishes_with_everything_off() {
    let mut rig = Rig::new();
    rig.start();
    rig.run(200.0, 1.0);
    assert!(!rig.cooling());
    assert_eq!((rig.machine.heat, rig.machine.air, rig.machine.drum), (0.0, 0.0, 0.0));
    assert_eq!(rig.notices.iter().filter(|n| **n == Notice::CooldownDone).count(), 1);
    let air = rig.to(Channel::Air);
    assert!(air.windows(2).all(|w| w[1] <= w[0]), "{air:?}");
}

#[test]
fn stop_leaves_air_and_drum_as_they_are() {
    let mut rig = Rig::new();
    rig.start();
    rig.run(60.0, 1.0);
    let (air, drum, commands) = (rig.machine.air, rig.machine.drum, rig.sent.len());
    let effects = rig.s.stop_cooldown();
    rig.take(effects);
    assert_eq!(rig.notices.last(), Some(&Notice::CooldownStopped { air, drum }));
    rig.run(30.0, 1.0);
    assert_eq!(rig.sent.len(), commands);
}

#[test]
fn a_change_by_hand_ends_it_and_is_applied() {
    let mut rig = Rig::new();
    rig.start();
    rig.run(5.0, 1.0);
    let effects = rig.s.set_control(rig.now, Channel::Air, 45.0);
    rig.take(effects);
    assert!(!rig.cooling());
    assert_eq!(rig.machine.air, 45.0);
    assert!(rig.notices.contains(&Notice::CooldownInterrupted { channel: Channel::Air }));
}

#[test]
fn the_tray_fan_does_not_end_it() {
    let mut rig = Rig::new();
    rig.start();
    let effects = rig.s.set_control(rig.now, Channel::Cooling, 1.0);
    rig.take(effects);
    assert!(rig.cooling());
}

#[test]
fn preheat_and_charge_end_it_without_asking() {
    let mut preheat = Rig::new();
    preheat.start();
    let effects = preheat.s.toggle_preheat(preheat.now);
    preheat.take(effects);
    assert!(!preheat.cooling());
    assert_eq!(preheat.s.phase(), Phase::Preheating);
    assert_eq!(preheat.machine.heat, 100.0);

    let mut charge = Rig::new();
    charge.start();
    let effects = charge.s.charge(charge.now);
    charge.take(effects);
    assert!(!charge.cooling());
    assert_eq!(charge.s.phase(), Phase::Roasting);
}

#[test]
fn starting_during_a_preheat_ends_the_preheat() {
    let mut rig = Rig::new();
    let effects = rig.s.toggle_preheat(rig.now);
    rig.take(effects);
    rig.start();
    assert_eq!(rig.s.phase(), Phase::Idle);
    assert_eq!(rig.machine.heat, 0.0);
}

#[test]
fn a_disconnect_ends_it_for_good() {
    let mut rig = Rig::new();
    rig.start();
    let effects = rig.s.on_connection(rig.now, false);
    rig.take(effects);
    let commands = rig.sent.len();
    rig.run(10.0, 1.0);
    assert!(!rig.cooling());
    assert_eq!(rig.sent.len(), commands);
    assert!(rig.s.view(rig.now).hot);
}

#[test]
fn a_roast_goes_on_recording_and_automations_set_nothing() {
    let at_drop = default_always_rules();
    let mut rig = Rig::with(Settings::default(), at_drop);
    let effects = rig.s.charge(rig.now);
    rig.take(effects);
    rig.run(5.0, 0.0);
    rig.start();
    rig.run(30.0, 1.0);
    let samples = rig.s.samples().len();
    let before = rig.sent.len();
    let effects = rig.s.drop_beans(rig.now);
    rig.take(effects);
    assert_eq!(rig.s.phase(), Phase::Cooling);
    assert!(rig.cooling());
    assert!(samples > 60);
    // "Cool down after drop" would have set Air and Drum to 100 %; only the tray fan goes on.
    let after: Vec<_> = rig.sent[before..].iter().map(|w| w.1).collect();
    assert_eq!(after, [Channel::Cooling]);
    let roast = rig.s.roast_so_far(
        "r".into(),
        1,
        String::new(),
        MachineRef { id: "m".into(), name: "M".into(), connection: LinkKind::Usb },
    );
    assert!(roast.automations_run.iter().any(|r| r.skipped.as_deref() == Some("cooling down")));
}

#[test]
fn a_roaster_that_does_not_respond_is_tried_four_times_then_reported() {
    let mut rig = Rig::new();
    rig.deaf = true;
    rig.start();
    rig.run(30.0, 0.0);
    assert_eq!(rig.to(Channel::Heat).len(), 4);
    assert_eq!(rig.notices.iter().filter(|n| **n == Notice::CooldownStalled).count(), 1);
    assert!(rig.cooling(), "it does not end by itself");
    assert!(rig.s.view(rig.now).cooldown.unwrap().stalled);

    rig.deaf = false;
    rig.s.retry_cooldown();
    rig.run(5.0, 0.0);
    assert_eq!((rig.machine.heat, rig.machine.air), (0.0, 100.0));
    assert!(!rig.s.view(rig.now).cooldown.unwrap().stalled);
}

#[test]
fn a_safety_rule_keeps_its_control() {
    let mut safety = default_safety_rule();
    safety.actions = vec![Action::Set { channel: Channel::Air, value: 100.0 }];
    safety.trigger = Trigger::Temp { probe: Probe::Et, op: Op::Ge, value: 200.0 };
    let settings = Settings {
        cooldown: CooldownSettings { air_start: 50.0, ..CooldownSettings::default() },
        ..Settings::default()
    };
    let mut rig = Rig::with(settings, vec![safety]);
    rig.start();
    rig.run(8.0, 0.0);
    assert_eq!(rig.machine.air, 100.0);
}

#[test]
fn hot_and_ready_to_cool_follow_the_air_temperature() {
    let mut rig = Rig::new();
    assert!(rig.s.view(rig.now).hot);
    rig.et = 59.0;
    rig.read(0.5);
    let view = rig.s.view(rig.now);
    assert!(!view.hot && view.can_cool_down);
    rig.et = 50.0;
    rig.read(0.5);
    assert!(!rig.s.view(rig.now).can_cool_down);
    rig.start();
    assert!(!rig.cooling());
    assert!(rig.sent.is_empty());
}

#[test]
fn changed_settings_apply_to_the_next_run_and_not_this_one() {
    let mut rig = Rig::new();
    rig.start();
    let mut changed = Settings::default();
    changed.cooldown.finish_c = 100.0;
    changed.cooldown.air_start = 40.0;
    rig.s.set_settings(changed);
    rig.run(5.0, 0.0);
    let run = rig.s.view(rig.now).cooldown.expect("still running");
    assert_eq!((run.finish_c, rig.machine.air), (50.0, 100.0));

    let effects = rig.s.stop_cooldown();
    rig.take(effects);
    rig.start();
    rig.run(5.0, 0.0);
    let run = rig.s.view(rig.now).cooldown.expect("running again");
    assert_eq!((run.finish_c, rig.machine.air), (100.0, 40.0));
}
