//! How the roast state machine and the automation rules must behave.

use caldera_core::model::*;
use caldera_core::rules::*;
use caldera_core::session::*;
use caldera_core::settings::Settings;
use caldera_core::tracker::{preview, Preview};
use serde_json::Value;

const GUJI: &str = "p_guji_light";

fn reference() -> (Vec<Sample>, Vec<Event>) {
    let f: Value = serde_json::from_str(include_str!("fixtures/mock.json")).unwrap();
    (
        serde_json::from_value(f["reference"]["samples"].clone()).unwrap(),
        serde_json::from_value(f["reference"]["events"].clone()).unwrap(),
    )
}

fn rule(id: &str, set: &str, trigger: Trigger, actions: Vec<Action>) -> Rule {
    Rule {
        id: id.into(),
        set: set.into(),
        name: id.into(),
        enabled: true,
        locked: false,
        trigger,
        actions,
        repeat: Repeat::Once,
        hysteresis: None,
    }
}

fn set(channel: Channel, value: f64) -> Action {
    Action::Set { channel, value }
}

fn on(event: EventType) -> Trigger {
    Trigger::Event { event }
}

fn bt_above(value: f64) -> Trigger {
    Trigger::Temp { probe: Probe::Bt, op: Op::Ge, value }
}

fn guji_rules() -> Vec<Rule> {
    let mut drop_alert = rule("p1_210", GUJI, bt_above(210.0), vec![set(Channel::Heat, 0.0)]);
    drop_alert.enabled = false;
    vec![
        rule("p1_charge", GUJI, on(EventType::Charge), vec![set(Channel::Target, 250.0), set(Channel::Heat, 70.0)]),
        rule("p1_dry", GUJI, on(EventType::DryEnd), vec![set(Channel::Heat, 60.0)]),
        rule("p1_185", GUJI, bt_above(185.0), vec![set(Channel::Heat, 45.0)]),
        rule("p1_fc", GUJI, on(EventType::FcStart), vec![set(Channel::Heat, 35.0), set(Channel::Air, 60.0)]),
        rule(
            "p1_dev",
            GUJI,
            Trigger::Time { after: EventType::FcStart, seconds: 75.0 },
            vec![Action::Alert { message: "Get ready".into(), level: Level::Info }],
        ),
        drop_alert,
    ]
}

fn session(rules: Vec<Rule>) -> Session {
    let mut s = Session::new(default_control_specs(), Settings::default(), rules);
    let mut setup = s.setup().clone();
    setup.profile_id = Some(GUJI.into());
    s.set_setup(setup, None);
    s
}

fn reading(bt: f64, et: f64) -> Reading {
    Reading { bt, et, ..Reading::default() }
}

fn writes(effects: &[Effect]) -> Vec<(Channel, f64)> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Write { channel, value } => Some((*channel, *value)),
            _ => None,
        })
        .collect()
}

/// Feeds the reference roast in live, marking events at their recorded times.
fn run_reference(s: &mut Session) -> Vec<Effect> {
    let (samples, events) = reference();
    let mut out = s.on_reading(0.0, reading(samples[0].bt, samples[0].et));
    out.extend(s.charge(0.0));
    for x in &samples[1..] {
        out.extend(s.on_reading(x.t, reading(x.bt, x.et)));
        for e in &events {
            if e.t == x.t && !matches!(e.kind, EventType::Tp | EventType::Charge) {
                out.extend(match e.kind {
                    EventType::Drop => s.drop_beans(x.t),
                    _ => s.next_stage(x.t),
                });
            }
        }
    }
    out
}

fn run_times(s: &Session) -> Vec<(String, f64)> {
    let m = MachineRef { id: "m".into(), name: "m".into(), connection: LinkKind::Usb };
    let roast = s.finish("r_001".into(), 1, "now".into(), m).unwrap();
    roast.automations_run.iter().map(|r| (r.rule_id.clone(), r.t)).collect()
}

#[test]
fn guji_rules_fire_at_the_preview_times() {
    let want = [("p1_charge", 0.0), ("p1_dry", 270.0), ("p1_185", 425.0), ("p1_fc", 480.0), ("p1_dev", 555.0)];

    let (samples, events) = reference();
    let previews = preview(&guji_rules(), &samples, &events, 30.0);
    for ((id, t), p) in want.iter().zip(&previews) {
        assert!(matches!(p, Preview::At { t: at, .. } if at == t), "{id}: {p:?}");
    }
    assert_eq!(previews[5], Preview::Off);

    let mut live = session(guji_rules());
    run_reference(&mut live);
    let got = run_times(&live);
    assert_eq!(got, want.map(|(id, t)| (id.to_string(), t)).to_vec());
}

