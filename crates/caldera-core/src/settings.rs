//! User settings. Stored as `settings.json`.

use crate::model::{Controls, LinkKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
pub enum TempUnit {
    #[default]
    C,
    F,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct QuickButton {
    pub label: String,
    pub command: String,
}

/// Something that can be announced out loud.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Cue {
    Charge,
    TurningPoint,
    DryEnd,
    FirstCrack,
    SecondCrack,
    Drop,
    /// The profile says it is time to drop.
    DropDue,
    PreheatReady,
    PreheatStopped,
    Automation,
    Alert,
    Disconnected,
    Reconnected,
    WriteFailed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct CueSetting {
    pub on: bool,
    /// Empty means the usual wording.
    #[serde(default)]
    pub text: String,
}

/// Spoken announcements. The window words them, so temperatures follow the chosen unit.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(default)]
pub struct Speech {
    pub enabled: bool,
    /// Empty means the computer's own system voice.
    pub voice: String,
    /// A cue that is not listed is on, with the usual wording.
    pub cues: BTreeMap<Cue, CueSetting>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MachineConfig {
    pub id: String,
    pub link: LinkKind,
    /// Last port or Bluetooth address that worked; `None` means search.
    #[serde(default)]
    pub port: Option<String>,
}

/// How the machine is cooled after a session. Temperatures are the air (ET) probe's, in °C.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct CooldownSettings {
    /// Air and Drum switch off here.
    pub finish_c: f64,
    /// Above this an idle machine is shown as hot.
    pub hot_c: f64,
    pub air_start: f64,
    pub air_min: f64,
    /// `None` keeps the speed the drum has when cooling starts.
    pub drum_start: Option<f64>,
    pub drum_min: f64,
    pub ask_during_roast: bool,
    pub auto_after_save: bool,
}

impl Default for CooldownSettings {
    fn default() -> Self {
        CooldownSettings {
            finish_c: 50.0,
            hot_c: 60.0,
            air_start: 100.0,
            air_min: 30.0,
            drum_start: None,
            drum_min: 20.0,
            ask_during_roast: true,
            auto_after_save: false,
        }
    }
}

impl CooldownSettings {
    pub fn sanitise(&mut self) {
        self.finish_c = self.finish_c.round().clamp(30.0, 100.0);
        self.hot_c = self.hot_c.round().clamp(40.0, 150.0);
        self.air_start = self.air_start.clamp(0.0, 100.0);
        self.air_min = self.air_min.clamp(0.0, self.air_start);
        self.drum_start = self.drum_start.map(|v| v.clamp(0.0, 100.0));
        self.drum_min = self.drum_min.clamp(0.0, self.drum_start.unwrap_or(100.0));
    }
}

/// What keeps one batch like the next.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct Consistency {
    /// Ready to charge needs the air this close to where the reference roast charged.
    pub ready_band_c: f64,
    /// How long the air has to hold still: 30, 60, 90 or 120 seconds.
    pub ready_hold_s: f64,
    /// Taken off the preheat temperature after the first batch of a session. 0 is off.
    pub next_batch_offset_c: f64,
    /// A followed roast is warned about when this far ahead or behind...
    pub drift_s: f64,
    /// ...or this much hotter or colder than its reference.
    pub drift_c: f64,
}

impl Default for Consistency {
    fn default() -> Self {
        Consistency { ready_band_c: 2.0, ready_hold_s: 60.0, next_batch_offset_c: 0.0, drift_s: 8.0, drift_c: 8.0 }
    }
}

impl Consistency {
    pub fn sanitise(&mut self) {
        self.ready_band_c = self.ready_band_c.clamp(0.5, 10.0);
        if ![30.0, 60.0, 90.0, 120.0].contains(&self.ready_hold_s) {
            self.ready_hold_s = 60.0;
        }
        self.next_batch_offset_c = self.next_batch_offset_c.clamp(0.0, 20.0);
        self.drift_s = self.drift_s.clamp(3.0, 60.0);
        self.drift_c = self.drift_c.clamp(1.0, 30.0);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// `None` until onboarding finishes.
    pub machine: Option<MachineConfig>,
    pub unit: TempUnit,
    pub theme: Theme,
    /// Usual batch size, 10–1000 g.
    pub batch_g: f64,
    pub auto_tp: bool,
    /// 15, 30 or 60 seconds.
    pub ror_window_s: f64,
    pub preheat: Controls,
    pub preheat_notify: bool,
    /// `None` means never.
    pub preheat_timeout_min: Option<u32>,
    pub quick_buttons: Vec<QuickButton>,
    pub speech: Speech,
    pub cooldown: CooldownSettings,
    pub consistency: Consistency,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            machine: None,
            unit: TempUnit::C,
            theme: Theme::Dark,
            batch_g: 150.0,
            auto_tp: true,
            ror_window_s: 30.0,
            preheat: Controls { heat: 100.0, air: 30.0, drum: 60.0, target: 200.0, cooling: 0.0 },
            preheat_notify: true,
            preheat_timeout_min: Some(20),
            quick_buttons: Vec::new(),
            speech: Speech::default(),
            cooldown: CooldownSettings::default(),
            consistency: Consistency::default(),
        }
    }
}

impl Settings {
    /// Forces values that came from disk or the UI back into their allowed sets.
    pub fn sanitise(&mut self) {
        if !self.batch_g.is_finite() {
            self.batch_g = 150.0;
        }
        self.batch_g = self.batch_g.round().clamp(10.0, 1000.0);
        if ![15.0, 30.0, 60.0].contains(&self.ror_window_s) {
            self.ror_window_s = 30.0;
        }
        if !matches!(self.preheat_timeout_min, None | Some(10) | Some(20) | Some(30)) {
            self.preheat_timeout_min = Some(20);
        }
        self.cooldown.sanitise();
        self.consistency.sanitise();
    }
}
