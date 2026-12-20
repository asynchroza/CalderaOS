// Settings. Every change is saved immediately.
import { useEffect, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import * as api from "../ipc/api";
import type { QuickButton } from "../ipc/bindings/QuickButton";
import type { Setting } from "../ipc/bindings/Setting";
import type { Settings as SettingsData } from "../ipc/bindings/Settings";
import type { TempUnit } from "../ipc/bindings/TempUnit";
import { BluetoothFinder } from "../components/BluetoothFinder";
import { ConsistencySettings } from "../components/ConsistencySettings";
import { CooldownSettings } from "../components/CooldownSettings";
import { MachineProblems } from "../components/MachineProblems";
import { VoiceSettings } from "../components/VoiceSettings";
import { Confirm, ControlRow, GramStepper, Segmented, Switch } from "../components/ui";
import { CHANNELS, controlNumber, controlText, controlUnit, isSwitch } from "../lib/format";
import { REPOSITORY } from "../lib/links";
import { useViewActive } from "../lib/view";
import { attempt, send, useStore } from "../store";

function QuickButtons({ buttons, unit, onSave }: { buttons: QuickButton[]; unit: TempUnit; onSave: (b: QuickButton[]) => void }) {
  const [drafts, setDrafts] = useState(buttons);
  const [parsed, setParsed] = useState<Setting[][]>([]);

  useEffect(() => {
    let current = true;
    Promise.all(drafts.map((d) => api.parseQuick(d.command))).then((p) => current && setParsed(p), () => {});
    return () => {
      current = false;
    };
  }, [drafts, unit]);

  /** Only buttons with a command that does something are saved; the rest stay here as drafts. */
  const change = async (next: QuickButton[]) => {
    setDrafts(next);
    const results = await Promise.all(next.map((d) => api.parseQuick(d.command)));
    onSave(next.filter((_, i) => results[i].length > 0).map((d) => ({ label: d.label.trim() || d.command, command: d.command })));
  };
  const edit = (i: number, field: keyof QuickButton, value: string) => void attempt(change(drafts.map((d, j) => (i === j ? { ...d, [field]: value } : d))));

  return (
    <>
      <div className="card rows">
        <div>
          <span className="t2">Shown under the graph while roasting. Hidden when you have none. Codes: H heat, A air, D drum, T target, followed by a number. B also means heat. C1 and C0 turn the cooling tray fan on and off.</span>
        </div>
        {drafts.map((d, i) => (
          <div key={i}>
            <div className="qb">
              <input className="input" aria-label="Button label" value={d.label} onChange={(e) => edit(i, "label", e.target.value)} />
              <input className="input" aria-label="Command" value={d.command} style={{ fontFamily: "ui-monospace, monospace" }} onChange={(e) => edit(i, "command", e.target.value)} />
              <button type="button" className="btn-icon on-s2" aria-label="Remove quick button" onClick={() => void attempt(change(drafts.filter((_, j) => j !== i)))}>×</button>
              <span className="preview">
                {parsed[i]?.length ? parsed[i].map((s) => `${CHANNELS[s.channel]} ${controlText(s.channel, s.value, unit)}`).join(" · ") : "No valid codes yet, so this button is not saved"}
              </span>
            </div>
          </div>
        ))}
      </div>
      <div style={{ padding: "10px 4px" }}>
        <button type="button" className="btn" style={{ height: 44, fontSize: 13 }} onClick={() => void attempt(change([...drafts, { label: "New", command: "H50" }]))}>+ Add quick button</button>
      </div>
    </>
  );
}

export function Settings() {
  const library = useStore((s) => s.library)!;
  const state = useStore((s) => s.state)!;
  const toast = useStore((s) => s.toast);
  const [forgetting, setForgetting] = useState(false);
  const [finding, setFinding] = useState(false);
  // Searching the air can disturb a Bluetooth link, so not during a roast.
  const idle = state.session.phase === "idle";
  const active = useViewActive();
  // Nor should a search go on once nobody is looking at it.
  useEffect(() => {
    if (!active) setFinding(false);
  }, [active]);
  const s = library.settings;
  const machine = library.machines.find((m) => m.id === s.machine?.id);
  const update = (change: Partial<SettingsData>) => void attempt(api.saveSettings({ ...s, ...change }));
  const colour = state.connection === "connected" ? "var(--on)" : state.connection === "disconnected" ? "var(--danger)" : "var(--warm)";
  const small = { height: 44, fontSize: 13 };

  return (
    <div className="page">
      <div className="settings">
        <h1 className="h1" style={{ fontSize: 36 }}>Settings</h1>

        <section id="machine">
          <h2 className="h3">Machine</h2>
          <MachineProblems problems={library.machineProblems} />
          <div className="card rows">
            <div>
              <span className="text">
                <span className="t1">{machine?.name}</span>
                <span className="t2">{s.machine?.link === "bluetooth" ? "Bluetooth" : "USB"}{state.endpoint ? ` · ${state.endpoint}` : ""}</span>
              </span>
              <span className="small" style={{ color: colour, fontWeight: 600, textTransform: "capitalize" }}>{state.connection}</span>
              <button type="button" className="btn on-s2" style={small} onClick={() => void send({ type: "reconnect" })}>Reconnect</button>
            </div>
            <div>
              <span className="text"><span className="t1">Connection</span></span>
              <Segmented label="Connection" value={s.machine?.link ?? "usb"} options={([["usb", "USB"], ["bluetooth", "Bluetooth"]] as const).filter(([kind]) => machine?.links.includes(kind) ?? true)} onChange={(link) => s.machine && update({ machine: { ...s.machine, link, port: null } })} />
            </div>
            {s.machine?.link === "bluetooth" && machine && (
              <div style={{ flexWrap: "wrap" }}>
                <span className="text">
                  <span className="t1">Find your roaster</span>
                  <span className="t2">{idle ? "Search for it over Bluetooth" : "Available when no roast is running"}</span>
                </span>
                <button type="button" className="btn on-s2" style={small} disabled={!idle} aria-expanded={finding && idle} onClick={() => setFinding(!finding)}>
                  {finding && idle ? "Close" : "Search"}
                </button>
                {finding && idle && (
                  <div style={{ flexBasis: "100%", padding: 0 }}>
                    <BluetoothFinder
                      machine={machine}
                      onPick={(port) => {
                        setFinding(false);
                        update({ machine: { id: machine.id, link: "bluetooth", port } });
                      }}
                    />
                  </div>
                )}
              </div>
            )}
            <div>
              <span className="text"><span className="t1">Forget this machine</span><span className="t2">You'll go through setup again. Your roasts are kept.</span></span>
              <button type="button" className="btn-ghost" style={{ color: "var(--danger)" }} onClick={() => setForgetting(true)}>Forget</button>
            </div>
          </div>
        </section>

        <CooldownSettings settings={s.cooldown} unit={s.unit} onChange={(cooldown) => update({ cooldown })} />

        <section>
          <h2 className="h3">Preheat</h2>
          <div className="card rows">
            <div><span className="text t2">Applied when you press Preheat on the Roast screen. Preheat never starts by itself.</span></div>
            <div>
              <div className="pre-grid">
                {(machine?.controls ?? []).filter((spec) => !isSwitch(spec.channel)).map((spec) => (
                  <ControlRow
                    key={spec.channel}
                    nested
                    label={CHANNELS[spec.channel]}
                    value={controlNumber(spec.channel, s.preheat[spec.channel], s.unit)}
                    unit={controlUnit(spec.channel)}
                    onStep={(d) => update({ preheat: { ...s.preheat, [spec.channel]: Math.max(spec.min, Math.min(spec.max, s.preheat[spec.channel] + d * spec.step)) } })}
                  />
                ))}
              </div>
            </div>
            <div>
              <span className="text"><span className="t1">Tell me when it's ready</span><span className="t2">When the bean and air temperatures have held steady</span></span>
              <Switch checked={s.preheatNotify} label="Tell me when preheat is ready" onChange={(preheatNotify) => update({ preheatNotify })} />
            </div>
            <div>
              <span className="text"><span className="t1">Stop preheat if nobody charges</span><span className="t2">Sets heat to 0% after this long at temperature</span></span>
              <Segmented label="Preheat timeout" value={s.preheatTimeoutMin ?? 0} options={[[0, "Never"], [10, "10 min"], [20, "20 min"], [30, "30 min"]]} onChange={(m) => update({ preheatTimeoutMin: m || null })} />
            </div>
          </div>
        </section>

        <ConsistencySettings settings={s.consistency} unit={s.unit} onChange={(consistency) => update({ consistency })} />

        <section>
          <h2 className="h3">Roasting</h2>
          <div className="card rows">
            <div>
              <span className="text"><span className="t1">Usual batch size</span><span className="t2">Pre-filled as green weight on every new roast</span></span>
              <GramStepper value={s.batchG} min={10} max={1000} label="Usual batch size in grams" onChange={(batchG) => update({ batchG })} />
            </div>
            <div>
              <span className="text"><span className="t1">Temperature unit</span></span>
              <Segmented label="Temperature unit" value={s.unit} options={[["C", "°C"], ["F", "°F"]]} onChange={(unit) => update({ unit })} />
            </div>
            <div>
              <span className="text"><span className="t1">Mark turning point automatically</span><span className="t2">You can move it after the roast</span></span>
              <Switch checked={s.autoTp} label="Mark turning point automatically" onChange={(autoTp) => update({ autoTp })} />
            </div>
            <div>
              <span className="text"><span className="t1">RoR window</span><span className="t2">Longer is smoother but reacts later</span></span>
              <Segmented label="RoR window" value={s.rorWindowS} options={[[15, "15 s"], [30, "30 s"], [60, "60 s"]]} onChange={(rorWindowS) => update({ rorWindowS })} />
            </div>
            <div>
              <span className="text"><span className="t1">Keyboard shortcuts</span><span className="t2">Space: Charge / next stage · D: Drop · ⌘Z / Ctrl+Z: Undo last mark</span></span>
            </div>
          </div>
        </section>

        <VoiceSettings speech={s.speech} unit={s.unit} onChange={(speech) => update({ speech })} />

        <section>
          <h2 className="h3">Quick buttons</h2>
          <QuickButtons buttons={s.quickButtons} unit={s.unit} onSave={(quickButtons) => update({ quickButtons })} />
        </section>

        <section>
          <h2 className="h3">Appearance</h2>
          <div className="card rows">
            <div>
              <span className="text"><span className="t1">Theme</span></span>
              <Segmented label="Theme" value={s.theme} options={[["dark", "Dark"], ["light", "Light"], ["system", "System"]]} onChange={(theme) => update({ theme })} />
            </div>
          </div>
        </section>

        <section>
          <h2 className="h3">Data</h2>
          <div className="card rows">
            <div>
              <span className="text">
                <span className="t1">Roast folder</span>
                <span className="t2">{library.dataDir} · {library.roasts.length} roasts · {(library.dataBytes / 1_000_000).toFixed(1)} MB</span>
              </span>
              <button type="button" className="btn on-s2" style={small} onClick={() => void attempt(api.openDataDir())}>Open</button>
              <button
                type="button"
                className="btn on-s2"
                style={small}
                onClick={async () => {
                  const path = await open({ directory: true, defaultPath: library.dataDir });
                  if (typeof path === "string") void attempt(api.setDataDir(path).then(() => toast("Using the new folder. Nothing was moved.")));
                }}
              >
                Change
              </button>
            </div>
            <div>
              <span className="text"><span className="t1">Export everything</span><span className="t2">All roasts, profiles and rules as one .zip</span></span>
              <button
                type="button"
                className="btn on-s2"
                style={small}
                onClick={async () => {
                  const path = await save({ defaultPath: "calderaos-export.zip", filters: [{ name: "Zip", extensions: ["zip"] }] });
                  if (path) void attempt(api.exportAll(path).then(() => toast("Export saved")));
                }}
              >
                Export
              </button>
            </div>
            <div style={{ opacity: 0.6 }}>
              <span className="text"><span className="t1">Import from Artisan</span><span className="t2">.alog roasts and profiles</span></span>
              <span className="badge badge-soon">Coming soon</span>
            </div>
          </div>
        </section>

        <section>
          <h2 className="h3">AI roast feedback</h2>
          <div className="card rows">
            <div style={{ opacity: 0.6 }}>
              <label className="text">
                <span className="t1">Your LLM API key</span>
                <span className="t2">Optional. Used only when you ask for feedback on a roast.</span>
                <input className="input" type="password" disabled style={{ marginTop: 8 }} />
              </label>
              <span className="badge badge-soon">Coming later</span>
            </div>
          </div>
        </section>

        <section>
          <h2 className="h3">About</h2>
          <div className="card rows">
            <div>
              <span className="text"><span className="t1">CalderaOS 0.1.0</span><span className="t2">Source available · works fully offline</span></span>
              <button type="button" className="btn-ghost" onClick={() => void attempt(openUrl(REPOSITORY))}>Source code</button>
            </div>
          </div>
        </section>
      </div>

      {forgetting && (
        <Confirm
          title="Forget this machine?"
          message="You'll go through setup again. Your roasts are kept."
          confirm="Forget"
          onCancel={() => setForgetting(false)}
          onConfirm={() => {
            setForgetting(false);
            void send({ type: "forget_machine" });
          }}
        />
      )}
    </div>
  );
}
