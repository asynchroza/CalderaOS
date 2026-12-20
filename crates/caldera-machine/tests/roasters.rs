//! Every built-in roaster file, checked against its own simulator, and the M2 Lite's exact bytes.

use caldera_core::model::{Channel, LinkKind};
use caldera_machine::conformance::{self, FakeMachine};
use caldera_machine::definition::{built_in, Definition};
use caldera_machine::fake::FakeRoaster;
use caldera_machine::line::LineProtocol;
use caldera_machine::text::TextProtocol;
use caldera_machine::Machine;
use std::sync::Arc;
use std::time::Duration;

const M2_LITE: &str = include_str!("../../../roasters/kaleido-m2-lite.json");

fn m2_lite() -> Arc<Definition> {
    Arc::new(Definition::parse(M2_LITE).unwrap())
}

fn protocol() -> TextProtocol {
    TextProtocol::new(m2_lite())
}

#[test]
fn every_built_in_roaster_passes_the_connector_suite() {
    let definitions = built_in();
    assert!(!definitions.is_empty());
    for definition in definitions.into_iter().map(Arc::new) {
        println!("{}", definition.id);
        let fake = FakeRoaster::new(definition.clone(), 1.0);
        conformance::run(fake.connector(), &fake, &definition.descriptor().controls);
    }
}

#[test]
fn m2_lite_connects_polls_and_disconnects_with_these_lines() {
    let p = protocol();
    let steps: Vec<_> = p.handshake().into_iter().map(|s| (s.frame, s.wait_for_reply)).collect();
    let want = [("{[PI]}\n", true), ("{[TU C]}\n", false), ("{[SC AR]}\n", false)];
    assert_eq!(steps, want.map(|(f, w)| (f.to_string(), w)));
    assert_eq!(p.poll_frame(), "{[RD A0]}\n");
    assert_eq!(p.shutdown_frames(), ["{[CL AR]}\n"]);
}

#[test]
fn m2_lite_controls_are_sent_as_these_lines() {
    let p = protocol();
    assert_eq!(p.write_frames(Channel::Air, 30.0), ["{[FC 30]}\n"]);
    assert_eq!(p.write_frames(Channel::Drum, 100.0), ["{[RC 100]}\n"]);
    assert_eq!(p.write_frames(Channel::Target, 200.0), ["{[TS 200]}\n"]);
    assert_eq!(p.write_frames(Channel::Target, 185.5), ["{[TS 185.5]}\n"]);
    assert_eq!(p.write_frames(Channel::Cooling, 1.0), ["{[CS 1]}\n"]);
    assert_eq!(p.write_frames(Channel::Cooling, 0.0), ["{[CS 0]}\n"]);
}

#[test]
fn m2_lite_heat_works_the_switch_and_raises_an_unset_target() {
    let mut p = protocol();
    p.decode("{0,TS:200.0}");
    assert_eq!(p.write_frames(Channel::Heat, 70.0), ["{[HS 1]}\n", "{[HP 70]}\n"]);
    assert_eq!(p.write_frames(Channel::Heat, 0.0), ["{[HP 0]}\n", "{[HS 0]}\n"]);
    p.decode("{0,TS:0.0}");
    assert_eq!(p.write_frames(Channel::Heat, 30.0), ["{[HS 1]}\n", "{[TS 250]}\n", "{[HP 30]}\n"]);
}

#[test]
fn replies_are_taken_in_piece_by_piece() {
    let mut p = protocol();
    assert!(p.decode("{0}"));
    assert_eq!(p.reading(), None);
    assert!(p.decode("{0,BT:24.6,ET:25.1,HP:0}"));
    assert!(p.decode("{0,FC:30,SN:abc}"));
    let r = p.reading().unwrap();
    assert_eq!((r.bt, r.et, r.heat, r.air, r.drum), (24.6, 25.1, Some(0.0), Some(30.0), None));
    // The cooling fan is known only from the answer to a change.
    assert_eq!(r.cooling, None);
    p.decode("{0,CS:1}");
    assert_eq!(p.reading().unwrap().cooling, Some(1.0));
    for line in ["", "BT:20", "{BT:20}", "{0,BT:20", "garbage"] {
        assert!(!p.decode(line), "{line}");
    }
}

#[test]
fn the_simulated_m2_lite_behaves_like_the_real_one() {
    let fake = FakeRoaster::new(m2_lite(), 100.0);
    let mut roaster = fake.connector();
    roaster.open().unwrap();
    let cold = roaster.poll().unwrap().bt;
    roaster.write(Channel::Heat, 50.0).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let warm = roaster.poll().unwrap();
    assert!(warm.bt > cold + 5.0, "{cold} then {}", warm.bt);
    assert_eq!(warm.target, Some(250.0));
    // Commands sent together all arrive, though it drops one that comes before the last is answered.
    for (channel, value) in [(Channel::Target, 200.0), (Channel::Air, 30.0), (Channel::Drum, 60.0)] {
        roaster.write(channel, value).unwrap();
    }
    let got = fake.controls();
    assert_eq!((got.target, got.air, got.drum), (Some(200.0), Some(30.0), Some(60.0)));
}

