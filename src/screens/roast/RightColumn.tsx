import { useState } from "react";
import type { AppState } from "../../ipc/bindings/AppState";
import type { Channel } from "../../ipc/bindings/Channel";
import type { Library } from "../../ipc/bindings/Library";
import type { Setup } from "../../ipc/bindings/Setup";
import { CommitInput, Confirm, ControlRow } from "../../components/ui";
import { CHANNELS, EVENTS, clock, controlNumber, controlUnit, isSwitch, loss, rateToUnit, temp } from "../../lib/format";
import { driftText, ordinal, waitingText } from "../../lib/thermal";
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
      {on ? "Stop cooling tray fan" : "Start cooling tray fan"}
    </button>
  );
}

interface Props {
  state: AppState;
  library: Library;
  onProfile: (anchor: HTMLElement) => void;
  onPreheatSettings: (anchor: HTMLElement) => void;
}

/** What charge will set going, shown while a followable profile is selected. */
function WillFollow({ state, library, onProfile }: Pick<Props, "state" | "library" | "onProfile">) {
  const s = state.session;
  const armed = s.armed!;
  // A later batch may preheat a little under the profile's charge temperature.
  const at = temp(s.preheat?.target ?? armed.chargeBt, library.settings.unit, 0);
  const preheat =
    s.phase !== "preheating" ? `Not started · ${at}` : s.preheat?.ready ? `At ${at} · ready` : s.preheat?.readiness.state === "heating" ? `Heating to ${at}` : `Soaking at ${at}`;
  return (
    <section className="card-sm follow-card" aria-label="Profile to follow">
      <div className="xs muted">Will follow</div>
      <div className="h3">{armed.name}</div>
      <div className="between small"><span className="muted">Preheat</span><b style={{ color: s.preheat?.ready ? "var(--on)" : undefined }}>{preheat}</b></div>
      <div className="between small"><span className="muted">Charge</span><b>{armed.autoDetect ? "Detected automatically" : "Press Charge"}</b></div>
      <button type="button" className="small muted" style={{ alignSelf: "flex-start", textDecoration: "underline", padding: "6px 0" }} onClick={(e) => onProfile(e.currentTarget)}>Change profile</button>
    </section>
  );
}

/** Is the machine as hot, right through, as it should be for beans? */
function ReadyToCharge({ state, library }: { state: AppState; library: Library }) {
  const preheat = state.session.preheat;
  if (!preheat) return null;
  const unit = library.settings.unit;
  const { ready, readiness, airTarget, offsetC, batchInSession } = preheat;
  return (
    <section className="card-sm follow-card" aria-label="Ready to charge">
      <div className="row" style={{ alignItems: "center" }}>
        <span className="dot" style={{ width: 9, height: 9, background: ready ? "var(--on)" : "var(--warm)" }} />
        <span className="h3">{ready ? "Ready to charge" : "Not ready to charge"}</span>
      </div>
      <div className="small muted" style={{ lineHeight: 1.45 }}>{waitingText(readiness, airTarget, unit)}</div>
      {batchInSession > 1 && (
        <div className="xs muted">
          {ordinal(batchInSession)} batch this session{offsetC > 0 ? ` · preheating ${rateToUnit(offsetC, unit).toFixed(0)}° lower` : ""}
        </div>
      )}
    </section>
  );
}

const TAGS = { auto: "Auto", plan: "Plan", manual: "Manual", safety: "Safety", paused: "Follow again" } as const;

function FollowRow({ state, library, channel, mode }: { state: AppState; library: Library; channel: Channel; mode: keyof typeof TAGS }) {
  const control = machineControls(library, state).find(({ spec }) => spec.channel === channel);
  if (!control) return null;
  const { spec, value } = control;
  const name = CHANNELS[channel];
  const step = (d: 1 | -1) => {
    // Auto moves in whole percent; land back on the control's own steps.
    const next = Math.max(spec.min, Math.min(spec.max, (Math.round(value / spec.step) + d) * spec.step));
    void send({ type: "set_control", channel, value: next });
  };
  return (
    <div className="crow" role="group" aria-label={name}>
      <span className="lbl">{name}</span>
      <span className="val"><span className="num">{Math.round(value)}</span><span className="unit">{controlUnit(channel)}</span></span>
      <button type="button" className="s" aria-label={`Lower ${name}`} onClick={() => step(-1)}>−</button>
      <button type="button" className="s" aria-label={`Raise ${name}`} onClick={() => step(1)}>+</button>
      {mode === "paused" ? (
        <button type="button" className="tag" aria-label={`Follow again: ${name}`} onClick={() => void send({ type: "resume_control", channel })}>{TAGS.paused}</button>
      ) : (
        <span className="tag" style={{ color: mode === "auto" ? "var(--prof)" : mode === "safety" ? "var(--danger)" : undefined }}>{TAGS[mode]}</span>
      )}
    </div>
  );
}

const WAITING = "Waiting for you. Air and Drum stay as they were until you tap.";

