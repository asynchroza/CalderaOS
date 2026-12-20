import { useState } from "react";
import type { AppState } from "../../ipc/bindings/AppState";
import type { Channel } from "../../ipc/bindings/Channel";
import type { Library } from "../../ipc/bindings/Library";
import type { Setup } from "../../ipc/bindings/Setup";
import { CommitInput, Confirm, ControlRow } from "../../components/ui";
import { CHANNELS, EVENTS, controlNumber, controlUnit, isSwitch, loss } from "../../lib/format";
import { send } from "../../store";

export function machineControls(library: Library, state: AppState) {
  const id = library.settings.machine?.id;
  const machine = library.machines.find((m) => m.id === id) ?? library.machines[0];
  const values = state.session.controls;
  return (machine?.controls ?? []).map((spec) => ({ spec, value: values[spec.channel] }));
}

/** The levels and the target. The cooling fan has its own button, higher up. */
function Controls({ state, library }: { state: AppState; library: Library }) {
  const unit = library.settings.unit;
  return (
    <div className="stack">
      {machineControls(library, state)
        .filter(({ spec }) => !isSwitch(spec.channel))
        .map(({ spec, value }) => (
          <ControlRow
            key={spec.channel}
            label={CHANNELS[spec.channel as Channel]}
            value={controlNumber(spec.channel, value, unit)}
            unit={controlUnit(spec.channel)}
            onStep={(d) => {
              const next = Math.max(spec.min, Math.min(spec.max, value + d * spec.step));
              void send({ type: "set_control", channel: spec.channel, value: next });
            }}
          />
        ))}
    </div>
  );
}

/** Sits under the main button in every phase, so it is at hand just before Drop. */
function CoolingFan({ state, library }: { state: AppState; library: Library }) {
  const fan = machineControls(library, state).find(({ spec }) => spec.channel === "cooling");
  if (!fan) return null;
  const on = fan.value > 0;
  return (
    <button
      type="button"
      className="btn fan-btn"
      aria-pressed={on}
      onClick={() => void send({ type: "set_control", channel: "cooling", value: on ? fan.spec.min : fan.spec.max })}
    >
      {on ? "Stop cooling fan" : "Start cooling fan"}
    </button>
  );
}

interface Props {
  state: AppState;
  library: Library;
  onProfile: (anchor: HTMLElement) => void;
  onPreheatSettings: (anchor: HTMLElement) => void;
}

function BeforeCharge({ state, library, onProfile, onPreheatSettings }: Props) {
  const s = state.session;
  const preheating = s.phase === "preheating";
  const profile = library.profiles.find((p) => p.id === s.setup.profileId);
  const set = (change: Partial<Setup>) => void send({ type: "set_setup", setup: { ...s.setup, ...change } });
  const weight = s.setup.greenWeightG;
  const clampWeight = (v: number) => Math.max(10, Math.min(2000, Math.round(v)));

  return (
    <>
      <div className="row">
        <button type="button" className="btn preheat-btn" aria-pressed={preheating} onClick={() => void send({ type: "toggle_preheat" })}>
          {preheating && <span className="preheat-fill" style={{ width: `${Math.round((s.preheat?.progress ?? 0) * 100)}%` }} />}
          <span style={{ position: "relative" }}>{preheating ? "Stop preheat" : "Preheat"}</span>
        </button>
        <button type="button" className="btn-icon" style={{ width: 52, height: 52 }} aria-label="Preheat settings" onClick={(e) => onPreheatSettings(e.currentTarget)}>
          <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
            <path d="M4 7h10M18 7h2M4 17h4M12 17h8" /><circle cx="16" cy="7" r="2" /><circle cx="10" cy="17" r="2" />
          </svg>
        </button>
      </div>
      <button type="button" className="btn-cta" onClick={() => void send({ type: "charge" })}>Charge<kbd>Space</kbd></button>
      <div className="xs muted" style={{ textAlign: "center", paddingBottom: 6 }}>You can charge at any time, preheated or not.</div>
      <CoolingFan state={state} library={library} />

      <section className="card-sm" aria-label="Roast setup">
        <button type="button" className="link-row" onClick={(e) => onProfile(e.currentTarget)}>
          <span className="grow"><span className="k">Profile</span><span className="v">{profile?.name ?? "No profile"}</span></span>
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="var(--mu)" strokeWidth="2" strokeLinecap="round" aria-hidden="true"><path d="m9 6 6 6-6 6" /></svg>
        </button>
        <div className="divider" style={{ margin: "0 14px" }} />
        <label className="link-row">
          <span className="grow">
            <span className="k">Coffee</span>
            <CommitInput className="bare" value={s.setup.coffee} placeholder="Optional" onCommit={(coffee) => set({ coffee })} />
          </span>
        </label>
        <div className="divider" style={{ margin: "0 14px" }} />
        <div className="setup-row">
          <label>
            <span className="k">Green weight (g)</span>
            <input
              key={weight}
              className="bare"
              inputMode="numeric"
              defaultValue={weight}
              onBlur={(e) => {
                const v = Number(e.target.value);
                if (v > 0) set({ greenWeightG: clampWeight(v) });
                else e.target.value = String(weight);
              }}
              onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
            />
          </label>
          <button type="button" className="step" aria-label="Less green coffee" onClick={() => set({ greenWeightG: clampWeight(weight - 10) })}>−</button>
          <button type="button" className="step" aria-label="More green coffee" onClick={() => set({ greenWeightG: clampWeight(weight + 10) })}>+</button>
        </div>
      </section>
      <div style={{ height: 4 }} />
      <Controls state={state} library={library} />
    </>
  );
}