/// The M2 Lite's file with one edit, which must be found.
fn refused(from: &str, to: &str) -> String {
    assert!(M2_LITE.contains(from), "{from}");
    Definition::parse(&M2_LITE.replacen(from, to, 1)).unwrap_err()
}

#[test]
fn a_file_that_could_heat_or_say_more_than_it_shows_is_refused() {
    // Connecting must not change anything.
    let heats = refused(r#"{ "tag": "SC", "value": "AR" }"#, r#"{ "tag": "HP", "value": "100" }"#);
    assert!(heats.contains("may not send HP"), "{heats}");
    let switches = refused(r#""poll": { "tag": "RD", "value": "A0" }"#, r#""poll": { "tag": "HS", "value": "1" }"#);
    assert!(switches.contains("may not send HS"), "{switches}");
    let on_leaving = refused(r#"{ "tag": "CL", "value": "AR" }"#, r#"{ "tag": "HS", "value": "1" }"#);
    assert!(on_leaving.contains("only set HS to 0"), "{on_leaving}");
    // A value cannot smuggle in a second command.
    let smuggled = refused(r#""value": "C" }"#, r#""value": "C]}\n{[HP 100" }"#);
    assert!(smuggled.contains("letters and digits"), "{smuggled}");

    assert!(refused(r#""tag": "HP","#, r#""tag": "HP", "min": 20,"#).contains("go to 0"));
    let crossed = refused(r#""tag": "FC""#, r#""tag": "FC", "write": [{ "tag": "HP" }]"#);
    assert!(crossed.contains("may not send its value to HP"), "{crossed}");
    assert!(refused(r#""value": "250""#, r#""value": "900""#).contains("outside its range"));
    assert!(refused(r#""tag": "TS", "decimals": 1"#, r#""tag": "TS", "max": 400"#).contains("further"));
    assert!(refused(r#""tag": "FC""#, r#""tag": "HP""#).contains("tag of its own"));
    assert!(refused(r#"["roaster", "kaleido"]"#, r#"[""]"#).contains("bluetooth.names"));
    assert!(refused(r#""setupTips""#, r#""setuptips""#).contains("unknown field"));
}

#[test]
fn switching_off_on_disconnect_is_allowed() {
    let json = M2_LITE.replacen(r#"{ "tag": "CL", "value": "AR" }"#, r#"{ "tag": "HP", "value": "0" }"#, 1);
    assert!(Definition::parse(&json).is_ok());
}

/// A roaster unlike the Kaleido: other framing, no status number, no switches, USB only.
const PLAIN: &str = r#"{
  "id": "plain-roaster",
  "name": "Plain roaster",
  "usb": { "baud": 9600 },
  "protocol": {
    "command": "$tag=$value\n",
    "bareCommand": "$tag?\n",
    "reply": { "separator": ";", "assign": "=" },
    "poll": { "tag": "STATUS" },
    "beanTemp": "BEAN",
    "airTemp": "AIR"
  },
  "controls": [
    { "channel": "heat", "tag": "PWR", "step": 10 },
    { "channel": "air", "tag": "FAN", "min": 20 }
  ]
}"#;

#[test]
fn a_different_roaster_needs_only_its_own_file() {
    let definition = Arc::new(Definition::parse(PLAIN).unwrap());
    let descriptor = definition.descriptor();
    assert_eq!(descriptor.links, [LinkKind::Usb]);
    assert_eq!(descriptor.controls.len(), 2);
    assert_eq!((descriptor.controls[0].max, descriptor.controls[0].step), (100.0, 10.0));

    let mut p = TextProtocol::new(definition.clone());
    assert_eq!(p.write_frames(Channel::Heat, 40.0), ["PWR=40\n"]);
    assert_eq!(p.write_frames(Channel::Drum, 40.0), Vec::<String>::new());
    assert!(!p.decode("hello"));
    assert!(p.decode("BEAN=20.5;AIR=21;PWR=0"));

    let fake = FakeRoaster::new(definition.clone(), 1.0);
    conformance::run(fake.connector(), &fake, &descriptor.controls);
}

#[test]
fn the_example_in_the_guide_is_a_valid_file() {
    // A Windows checkout may have other line endings.
    let guide = include_str!("../../../docs/adding-a-machine.md").replace('\r', "");
    let example = guide.split("```json\n{").nth(1).and_then(|rest| rest.split("\n```").next()).unwrap();
    Definition::parse(&format!("{{{example}")).unwrap();
}