function Following({ state, library }: Props) {
  const s = state.session;
  const follow = s.follow!;
  const unit = library.settings.unit;
  const on = follow.mode === "following";
  const fc = s.events.find((e) => e.type === "fc_start");
  const dry = s.events.find((e) => e.type === "dry_end");
  const { drop } = follow;
  const due = drop.due !== null;

  return (
    <>
      <section className={on ? "card-sm follow-card on" : "card-sm follow-card"} aria-label="Following">
        <div className="row" style={{ alignItems: "center" }}>
          <span className="dot" style={{ width: 9, height: 9, background: on ? "var(--prof)" : "var(--mu)" }} />
          <span className="h3">{on ? "Following profile" : "You are in control"}</span>
        </div>
        <div className="small muted" style={{ lineHeight: 1.45 }}>
          {on
            ? `CalderaOS runs the plan: Heat keeps the bean curve within ± ${Math.round(rateToUnit(follow.toleranceC, unit))}° when it's on Auto; Air and Drum follow their steps.`
            : "Following is paused. The profile stays on the graph so you can steer by eye."}
        </div>
        {follow.drift && (
          <div className="small" style={{ color: "var(--warm)", fontWeight: 600, lineHeight: 1.45 }}>{driftText(follow.drift, unit)}</div>
        )}
        {on ? (
          <button type="button" className="btn on-s2" onClick={() => void send({ type: "take_over" })}>Take over</button>
        ) : (
          <button type="button" className="btn" style={{ background: "var(--cta)", color: "var(--oncta)" }} onClick={() => void send({ type: "follow_again" })}>Follow profile again</button>
        )}
      </section>

      {!dry && s.nextStage === "dry_end" && (
        <section className="card-sm follow-card" aria-label="Dry end">
          <div className="between xs muted">
            <span>Next</span>
            <span>{`expected ~${clock(follow.dryT)} · ${temp(follow.dryBt, unit, 0)}`}</span>
          </div>
          <button type="button" className="btn-cta" style={{ height: 56, fontSize: 17 }} onClick={() => void send({ type: "next_stage" })}>
            Dry end<kbd>Space</kbd>
          </button>
          <div className="xs muted" style={{ textAlign: "center" }}>
            {follow.waiting.includes("dry_end") ? WAITING : "Optional. It is marked by itself at the profile's temperature."}
          </div>
        </section>
      )}

      {(!fc || fc.estimated) && (
        <section className="card-sm follow-card" aria-label="First crack">
          <div className="between xs muted">
            <span>{fc ? `First crack · estimated ${clock(fc.t)}` : "Next"}</span>
            <span>{fc ? "tap if you heard it" : `expected ~${clock(follow.fcT)} · ${temp(follow.fcBt, unit, 0)}`}</span>
          </div>
          <button type="button" className="btn-cta" style={{ height: 56, fontSize: 17 }} onClick={() => void send({ type: "first_crack" })}>
            First crack{s.nextStage === "fc_start" && <kbd>Space</kbd>}
          </button>
          <div className="xs muted" style={{ textAlign: "center" }}>
            {follow.waiting.includes("fc_start") ? WAITING : "Optional. Tap when you hear it for an exact DTR."}
          </div>
        </section>
      )}

      <section className={due ? "card-sm follow-card due" : "card-sm follow-card"} aria-label="Drop">
        <div className="between">
          <b>{due ? "Drop now" : `Drop in ${clock(drop.remainingS)}`}</b>
          <span className="xs" style={{ opacity: 0.75 }}>at {clock(drop.t)} · {temp(drop.bt, unit, 0)}</span>
        </div>
        <div className="track"><span style={{ width: `${Math.round((due ? 1 : drop.progress) * 100)}%` }} /></div>
        <div className="row" style={{ alignItems: "center" }}>
          <span className="xs grow" style={{ opacity: 0.75 }}>
            {drop.due === "bean" ? "Bean reached the drop temperature" : drop.due === "time" ? "The profile's drop time has passed" : drop.remainingS <= 30 ? "Get ready…" : "An alert counts down the last 30 s"}
          </span>
          <button type="button" className="btn on-s2" style={{ height: 44, fontSize: 13 }} onClick={() => void send({ type: "drop" })}>Drop now<kbd>D</kbd></button>
        </div>
      </section>

      {follow.controls.map((c) => <FollowRow key={c.channel} state={state} library={library} channel={c.channel} mode={c.mode} />)}
      <CoolingFan state={state} library={library} />
      <div className="row">
        <button type="button" className="btn-ghost" style={{ flex: 1 }} disabled={!s.canUndo} onClick={() => void send({ type: "undo" })}>Undo</button>
      </div>
      {state.simulated && <span className="xs muted" style={{ textAlign: "center" }}>Simulated roaster: the temperatures do not respond to Heat.</span>}
    </>
  );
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
      {s.armed && <WillFollow state={state} library={library} onProfile={onProfile} />}
      <ReadyToCharge state={state} library={library} />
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
      <button type="button" className="btn-cta" onClick={() => void send({ type: "charge" })}>{s.armed ? "Charge now" : "Charge"}<kbd>Space</kbd></button>
      {s.armed ? (
        <button type="button" className="btn-ghost" onClick={() => set({ follow: false })}>Roast without following</button>
      ) : (
        <div className="xs muted" style={{ textAlign: "center", paddingBottom: 6 }}>You can charge at any time, preheated or not.</div>
      )}
      {!s.setup.follow && profile?.curve && (
        <button type="button" className="btn" onClick={() => set({ follow: true })}>Follow {profile.name}</button>
      )}
      <CoolingFan state={state} library={library} />
      {state.simulated && s.armed?.detect && (
        <button type="button" className="btn" onClick={() => void send({ type: "simulate_beans" })}>Beans in (simulator)</button>
      )}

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

function Roasting(props: Props) {
  const { state, library } = props;
  const s = state.session;
  if (s.follow) return <Following {...props} />;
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
      {!s.cooldown && <div className="xs muted" style={{ padding: "4px 4px 0" }}>Cooling: Heat 0% · Air 100% · Drum 100%. You can still change controls below.</div>}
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
