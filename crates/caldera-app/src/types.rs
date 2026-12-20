//! What crosses the boundary to the UI. TypeScript types are generated from these.

use caldera_core::maths::{Phases, RorPoint};
use caldera_core::model::{Channel, Roast, Sample};
use caldera_core::rules::Rule;
use caldera_core::session::{Notice, SessionView, Setup};
use caldera_core::settings::{MachineConfig, Settings};
use caldera_machine::{ConnectionState, MachineDescriptor};
use caldera_store::{Profile, RoastSummary};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, TS)]
pub struct Recovery {
    pub started_at: String,
    pub coffee: String,
}

/// Changes constantly: sent with every reading.
#[derive(Debug, Clone, Serialize, TS)]
pub struct AppState {
    pub session: SessionView,
    pub connection: ConnectionState,
    pub endpoint: Option<String>,
    pub ror: Vec<RorPoint>,
    /// The batch number of the current or next roast.
    pub batch: u32,
    pub recovery: Option<Recovery>,
    pub simulated: bool,
}

/// Changes only when the user saves something.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub settings: Settings,
    pub rules: Vec<Rule>,
    pub profiles: Vec<Profile>,
    /// Newest first.
    pub roasts: Vec<RoastSummary>,
    pub machines: Vec<MachineDescriptor>,
    /// Roaster files in the data folder that could not be used.
    pub machine_problems: Vec<String>,
    pub data_dir: String,
    pub data_bytes: f64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Snapshot {
    pub state: AppState,
    pub library: Library,
    pub samples: Vec<Sample>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum AppEvent {
    State(Box<AppState>),
    Library(Box<Library>),
    /// Recorded samples since the last event, or all of them when `reset`.
    Samples {
        reset: bool,
        samples: Vec<Sample>,
    },
    Notice(Notice),
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Intent {
    TogglePreheat,
    NextStage,
    Charge,
    Drop,
    Undo,
    SetControl {
        channel: Channel,
        value: f64,
    },
    Quick {
        command: String,
    },
    /// Cool the machine itself. The beans are cooled in the tray, by the `Cooling` channel.
    StartMachineCooldown,
    StopMachineCooldown,
    RetryMachineCooldown,
    ResetCooldownSettings,
    FirstCrack,
    TakeOver,
    FollowAgain,
    ResumeControl {
        channel: Channel,
    },
    /// Simulated roaster only: beans go in without pressing Charge.
    SimulateBeans,
    SetSetup {
        setup: Setup,
    },
    SetRoastedWeight {
        grams: Option<f64>,
    },
    SetNotes {
        notes: String,
    },
    Save,
    Discard,
    ToggleRule {
        id: String,
        enabled: bool,
    },
    Recover {
        accept: bool,
    },
    RoastAgain {
        id: String,
    },
    Connect {
        machine: MachineConfig,
    },
    Reconnect,
    ForgetMachine,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RoastDetail {
    pub roast: Roast,
    pub ror: Vec<RorPoint>,
    pub phases: Phases,
}

#[derive(Debug, Clone, Copy, Serialize, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PreviewResult {
    Off,
    Never,
    At { t: f64, bt: f64 },
}

#[derive(Debug, Clone, Copy, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ExportKind {
    Json,
    Csv,
}