#[test]
fn bean_rules_arm_only_after_the_turning_point() {
    // The probe reads the hot drum (200°) at charge.
    let mut s = session(vec![rule("hot", GUJI, bt_above(185.0), vec![set(Channel::Heat, 45.0)])]);
    s.on_reading(0.0, reading(200.0, 228.0));
    let out = s.charge(0.0);
    assert!(writes(&out).is_empty());
    assert!(writes(&s.on_reading(1.0, reading(199.0, 225.0))).is_empty());
}

#[test]
fn air_rules_have_no_arming_delay() {
    let t = Trigger::Temp { probe: Probe::Et, op: Op::Ge, value: 185.0 };
    let mut s = session(vec![rule("air", GUJI, t, vec![set(Channel::Heat, 45.0)])]);
    s.on_reading(0.0, reading(200.0, 228.0));
    assert_eq!(writes(&s.charge(0.0)), vec![(Channel::Heat, 45.0)]);
}

#[test]
fn bean_rules_still_arm_when_automatic_marking_is_off() {
    let mut s = Session::new(
        default_control_specs(),
        Settings { auto_tp: false, ..Settings::default() },
        vec![rule("hot", SET_ALWAYS, bt_above(185.0), vec![set(Channel::Heat, 45.0)])],
    );
    run_reference(&mut s);
    assert_eq!(run_times(&s), vec![("hot".to_string(), 425.0)]);
    let m = MachineRef { id: "m".into(), name: "m".into(), connection: LinkKind::Usb };
    let roast = s.finish("r".into(), 1, "now".into(), m).unwrap();
    assert!(roast.event(EventType::Tp).is_none());
}

#[test]
fn once_fires_once_and_while_rearms_after_hysteresis() {
    let t = Trigger::Temp { probe: Probe::Et, op: Op::Ge, value: 200.0 };
    let once = rule("once", SET_ALWAYS, t.clone(), vec![set(Channel::Air, 10.0)]);
    let mut again = rule("while", SET_ALWAYS, t, vec![set(Channel::Drum, 10.0)]);
    again.repeat = Repeat::While;
    again.hysteresis = Some(5.0);
    let mut s = session(vec![once, again]);
    s.charge(0.0);
    let mut fired = |at: f64, et: f64| writes(&s.on_reading(at, reading(100.0, et)));
    assert_eq!(fired(1.0, 201.0), vec![(Channel::Air, 10.0), (Channel::Drum, 10.0)]);
    assert!(fired(2.0, 196.0).is_empty()); // not yet 5° below
    assert!(fired(3.0, 202.0).is_empty());
    assert!(fired(4.0, 194.0).is_empty()); // re-arms
    assert_eq!(fired(5.0, 201.0), vec![(Channel::Drum, 10.0)]);
}

#[test]
fn falling_while_rules_rearm_above_the_limit() {
    let t = Trigger::Temp { probe: Probe::Et, op: Op::Le, value: 100.0 };
    let mut r = rule("low", SET_ALWAYS, t, vec![set(Channel::Drum, 10.0)]);
    r.repeat = Repeat::While;
    r.hysteresis = Some(5.0);
    let mut s = session(vec![r]);
    s.charge(0.0);
    let mut fired = |at: f64, et: f64| !writes(&s.on_reading(at, reading(100.0, et))).is_empty();
    assert!(fired(1.0, 99.0));
    assert!(!fired(2.0, 104.0));
    assert!(!fired(3.0, 99.0));
    assert!(!fired(4.0, 106.0));
    assert!(fired(5.0, 99.0));
}

#[test]
fn ror_rules_wait_for_their_event() {
    let t = Trigger::Ror { op: Op::Le, value: 8.0, after: EventType::FcStart };
    let mut s = session(vec![rule("slow", GUJI, t, vec![set(Channel::Heat, 20.0)])]);
    run_reference(&mut s);
    let got = run_times(&s);
    assert_eq!(got.len(), 1);
    assert!(got[0].1 >= 480.0, "{got:?}");
}

