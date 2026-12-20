//! The maths against recorded results, in `fixtures/mock.json`.

use caldera_core::maths::{compute_ror, detect_tp, fmt_time, phases, PhaseName};
use caldera_core::model::{Event, EventType, Sample};
use serde_json::Value;

fn fixtures() -> Value {
    serde_json::from_str(include_str!("fixtures/mock.json")).unwrap()
}

fn read<T: serde::de::DeserializeOwned>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap()
}

#[test]
fn turning_point_matches_the_spec() {
    let samples: Vec<Sample> = read(&fixtures()["roast"]["samples"]);
    let tp = detect_tp(&samples).unwrap();
    assert_eq!((tp.t, tp.bt), (68.0, 91.0));
    assert_eq!(fmt_time(tp.t), "1:08");
    // Not confirmed until BT has held 1 °C above the minimum for 10 s.
    let early: Vec<_> = samples.iter().filter(|s| s.t < tp.confirmed_at).copied().collect();
    assert_eq!(detect_tp(&early), None);
}

#[test]
fn rate_of_rise_matches_for_every_window() {
    let f = fixtures();
    for roast in ["roast", "reference"] {
        let samples: Vec<Sample> = read(&f[roast]["samples"]);
        for window in [15, 30, 60] {
            let got = compute_ror(&samples, f64::from(window), 68.0);
            let want = f[roast]["ror"][window.to_string()].as_array().unwrap();
            assert_eq!(got.len(), want.len(), "{roast} w={window}");
            for (g, w) in got.iter().zip(want) {
                assert_eq!(g.t, w["t"].as_f64().unwrap());
                assert!((g.v - w["v"].as_f64().unwrap()).abs() < 0.1, "{roast} w={window} t={}", g.t);
            }
        }
    }
}

#[test]
fn phases_match() {
    let f = fixtures();
    let events: Vec<Event> = read(&f["roast"]["events"]);
    let got = phases(&events, 0.0);
    let want = &f["roast"]["phases"];
    assert_eq!(got.total, want["total"].as_f64().unwrap());
    assert_eq!(got.drying, want["drying"].as_f64());
    assert_eq!(got.maillard, want["maillard"].as_f64());
    assert_eq!(got.development, want["development"].as_f64());
    assert!((got.dtr.unwrap() - want["dtr"].as_f64().unwrap()).abs() < 1e-9);
}

// ----- phase times and shares -----

fn mark(kind: EventType, t: f64) -> Event {
    Event { kind, t, bt: None, auto: false, estimated: false }
}

fn share_text(v: Option<f64>, decimals: usize) -> String {
    format!("{:.*}", decimals, v.unwrap())
}

#[test]
fn before_dry_end_everything_so_far_is_drying() {
    let p = phases(&[mark(EventType::Charge, 0.0)], 0.0);
    assert_eq!((p.total, p.drying, p.maillard, p.development), (0.0, Some(0.0), None, None));
    assert_eq!((p.drying_share, p.development_share, p.dtr), (None, None, None), "no share of nothing");
    let p = phases(&[mark(EventType::Charge, 0.0)], 120.0);
    assert_eq!((p.current, p.drying, p.drying_share, p.finished), (PhaseName::Drying, Some(120.0), Some(100.0), false));
}

#[test]
fn dry_end_starts_maillard_which_runs_to_now() {
    let events = [mark(EventType::Charge, 0.0), mark(EventType::DryEnd, 257.0)];
    let p = phases(&events, 300.0);
    assert_eq!((p.current, p.drying, p.maillard, p.development), (PhaseName::Maillard, Some(257.0), Some(43.0), None));
    assert_eq!(share_text(p.drying_share, 0), "86");
    assert_eq!(share_text(p.maillard_share, 0), "14");
}

#[test]
fn first_crack_starts_development_at_that_second() {
    let events = [mark(EventType::DryEnd, 257.0), mark(EventType::FcStart, 480.0)];
    // 8:00 first crack, 9:12 on the timer: development 1:12, 13.0 %.
    let p = phases(&events, 552.0);
    assert_eq!((p.current, p.maillard, p.development), (PhaseName::Development, Some(223.0), Some(72.0)));
    assert_eq!(share_text(p.development_share, 1), "13.0");
    assert_eq!(share_text(p.dtr.map(|r| r * 100.0), 1), "13.0", "the ratio is the same number");
    // The moment it is marked, development is 0:00.
    let p = phases(&events, 480.0);
    assert_eq!((p.development, p.development_share), (Some(0.0), Some(0.0)));
}

#[test]
fn second_crack_changes_nothing() {
    let events = [mark(EventType::DryEnd, 257.0), mark(EventType::FcStart, 480.0)];
    let with = [events[0], events[1], mark(EventType::ScStart, 540.0)];
    assert_eq!(phases(&events, 552.0), phases(&with, 552.0));
}

#[test]
fn drop_freezes_every_number() {
    let events = [mark(EventType::DryEnd, 257.0), mark(EventType::FcStart, 480.0), mark(EventType::Drop, 600.0)];
    // 10:00 drop, 8:00 first crack: 2:00 and 20.0 %, whatever the clock says afterwards.
    for now in [600.0, 640.0, 900.0] {
        let p = phases(&events, now);
        assert_eq!((p.total, p.finished, p.development), (600.0, true, Some(120.0)), "{now}");
        assert_eq!(share_text(p.development_share, 1), "20.0");
        assert_eq!((p.drying, p.maillard), (Some(257.0), Some(223.0)));
    }
}

#[test]
fn undo_of_first_crack_takes_development_away_and_maillard_runs_on() {
    let marked = [mark(EventType::DryEnd, 257.0), mark(EventType::FcStart, 480.0)];
    let undone = &marked[..1];
    let p = phases(undone, 552.0);
    assert_eq!((p.current, p.development, p.development_share, p.dtr), (PhaseName::Maillard, None, None, None));
    assert_eq!(p.maillard, Some(295.0), "Maillard runs to now again");
}

#[test]
fn undo_of_drop_starts_the_numbers_again() {
    let dropped = [mark(EventType::FcStart, 480.0), mark(EventType::Drop, 600.0)];
    assert_eq!(phases(&dropped, 650.0).development, Some(120.0));
    let p = phases(&dropped[..1], 650.0);
    assert_eq!((p.finished, p.total, p.development), (false, 650.0, Some(170.0)));
}

#[test]
fn a_stage_after_the_end_is_ignored() {
    let p = phases(&[mark(EventType::FcStart, 700.0), mark(EventType::Drop, 600.0)], 800.0);
    assert_eq!((p.development, p.current), (None, PhaseName::Drying));
    let p = phases(&[mark(EventType::DryEnd, 650.0), mark(EventType::Drop, 600.0)], 800.0);
    assert_eq!((p.maillard, p.drying), (None, Some(600.0)));
}

#[test]
fn first_crack_without_a_dry_end_still_starts_development() {
    let p = phases(&[mark(EventType::FcStart, 480.0)], 552.0);
    assert_eq!((p.drying, p.maillard, p.development), (Some(552.0), None, Some(72.0)));
}

#[test]
fn a_first_crack_the_profile_marked_starts_development_too() {
    let estimate = Event { auto: true, estimated: true, ..mark(EventType::FcStart, 480.0) };
    assert_eq!(phases(&[estimate], 552.0).development, Some(72.0));
}

#[test]
fn fmt_time_drops_the_fraction_like_the_roast_timer() {
    assert_eq!(fmt_time(493.6), "8:13");
    assert_eq!(fmt_time(59.99), "0:59");
    assert_eq!(fmt_time(-2.0), "0:00");
}