function Roasting({ state, library }: Props) {
  const s = state.session;
  return (
    <>
      <button type="button" className="btn-cta" onClick={() => void send({ type: "next_stage" })}>
        {EVENTS[s.nextStage ?? "drop"]}<kbd>Space</kbd>
      </button>
      <CoolingFan state={state} library={library} />
      <div className="row">
        {/* Once the big button itself says Drop, this one would be a duplicate. */}
        {s.nextStage !== "drop" && (
          <button type="button" className="btn" style={{ flex: 1 }} onClick={() => void send({ type: "drop" })}>Drop<kbd>D</kbd></button>
        )}
        <button type="button" className="btn-ghost" style={{ flex: 1 }} disabled={!s.canUndo} onClick={() => void send({ type: "undo" })}>Undo</button>
      </div>
      <div style={{ height: 8 }} />
      <Controls state={state} library={library} />
      <button type="button" className="btn" style={{ height: 52, borderRadius: 14 }} onClick={() => void send({ type: "cool_down" })}>Cool down</button>
    </>
  );
}

function Cooling({ state, library }: Props) {
  const s = state.session;
  const [roasted, setRoasted] = useState(s.roastedWeightG ? String(s.roastedWeightG) : "");
  const [notes, setNotes] = useState(s.notes);
  const [confirming, setConfirming] = useState(false);
  const grams = Number(roasted) > 0 ? Number(roasted) : null;

  return (
    <>
      <button type="button" className="btn-cta" onClick={() => void send({ type: "save" })}>Save roast</button>
      <CoolingFan state={state} library={library} />
      <section className="card-sm stack" style={{ padding: 14, gap: 12 }}>
        <label className="field">
          Roasted weight (g)
          <input
            className="input"
            inputMode="decimal"
            placeholder="Weigh after cooling"
            value={roasted}
            onChange={(e) => {
              const text = e.target.value.replace(/[^\d.]/g, "");
              setRoasted(text);
              void send({ type: "set_roasted_weight", grams: Number(text) > 0 ? Number(text) : null });
            }}
          />
        </label>
        <div className="small muted">{grams ? `${loss(s.setup.greenWeightG, grams)} weight loss` : "Weight loss appears here"}</div>
        <label className="field">
          Notes
          <textarea
            className="input"
            placeholder="How did it go?"
            value={notes}
            onChange={(e) => {
              setNotes(e.target.value);
              void send({ type: "set_notes", notes: e.target.value });
            }}
          />
        </label>
      </section>
      <div className="xs muted" style={{ padding: "4px 4px 0" }}>Cooling: Heat 0% · Air 100% · Drum 100%. You can still change controls below.</div>
      <Controls state={state} library={library} />
      <button type="button" className="btn-ghost" onClick={() => setConfirming(true)}>Discard roast</button>
      {confirming && (
        <Confirm
          title="Discard this roast?"
          message="It will not be saved."
          confirm="Discard"
          onCancel={() => setConfirming(false)}
          onConfirm={() => {
            setConfirming(false);
            void send({ type: "discard" });
          }}
        />
      )}
    </>
  );
}

export function RightColumn(props: Props) {
  const phase = props.state.session.phase;
  return (
    <aside className="stack" aria-label="Actions">
      {phase === "roasting" ? <Roasting {...props} /> : phase === "cooling" ? <Cooling {...props} /> : <BeforeCharge {...props} />}
    </aside>
  );
}