#[test]
fn time_rules_never_fire_without_their_event() {
    let t = Trigger::Time { after: EventType::ScStart, seconds: 0.0 };
    let mut s = session(vec![rule("never", GUJI, t, vec![set(Channel::Heat, 20.0)])]);
    run_reference(&mut s);
    assert!(run_times(&s).is_empty());
}

#[test]
fn later_rules_win_on_the_same_control() {
    let mut s = session(vec![
        rule("a", SET_ALWAYS, on(EventType::Charge), vec![set(Channel::Heat, 10.0)]),
        rule("b", GUJI, on(EventType::Charge), vec![set(Channel::Heat, 20.0)]),
    ]);
    s.on_reading(0.0, reading(100.0, 100.0));
    assert_eq!(writes(&s.charge(0.0)), vec![(Channel::Heat, 20.0)]);
}

#[test]
fn a_manual_change_is_kept() {
    let mut s = session(guji_rules());
    s.on_reading(0.0, reading(200.0, 228.0));
    s.charge(0.0);
    s.set_control(0.0, Channel::Heat, 80.0);
    for t in 1..30 {
        assert!(writes(&s.on_reading(f64::from(t), reading(190.0, 200.0))).is_empty());
    }
    assert_eq!(s.controls().heat, 80.0);
}

#[test]
fn a_rule_turned_off_mid_roast_does_not_fire() {
    let mut s = session(guji_rules());
    s.on_reading(0.0, reading(200.0, 228.0));
    s.charge(0.0);
    let mut rules = guji_rules();
    rules[1].enabled = false;
    s.set_rules(rules);
    assert!(writes(&s.next_stage(10.0)).is_empty());
}

#[test]
fn drop_rules_run_as_the_roast_starts_cooling() {
    let mut s = session(default_always_rules());
    s.on_reading(0.0, reading(200.0, 228.0));
    s.charge(0.0);
    let out = s.drop_beans(60.0);
    assert_eq!(writes(&out), vec![(Channel::Heat, 0.0), (Channel::Air, 100.0), (Channel::Drum, 100.0)]);
    assert_eq!(s.phase(), Phase::Cooling);
}

#[test]
fn safety_runs_in_idle_and_cannot_be_disabled() {
    let mut safety = default_safety_rule();
    safety.enabled = false;
    let mut s = session(vec![safety]);
    let out = s.on_reading(0.0, reading(100.0, 275.0));
    assert_eq!(writes(&out), vec![(Channel::Heat, 0.0)]);
    assert!(out.iter().any(|e| matches!(e, Effect::Notice(Notice::Alert { level: Level::Danger, .. }))));
}

#[test]
fn other_rules_stay_quiet_outside_a_roast() {
    let t = Trigger::Temp { probe: Probe::Et, op: Op::Ge, value: 50.0 };
    let mut s = session(vec![rule("x", SET_ALWAYS, t, vec![set(Channel::Heat, 90.0)])]);
    assert!(s.on_reading(0.0, reading(100.0, 100.0)).is_empty());
}

#[test]
fn opening_the_app_never_heats() {
    let mut s = session(vec![default_safety_rule()]);
    s.on_connection(0.0, true);
    let mut r = reading(24.0, 25.0);
    r.heat = Some(40.0);
    for t in 0..120 {
        assert!(s.on_reading(f64::from(t), r).is_empty());
        assert!(s.on_tick(f64::from(t)).is_empty());
    }
    assert_eq!(s.controls().heat, 40.0);
}

#[test]
fn next_stage_sequence_and_undo() {
    let mut s = session(Vec::new());
    s.on_reading(0.0, reading(200.0, 228.0));
    let next = |s: &Session| s.view(100.0).next_stage;
    assert_eq!(next(&s), Some(EventType::Charge));
    s.next_stage(0.0);
    assert_eq!(next(&s), Some(EventType::DryEnd));
    s.next_stage(10.0);
    assert_eq!(next(&s), Some(EventType::FcStart));
    s.next_stage(20.0);
    assert_eq!(next(&s), Some(EventType::ScStart));
    s.undo(0.0);
    assert_eq!(next(&s), Some(EventType::FcStart));
    assert_eq!(s.view(30.0).events.len(), 2);
    s.undo(0.0);
    s.undo(0.0); // charge stays
    assert_eq!(s.view(30.0).events.len(), 1);
    assert!(!s.view(30.0).can_undo);
    s.next_stage(10.0);
    s.next_stage(20.0);
    s.next_stage(30.0);
    assert_eq!(next(&s), Some(EventType::Drop));
    s.next_stage(40.0);
    assert_eq!(s.phase(), Phase::Cooling);
    s.undo(0.0);
    assert_eq!(s.view(50.0).events.len(), 5);
}

