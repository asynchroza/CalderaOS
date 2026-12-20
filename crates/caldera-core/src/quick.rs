//! Quick-button grammar (spec §8): `<code><number>` pairs, case-insensitive, spaces optional.

use crate::model::{Channel, ControlSpec};
use crate::settings::TempUnit;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct Setting {
    pub channel: Channel,
    pub value: f64,
}

fn channel_for(code: char) -> Option<Channel> {
    match code.to_ascii_uppercase() {
        'H' | 'B' => Some(Channel::Heat),
        'A' => Some(Channel::Air),
        'D' => Some(Channel::Drum),
        'T' => Some(Channel::Target),
        'C' => Some(Channel::Cooling),
        _ => None,
    }
}

/// Every valid pair found, in °C and clamped to the machine's ranges. Empty means "No valid
/// codes yet". `T` is read in the unit the user displays, so `T410` works for a °F user.
pub fn parse(command: &str, specs: &[ControlSpec], unit: TempUnit) -> Vec<Setting> {
    let chars: Vec<char> = command.chars().collect();
    let mut out: Vec<Setting> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let Some(channel) = channel_for(chars[i]) else {
            i += 1;
            continue;
        };
        i += 1;
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        let digits: String = chars[i..].iter().take_while(|c| c.is_ascii_digit()).take(4).collect();
        if digits.is_empty() {
            continue;
        }
        i += digits.len();
        let Some(spec) = specs.iter().find(|s| s.channel == channel) else {
            continue;
        };
        let mut value: f64 = digits.parse().unwrap_or(0.0);
        if channel == Channel::Target && unit == TempUnit::F {
            value = (value - 32.0) * 5.0 / 9.0;
        }
        let value = spec.clamp(value);
        out.retain(|s| s.channel != channel);
        out.push(Setting { channel, value });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::default_control_specs;

    fn p(s: &str) -> Vec<(Channel, f64)> {
        parse(s, &default_control_specs(), TempUnit::C).into_iter().map(|x| (x.channel, x.value)).collect()
    }

    #[test]
    fn grammar() {
        assert_eq!(p("H40 T210"), vec![(Channel::Heat, 40.0), (Channel::Target, 210.0)]);
        assert_eq!(p("b40t30"), vec![(Channel::Heat, 40.0), (Channel::Target, 100.0)]);
        assert_eq!(p("A 70"), vec![(Channel::Air, 70.0)]);
        assert_eq!(p("H999"), vec![(Channel::Heat, 100.0)]);
        assert!(p("hello").is_empty());
        assert!(p("H").is_empty());
        let f = parse("T410", &default_control_specs(), TempUnit::F);
        assert_eq!(f[0].value, 210.0);
        // Only where the machine has a cooling fan; any number above zero means on.
        let mut specs = default_control_specs();
        assert!(parse("C1", &specs, TempUnit::C).is_empty());
        specs.push(ControlSpec::switch(Channel::Cooling));
        let got: Vec<f64> = ["C1", "c0", "C100"].iter().map(|c| parse(c, &specs, TempUnit::C)[0].value).collect();
        assert_eq!(got, [1.0, 0.0, 1.0]);
    }
}
