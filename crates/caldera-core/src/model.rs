//! Canonical vocabulary shared by every machine connector and screen.
//! All temperatures are °C.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Heat,
    Air,
    Drum,
    Target,
    /// The bean cooling fan: a switch, 0 is off and 1 is on. Not every machine has one.
    Cooling,
}

impl Channel {
    pub const ALL: [Channel; 5] = [Channel::Heat, Channel::Air, Channel::Drum, Channel::Target, Channel::Cooling];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Probe {
    Bt,
    Et,
}

/// What a machine allows for one control.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct ControlSpec {
    pub channel: Channel,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

impl ControlSpec {
    pub fn switch(channel: Channel) -> Self {
        ControlSpec { channel, min: 0.0, max: 1.0, step: 1.0 }
    }

    pub fn clamp(&self, v: f64) -> f64 {
        v.clamp(self.min, self.max)
    }
}

/// The ranges from the spec, used until a machine descriptor says otherwise.
pub fn default_control_specs() -> Vec<ControlSpec> {
    let percent = |channel| ControlSpec { channel, min: 0.0, max: 100.0, step: 5.0 };
    vec![
        percent(Channel::Heat),
        percent(Channel::Air),
        percent(Channel::Drum),
        ControlSpec { channel: Channel::Target, min: 100.0, max: 250.0, step: 5.0 },
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct Controls {
    pub heat: f64,
    pub air: f64,
    pub drum: f64,
    pub target: f64,
    #[serde(default)]
    pub cooling: f64,
}

impl Default for Controls {
    fn default() -> Self {
        Controls { heat: 0.0, air: 0.0, drum: 0.0, target: 200.0, cooling: 0.0 }
    }
}

impl Controls {
    pub fn get(&self, c: Channel) -> f64 {
        match c {
            Channel::Heat => self.heat,
            Channel::Air => self.air,
            Channel::Drum => self.drum,
            Channel::Target => self.target,
            Channel::Cooling => self.cooling,
        }
    }

    pub fn set(&mut self, c: Channel, v: f64) {
        match c {
            Channel::Heat => self.heat = v,
            Channel::Air => self.air = v,
            Channel::Drum => self.drum = v,
            Channel::Target => self.target = v,
            Channel::Cooling => self.cooling = v,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum EventType {
    Charge,
    Tp,
    DryEnd,
    FcStart,
    ScStart,
    Drop,
}

impl EventType {
    pub fn key(self) -> &'static str {
        match self {
            EventType::Charge => "charge",
            EventType::Tp => "tp",
            EventType::DryEnd => "dry_end",
            EventType::FcStart => "fc_start",
            EventType::ScStart => "sc_start",
            EventType::Drop => "drop",
        }
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct Event {
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub kind: EventType,
    /// Seconds since charge.
    pub t: f64,
    /// Bean temperature at that moment. `None` if there was no reading.
    pub bt: Option<f64>,
    #[serde(default, skip_serializing_if = "is_false")]
    #[ts(optional, as = "Option<bool>")]
    pub auto: bool,
    /// Worked out from the profile rather than seen or heard: first crack that was not tapped.
    #[serde(default, skip_serializing_if = "is_false")]
    #[ts(optional, as = "Option<bool>")]
    pub estimated: bool,
}

impl Event {
    /// Any mark but charge, including the stages a profile marks by itself. The turning point
    /// the app detects stays: the rate of rise is measured from it.
    pub fn can_undo(&self) -> bool {
        self.kind != EventType::Charge && !(self.auto && self.kind == EventType::Tp)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct Sample {
    pub t: f64,
    pub bt: f64,
    pub et: f64,
    pub heat: f64,
    pub air: f64,
    pub drum: f64,
    pub target: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    Usb,
    Bluetooth,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct MachineRef {
    pub id: String,
    pub name: String,
    pub connection: LinkKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct Units {
    pub temperature: String,
    pub time: String,
}

impl Default for Units {
    fn default() -> Self {
        Units { temperature: "C".into(), time: "s".into() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRun {
    pub rule_id: String,
    pub t: f64,
    pub actions: Vec<crate::rules::Action>,
    /// Why these actions were not carried out: `following`, when a profile was driving.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub skipped: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChargeSource {
    Auto,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum FollowMode {
    Following,
    /// Taken over: the profile is shown for reference only.
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct Segment {
    pub from: f64,
    /// Empty only while the roast is running.
    pub to: Option<f64>,
    pub mode: FollowMode,
}

/// One control paused on its own while the rest kept following.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct PausedSpan {
    pub channel: Channel,
    pub from: f64,
    pub to: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FollowLog {
    pub segments: Vec<Segment>,
    pub paused_channels: Vec<PausedSpan>,
}

/// Heat, Air and Drum as they were. `None`: Heat that was on Auto, or no reading to go by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct Held {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub heat: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub air: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub drum: Option<f64>,
}

/// A mark the user took back with Undo. Kept in the roast, so that what was marked, what was
/// decided and what the machine did about it can all be read back later.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct UndoneMark {
    /// The mark as it stood: which stage, when, the bean temperature, and whether it was
    /// automatic or estimated.
    pub event: Event,
    /// Seconds since charge when it was undone.
    pub undone_at: f64,
    /// Following a profile: the controls were held at these, as they were just before the mark,
    /// until the stage was marked by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub held: Option<Held>,
    /// Seconds since charge when the hold ended, with the stage marked by hand. Not there if it
    /// never was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub released_at: Option<f64>,
    /// Automations that had already run for this stage. What they set was not reverted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<String>>")]
    pub not_reverted: Vec<String>,
}

pub const ROAST_FORMAT: &str = "calderaos.roast";
pub const ROAST_VERSION: u32 = 1;

/// The roast file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Roast {
    pub format: String,
    pub version: u32,
    pub id: String,
    pub batch: u32,
    pub started_at: String,
    pub machine: MachineRef,
    #[serde(default)]
    pub coffee: String,
    pub green_weight_g: f64,
    #[serde(default)]
    pub roasted_weight_g: Option<f64>,
    #[serde(default)]
    pub profile_id: Option<String>,
    /// The version of that profile at charge. Roasts saved before versions have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile_revision: Option<u32>,
    #[serde(default)]
    pub reference_roast_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub charge_detected: Option<ChargeSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub follow: Option<FollowLog>,
    /// The machine's state at charge. Roasts saved before it was recorded have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pre_charge: Option<crate::thermal::PreCharge>,
    #[serde(default)]
    pub units: Units,
    pub events: Vec<Event>,
    #[serde(default)]
    pub automations_run: Vec<AutomationRun>,
    /// Marks taken back with Undo, in the order it was done.
    #[serde(default)]
    pub undone: Vec<UndoneMark>,
    pub samples: Vec<Sample>,
    #[serde(default)]
    pub notes: String,
}

impl Roast {
    pub fn event(&self, kind: EventType) -> Option<&Event> {
        self.events.iter().find(|e| e.kind == kind)
    }

    /// Weight loss in percent, to one decimal place.
    pub fn weight_loss(&self) -> Option<f64> {
        let out = self.roasted_weight_g?;
        crate::maths::weight_loss(self.green_weight_g, out)
    }
}