#[test]
fn preheat_sends_values_heat_last_and_stop_zeroes() {
    let mut s = session(Vec::new());
    s.on_reading(0.0, reading(24.0, 25.0));
    let out = s.toggle_preheat(0.0);
    assert_eq!(
        writes(&out),
        vec![(Channel::Target, 200.0), (Channel::Air, 30.0), (Channel::Drum, 60.0), (Channel::Heat, 100.0)]
    );
    let out = s.toggle_preheat(5.0);
    assert_eq!(writes(&out), vec![(Channel::Heat, 0.0), (Channel::Air, 0.0), (Channel::Drum, 0.0)]);
    assert_eq!(s.phase(), Phase::Idle);
}

/// Readings a Kaleido M2 Lite gave while holding its target, moved to a 200 °C target.
#[test]
fn preheat_is_ready_while_the_probe_wanders_around_the_target() {
    let wander = [200.0, 199.6, 199.4, 201.0, 201.3, 200.7, 200.3, 200.1, 199.6, 199.1, 199.0, 199.7];
    let mut s = session(Vec::new());
    s.on_reading(0.0, reading(199.0, 150.0));
    s.toggle_preheat(0.0);
    // Started hot: the button is already full, and a dip under the target does not drain it.
    for t in 1..=120 {
        s.on_reading(f64::from(t), reading(wander[t as usize % wander.len()], 160.0));
        assert_eq!(s.view(f64::from(t)).preheat.unwrap().progress, 1.0);
    }
    assert!(s.view(120.0).preheat.unwrap().ready);
}

#[test]
fn preheat_is_not_ready_while_the_temperature_is_still_climbing() {
    let mut s = session(Vec::new());
    s.on_reading(0.0, reading(150.0, 150.0));
    s.toggle_preheat(0.0);
    // 6 °C a minute, ending just short of the target.
    for t in 1..=470 {
        s.on_reading(f64::from(t), reading(150.0 + f64::from(t) * 0.1, 160.0));
    }
    let view = s.view(470.0).preheat.unwrap();
    assert!(!view.ready);
    assert_eq!(view.progress, 1.0, "within a few degrees counts as full");
}

#[test]
fn charge_from_preheat_keeps_the_heaters() {
    let mut s = session(Vec::new());
    s.on_reading(0.0, reading(24.0, 25.0));
    s.toggle_preheat(0.0);
    assert!(writes(&s.charge(5.0)).is_empty());
    assert_eq!(s.controls().heat, 100.0);
}

#[test]
fn preheat_reports_ready_then_times_out() {
    let mut s = session(Vec::new());
    s.on_reading(0.0, reading(24.0, 25.0));
    s.toggle_preheat(0.0);
    let mut ready_at = None;
    for t in 1..2000 {
        let bt = (24.0 + f64::from(t)).min(200.0);
        let out = s.on_reading(f64::from(t), reading(bt, bt + 20.0));
        if out.iter().any(|e| matches!(e, Effect::Notice(Notice::PreheatReady { .. }))) {
            ready_at.get_or_insert(t);
        }
        if out.contains(&Effect::Notice(Notice::PreheatTimedOut)) {
            assert_eq!(t - ready_at.unwrap(), 1200);
            assert_eq!(s.phase(), Phase::Idle);
            assert_eq!(writes(&out)[0], (Channel::Heat, 0.0));
            return;
        }
    }
    panic!("never timed out");
}

#[test]
fn charging_without_a_machine_works_and_controls_are_refused() {
    let mut s = session(Vec::new());
    s.charge(0.0);
    assert_eq!(s.phase(), Phase::Roasting);
    assert_eq!(s.set_control(0.0, Channel::Heat, 50.0), vec![Effect::Notice(Notice::NotConnected)]);
    s.next_stage(30.0);
    assert_eq!(s.view(31.0).t, 31.0);
}

