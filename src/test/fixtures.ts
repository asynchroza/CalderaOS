import { invoke } from "@tauri-apps/api/core";
import { vi } from "vitest";
import type { AppState } from "../ipc/bindings/AppState";
import type { Library } from "../ipc/bindings/Library";
import type { Phases } from "../ipc/bindings/Phases";
import type { Rule } from "../ipc/bindings/Rule";
import type { SessionView } from "../ipc/bindings/SessionView";
import type { Settings } from "../ipc/bindings/Settings";
import { useStore } from "../store";

export const settings: Settings = {
  machine: { id: "kaleido-m2-lite", link: "usb", port: null },
  unit: "C",
  theme: "dark",
  batchG: 150,
  autoTp: true,
  rorWindowS: 30,
  preheat: { heat: 100, air: 30, drum: 60, target: 200, cooling: 0 },
  preheatNotify: true,
  preheatTimeoutMin: 20,
  quickButtons: [{ label: "Heat 60", command: "H60" }],
  speech: { enabled: false, voice: "", cues: {} },
  cooldown: { finishC: 50, hotC: 60, airStart: 100, airMin: 30, drumStart: null, drumMin: 20, askDuringRoast: true, autoAfterSave: false },
  consistency: { readyBandC: 2, readyHoldS: 60, nextBatchOffsetC: 0, driftS: 8, driftC: 8 },
};

export const safetyRule: Rule = {
  id: "safety_et",
  set: "safety",
  name: "Air temperature limit",
  enabled: true,
  locked: true,
  trigger: { type: "temp", probe: "et", op: ">=", value: 270 },
  actions: [{ type: "set", channel: "heat", value: 0 }],
  repeat: "while",
  hysteresis: 5,
};

export const dropRule: Rule = {
  id: "drop",
  set: "always",
  name: "Cool down after drop",
  enabled: true,
  locked: false,
  trigger: { type: "event", event: "drop" },
  actions: [{ type: "set", channel: "heat", value: 0 }],
  repeat: "once",
};

export const library: Library = {
  settings,
  rules: [safetyRule, dropRule],
  profiles: [],
  roasts: [],
  machines: [
    {
      id: "kaleido-m2-lite",
      name: "Kaleido M2 Lite",
      links: ["usb", "bluetooth"],
      setupTips: [],
      bluetoothNames: ["roaster", "kaleido"],
      controls: [
        { channel: "heat", min: 0, max: 100, step: 5 },
        { channel: "air", min: 0, max: 100, step: 5 },
        { channel: "drum", min: 0, max: 100, step: 5 },
        { channel: "target", min: 100, max: 250, step: 5 },
        { channel: "cooling", min: 0, max: 1, step: 1 },
      ],
    },
  ],
  machineProblems: [],
  dataDir: "/roasts",
  dataBytes: 0,
};

/** Phases as Rust works them out for a roast with nothing marked. */
export const noPhases: Phases = {
  total: 0,
  finished: false,
  current: "drying",
  drying: null,
  maillard: null,
  development: null,
  dryingShare: null,
  maillardShare: null,
  developmentShare: null,
  dtr: null,
};

export function appState(session: Partial<SessionView> = {}, rest: Partial<AppState> = {}): AppState {
  return {
    session: {
      phase: "idle",
      connected: true,
      bt: 24,
      et: 25,
      ror: null,
      controls: { heat: 0, air: 0, drum: 0, target: 200, cooling: 0 },
      t: 0,
      coolingS: 0,
      events: [],
      phases: noPhases,
      nextStage: null,
      canUndo: false,
      setup: { profileId: null, referenceRoastId: null, coffee: "", greenWeightG: 150, follow: true },
      preheat: null,
      rules: [],
      roastedWeightG: null,
      notes: "",
      armed: null,
      follow: null,
      hot: false,
      canCoolDown: false,
      cooldown: null,
      ...session,
    },
    connection: "connected",
    endpoint: "Test roaster",
    ror: [],
    batch: 1,
    recovery: null,
    simulated: false,
    ...rest,
  };
}

/** Puts the store in a known state and records what the UI sends to Rust. */
export function arrange(state = appState(), lib: Library = library, answers: Record<string, unknown> = {}) {
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockImplementation(async (command) => answers[command]);
  useStore.setState({ state, library: lib, samples: [], toasts: [] });
}

/** The arguments of every call to one Rust command. */
export const calls = (command: string) =>
  vi.mocked(invoke).mock.calls.filter(([c]) => c === command).map(([, args]) => args as Record<string, any>);
export const intents = () => calls("dispatch").map((a) => a.intent);
