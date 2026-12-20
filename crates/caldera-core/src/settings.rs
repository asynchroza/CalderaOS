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
    }
}