#[test]
fn a_failed_write_reverts_the_control() {
    let mut s = session(Vec::new());
    let mut r = reading(24.0, 25.0);
    r.heat = Some(20.0);
    s.on_reading(0.0, r);
    s.set_control(0.0, Channel::Heat, 55.0);
    assert_eq!(s.controls().heat, 55.0);
    let out = s.write_failed(Channel::Heat, 55.0);
    assert_eq!(s.controls().heat, 20.0);
    assert_eq!(out, vec![Effect::Notice(Notice::WriteFailed { channel: Channel::Heat })]);
}

#[test]
fn a_late_bean_drop_is_not_a_turning_point() {
    // Charge pressed a few seconds early: the hot drum is still creeping up.
    let mut s = session(vec![rule("hot", GUJI, bt_above(185.0), vec![set(Channel::Heat, 45.0)])]);
    s.on_reading(0.0, reading(200.0, 228.0));
    s.charge(0.0);
    for t in 1..30 {
        let out = s.on_reading(f64::from(t), reading(200.0 + f64::from(t) * 0.2, 228.0));
        assert!(out.is_empty(), "t={t}: {out:?}");
    }
    assert_eq!(s.view(30.0).events.len(), 1);
}

#[test]
fn a_cold_charge_arms_bean_rules_without_marking_a_turning_point() {
    let mut s = session(vec![rule("warm", GUJI, bt_above(40.0), vec![set(Channel::Heat, 45.0)])]);
    s.on_reading(0.0, reading(24.0, 25.0));
    s.charge(0.0);
    let fired: Vec<_> =
        (1..60).flat_map(|t| writes(&s.on_reading(f64::from(t), reading(24.0 + f64::from(t), 80.0)))).collect();
    assert_eq!(fired, vec![(Channel::Heat, 45.0)]);
    assert_eq!(s.view(60.0).events.len(), 1);
}

#[test]
fn the_preview_runs_rules_for_an_event_marked_after_the_last_reading() {
    let (samples, mut events) = reference();
    // Live, Drop is pressed between two readings and recording stops there.
    let drop = events.iter_mut().find(|e| e.kind == EventType::Drop).unwrap();
    drop.t = samples.last().unwrap().t + 0.4;
    let dropped_at = drop.t;

    let at_drop = rule("d", "always", Trigger::Event { event: EventType::Drop }, vec![set(Channel::Heat, 0.0)]);
    let got = preview(&[at_drop], &samples, &events, 30.0);
    assert!(matches!(got[0], Preview::At { t, .. } if t == dropped_at), "{got:?}");
}

fn charged(rules: Vec<Rule>) -> Session {
    let mut s = session(rules);
    s.on_reading(0.0, reading(200.0, 228.0));
    s.charge(0.0);
    s
}

#[test]
fn undoing_a_mistaken_mark_lets_its_rules_run_at_the_real_one() {
    let timed = Trigger::Time { after: EventType::DryEnd, seconds: 30.0 };
    let mut s = charged(vec![
        rule("at", GUJI, on(EventType::DryEnd), vec![set(Channel::Heat, 60.0)]),
        rule("after", GUJI, timed, vec![set(Channel::Air, 50.0)]),
        rule("unrelated", GUJI, on(EventType::Charge), vec![set(Channel::Drum, 70.0)]),
    ]);
    assert_eq!(writes(&s.next_stage(10.0)), vec![(Channel::Heat, 60.0)]);
    assert_eq!(writes(&s.on_reading(40.0, reading(150.0, 180.0))), vec![(Channel::Air, 50.0)]);
    s.undo(0.0);
    // The values already sent stay; nothing is put back behind the user's back.
    assert_eq!((s.controls().heat, s.controls().air), (60.0, 50.0));
    assert!(writes(&s.on_reading(41.0, reading(151.0, 180.0))).is_empty());
    assert_eq!(writes(&s.next_stage(90.0)), vec![(Channel::Heat, 60.0)]);
    assert_eq!(writes(&s.on_reading(120.0, reading(170.0, 190.0))), vec![(Channel::Air, 50.0)]);
}

fn roast_so_far(s: &Session) -> Roast {
    let m = MachineRef { id: "m".into(), name: "m".into(), connection: LinkKind::Usb };
    s.roast_so_far("r_001".into(), 1, "now".into(), m)
}

