//! Parity with the reference implementation. Regenerate fixtures with `node scripts/gen-fixtures.mjs`.

use caldera_core::maths::{compute_ror, detect_tp, fmt_time, phases};
use caldera_core::model::{Event, Sample};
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
