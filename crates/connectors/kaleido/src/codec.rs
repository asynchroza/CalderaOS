//! Wire format. Requests are `{[TAG value]}\n`; replies are `{status,TAG:value,...}`.
//! No I/O happens here.

use caldera_core::model::{default_control_specs, Channel};
use caldera_core::session::Reading;
use caldera_machine::line::{LineProtocol, Step};

fn tag(channel: Channel) -> &'static str {
    match channel {
        Channel::Heat => "HP",
        Channel::Air => "FC",
        Channel::Drum => "RC",
        Channel::Target => "TS",
        Channel::Cooling => "CS",
    }
}

pub fn frame(tag: &str, value: Option<&str>) -> String {
    match value {
        Some(v) => format!("{{[{tag} {v}]}}\n"),
        None => format!("{{[{tag}]}}\n"),
    }
}

/// The target takes one decimal; the percentages are whole numbers.
fn number(channel: Channel, v: f64) -> String {
    if channel == Channel::Target {
        let s = format!("{v:.1}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        format!("{v:.0}")
    }
}

fn highest_target() -> f64 {
    default_control_specs().iter().find(|s| s.channel == Channel::Target).map_or(250.0, |s| s.max)
}

#[derive(Debug, Default)]
pub struct KaleidoProtocol {
    bt: Option<f64>,
    et: Option<f64>,
    controls: Reading,
}

impl LineProtocol for KaleidoProtocol {
    fn handshake(&self) -> Vec<Step> {
        vec![
            Step { frame: frame("PI", None), wait_for_reply: true },
            Step { frame: frame("TU", Some("C")), wait_for_reply: false },
            Step { frame: frame("SC", Some("AR")), wait_for_reply: false },
        ]
    }

    fn poll_frame(&self) -> String {
        frame("RD", Some("A0"))
    }

    /// Besides the level (`HP`) the heater has a switch (`HS`), and it stays off once the beans
    /// reach the target (`TS`). A new roaster's target is 0, so it would never heat.
    fn write_frames(&self, channel: Channel, value: f64) -> Vec<String> {
        let set = frame(tag(channel), Some(&number(channel, value)));
        if channel != Channel::Heat {
            return vec![set];
        }
        if number(channel, value) == "0" {
            return vec![set, frame("HS", Some("0"))];
        }
        let mut frames = vec![frame("HS", Some("1"))];
        if self.controls.target == Some(0.0) {
            frames.push(frame("TS", Some(&number(Channel::Target, highest_target()))));
        }
        frames.push(set);
        frames
    }

    fn shutdown_frames(&self) -> Vec<String> {
        vec![frame("CL", Some("AR"))]
    }

    fn decode(&mut self, line: &str) -> bool {
        let Some(body) = line.trim().strip_prefix('{').and_then(|s| s.strip_suffix('}')) else {
            return false;
        };
        let mut fields = body.split(',');
        if fields.next().and_then(|s| s.trim().parse::<f64>().ok()).is_none() {
            return false;
        }
        for field in fields {
            let Some((key, value)) = field.split_once(':') else { continue };
            let Some(value) = value.trim().parse::<f64>().ok().filter(|v| v.is_finite()) else { continue };
            match key.trim() {
                "BT" => self.bt = Some(value),
                "ET" => self.et = Some(value),
                "HP" => self.controls.heat = Some(value),
                "FC" => self.controls.air = Some(value),
                "RC" => self.controls.drum = Some(value),
                "TS" => self.controls.target = Some(value),
                // Not part of the status reply: known only from the echo of a change.
                "CS" => self.controls.cooling = Some(value),
                _ => {}
            }
        }
        true
    }

    fn reading(&self) -> Option<Reading> {
        Some(Reading { bt: self.bt?, et: self.et?, ..self.controls })
    }

    fn reset(&mut self) {
        *self = KaleidoProtocol::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_requests() {
        let p = KaleidoProtocol::default();
        assert_eq!(p.write_frames(Channel::Air, 30.0), ["{[FC 30]}\n"]);
        assert_eq!(p.write_frames(Channel::Target, 200.0), ["{[TS 200]}\n"]);
        assert_eq!(p.write_frames(Channel::Target, 185.5), ["{[TS 185.5]}\n"]);
        assert_eq!(p.poll_frame(), "{[RD A0]}\n");
    }

    #[test]
    fn the_cooling_fan_is_a_switch_known_from_its_echo() {
        let mut p = KaleidoProtocol::default();
        assert_eq!(p.write_frames(Channel::Cooling, 1.0), ["{[CS 1]}\n"]);
        assert_eq!(p.write_frames(Channel::Cooling, 0.0), ["{[CS 0]}\n"]);
        p.decode("{0,BT:30.0,ET:31.0}");
        assert_eq!(p.reading().unwrap().cooling, None);
        p.decode("{0,CS:1}");
        p.decode("{0,BT:30.0,ET:31.0,HP:0}");
        assert_eq!(p.reading().unwrap().cooling, Some(1.0));
    }

    #[test]
    fn heat_works_the_switch_as_well_as_the_level() {
        let mut p = KaleidoProtocol::default();
        p.decode("{0,TS:200.0}");
        assert_eq!(p.write_frames(Channel::Heat, 70.0), ["{[HS 1]}\n", "{[HP 70]}\n"]);
        assert_eq!(p.write_frames(Channel::Heat, 0.0), ["{[HP 0]}\n", "{[HS 0]}\n"]);
    }

    #[test]
    fn heat_with_no_target_set_raises_it_so_the_heater_can_run() {
        let mut p = KaleidoProtocol::default();
        p.decode("{0,TS:0.0}");
        assert_eq!(p.write_frames(Channel::Heat, 30.0), ["{[HS 1]}\n", "{[TS 250]}\n", "{[HP 30]}\n"]);
    }

    #[test]
    fn decodes_partial_status_lines() {
        let mut p = KaleidoProtocol::default();
        assert!(p.decode("{0}"));
        assert_eq!(p.reading(), None);
        assert!(p.decode("{0,BT:24.6,ET:25.1,HP:0}"));
        assert!(p.decode("{0,FC:30,SN:abc}"));
        let r = p.reading().unwrap();
        assert_eq!((r.bt, r.et, r.heat, r.air, r.drum), (24.6, 25.1, Some(0.0), Some(30.0), None));
    }

    #[test]
    fn rejects_noise() {
        let mut p = KaleidoProtocol::default();
        for line in ["", "BT:20", "{BT:20}", "{0,BT:20", "garbage"] {
            assert!(!p.decode(line), "{line}");
        }
    }
}