#[test]
fn an_undo_is_kept_in_the_roast_and_says_which_automations_were_not_reverted() {
    let timed = Trigger::Time { after: EventType::DryEnd, seconds: 30.0 };
    let alert = Action::Alert { message: "Look".into(), level: Level::Info };
    let mut s = charged(vec![
        rule("at", GUJI, on(EventType::DryEnd), vec![set(Channel::Heat, 60.0)]),
        rule("after", GUJI, timed, vec![set(Channel::Air, 50.0)]),
        rule("speaks", GUJI, on(EventType::DryEnd), vec![alert]),
        rule("unrelated", GUJI, on(EventType::Charge), vec![set(Channel::Drum, 70.0)]),
    ]);
    s.next_stage(10.0);
    s.on_reading(40.0, reading(150.0, 180.0));
    let out = s.undo(41.0);
    let kept = Notice::UndoneKeptRules { event: EventType::DryEnd, rules: vec!["at".into(), "after".into()] };
    assert!(out.contains(&Effect::Notice(kept)), "{out:?}");
    let undone = roast_so_far(&s).undone;
    assert_eq!(undone.len(), 1);
    assert_eq!((undone[0].event.kind, undone[0].event.t, undone[0].undone_at), (EventType::DryEnd, 10.0, 41.0));
    assert_eq!(undone[0].not_reverted, ["at", "after"]);
    assert!(undone[0].held.is_none() && undone[0].released_at.is_none(), "not following, so nothing is held");
    // The record survives being saved and read back.
    let text = serde_json::to_string(&roast_so_far(&s)).unwrap();
    assert!(text.contains(r#""undone":[{"event""#) && text.contains(r#""notReverted":["at","after"]"#), "{text}");
    assert_eq!(serde_json::from_str::<Roast>(&text).unwrap().undone, undone);
}

#[test]
fn an_undo_with_nothing_to_keep_says_nothing_but_is_still_recorded() {
    let mut s = charged(vec![rule("unrelated", GUJI, on(EventType::Charge), vec![set(Channel::Drum, 70.0)])]);
    s.next_stage(10.0);
    let out = s.undo(12.0);
    assert!(!out.iter().any(|e| matches!(e, Effect::Notice(Notice::UndoneKeptRules { .. }))), "{out:?}");
    let undone = roast_so_far(&s).undone;
    assert_eq!((undone.len(), undone[0].not_reverted.len()), (1, 0));
    // A new roast starts with none.
    s.reset();
    s.on_reading(0.0, reading(200.0, 228.0));
    s.charge(0.0);
    assert!(roast_so_far(&s).undone.is_empty());
}

#[test]
fn temperature_rules_are_not_rearmed_by_undo() {
    let mut s = charged(vec![rule(
        "et",
        GUJI,
        Trigger::Temp { probe: Probe::Et, op: Op::Ge, value: 200.0 },
        vec![set(Channel::Heat, 40.0)],
    )]);
    s.on_reading(1.0, reading(150.0, 210.0));
    s.next_stage(2.0);
    s.undo(0.0);
    assert!(writes(&s.on_reading(3.0, reading(150.0, 211.0))).is_empty());
}

#[test]
fn automations_say_so_when_the_roaster_is_gone() {
    let mut s = charged(vec![rule("dry", GUJI, on(EventType::DryEnd), vec![set(Channel::Heat, 60.0)])]);
    s.on_connection(0.0, false);
    let out = s.next_stage(10.0);
    assert!(writes(&out).is_empty());
    assert!(out.contains(&Effect::Notice(Notice::NotConnected)));
}

#[test]
fn cooling_the_beans_turns_the_fan_on_where_there_is_one() {
    let mut without = charged(default_always_rules());
    assert!(writes(&without.drop_beans(60.0)).iter().all(|w| w.0 != Channel::Cooling));

    let mut specs = default_control_specs();
    specs.push(ControlSpec::switch(Channel::Cooling));
    let mut with = charged(default_always_rules());
    with.set_specs(specs);
    assert_eq!(writes(&with.drop_beans(60.0)).last(), Some(&(Channel::Cooling, 1.0)));
    assert_eq!(with.controls().cooling, 1.0);
    // Unknown after the link drops: assume off.
    with.write_confirmed(Channel::Cooling, 1.0);
    with.on_connection(0.0, false);
    assert_eq!(with.controls().cooling, 0.0);
}
