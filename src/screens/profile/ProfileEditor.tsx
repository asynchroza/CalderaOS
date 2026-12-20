// Drawing a profile: the curve to aim for and the plan for Heat, Air and Drum.
import { useEffect, useRef, useState } from "react";
import * as api from "../../ipc/api";
import type { EventType } from "../../ipc/bindings/EventType";
import type { Point } from "../../ipc/bindings/Point";
import type { Profile } from "../../ipc/bindings/Profile";
import type { ProfilePreview } from "../../ipc/bindings/ProfilePreview";
import type { Step } from "../../ipc/bindings/Step";
import type { TempUnit } from "../../ipc/bindings/TempUnit";
import { Confirm, Segmented, Switch } from "../../components/ui";
import { CHANNELS, EVENTS, clock, fromUnit, rateToUnit, temp, toUnit } from "../../lib/format";
import {
  PLANNED, STAGES, TEMPLATES, insertPoint, movePoint, newProfile, nextStep, ordered, pointName, stepTime,
  type Planned, type Template,
} from "../../lib/profile";
import { attempt, useStore, type EditorRequest } from "../../store";
import { RoastPicker } from "../RoastPicker";
import { EditorGraph } from "./EditorGraph";

const HINTS: Record<Planned, string> = {
  heat: "Steps at any time or stage. RAMP changes gradually to the next step. Tap a value for Auto: CalderaOS follows the curve from there.",
  air: "Fan speed. Add as many steps as you like; RAMP blends to the next one.",
  drum: "Drum speed. Add as many steps as you like; RAMP blends to the next one.",
};

function Stepper({ label, text, onStep, children }: { label: string; text?: string; onStep: (d: 1 | -1) => void; children?: React.ReactNode }) {
  return (
    <span className="stp" role="group" aria-label={label}>
      <button type="button" aria-label={`Lower ${label}`} onClick={() => onStep(-1)}>−</button>
      {children ?? <span>{text}</span>}
      <button type="button" aria-label={`Raise ${label}`} onClick={() => onStep(1)}>+</button>
    </span>
  );
}

function StepRow({ channel, step, points, n, onChange, onRemove, removable }: {
  channel: Planned;
  step: Step;
  points: Point[];
  n: number;
  onChange: (s: Step) => void;
  onRemove: () => void;
  removable: boolean;
}) {
  const name = `${CHANNELS[channel]} step ${n}`;
  const auto = step.value === "auto";
  const end = points[points.length - 1].t;
  const at = step.at;
  const setValue = (d: 1 | -1) => onChange({ ...step, value: step.value === "auto" ? 60 : Math.max(0, Math.min(100, step.value + 5 * d)) });

  return (
    <div className="srow" role="group" aria-label={name}>
      <button
        type="button"
        className="kind"
        title="Switch between a time and a stage"
        onClick={() => onChange({ ...step, at: at.type === "time" ? { type: "stage", event: "fc_start" } : { type: "time", t: stepTime(step, points) } })}
      >
        {at.type === "time" ? "TIME" : "STAGE"}
      </button>
      {at.type === "time" ? (
        <Stepper label={`${name} time`} text={clock(at.t)} onStep={(d) => onChange({ ...step, at: { type: "time", t: Math.max(0, Math.min(end, at.t + 5 * d)) } })} />
      ) : (
        <select className="step-stage" aria-label={`${name} stage`} value={at.event} onChange={(e) => onChange({ ...step, at: { type: "stage", event: e.target.value as EventType } })}>
          {STAGES.map((e) => <option key={e} value={e}>{EVENTS[e]}</option>)}
        </select>
      )}
      <Stepper label={`${name} value`} onStep={setValue}>
        {channel === "heat" ? (
          <button
            type="button"
            className="val"
            title="Tap to switch between a value and Auto"
            style={{ color: auto ? "var(--heat)" : undefined }}
            onClick={() => onChange({ ...step, value: auto ? 60 : "auto", transition: "hold" })}
          >
            {auto ? "Auto" : `${step.value}%`}
          </button>
        ) : (
          <span>{step.value}%</span>
        )}
      </Stepper>
      {auto ? (
        <span />
      ) : (
        <button
          type="button"
          className="tr"
          aria-label={`${name} ramp`}
          aria-pressed={step.transition === "ramp"}
          title="Hold this value until the next step, or ramp gradually to it"
          style={step.transition === "ramp" ? { background: `var(--${channel})`, color: "var(--oncta)" } : undefined}
          onClick={() => onChange({ ...step, transition: step.transition === "ramp" ? "hold" : "ramp" })}
        >
          {step.transition === "ramp" ? "RAMP" : "HOLD"}
        </button>
      )}
      <button type="button" className="x" aria-label={`Remove ${name}`} disabled={!removable} onClick={onRemove}>×</button>
    </div>
  );
}

/** What the editor opens with. A profile made before curves takes its curve from its roast. */
async function load(request: EditorRequest, profiles: Profile[], machineId: string | null): Promise<Profile> {
  const saved = profiles.find((p) => p.id === request.profileId);
  if (saved?.curve && saved.plan) return structuredClone(saved);
  if (saved) {
    const copy = saved.referenceRoastId ? await api.profileFromRoast(saved.referenceRoastId) : newProfile(machineId);
    return { ...copy, id: saved.id, name: saved.name, createdAt: saved.createdAt, referenceRoastId: saved.referenceRoastId };
  }
  return request.roastId ? api.profileFromRoast(request.roastId) : newProfile(machineId);
}

export function ProfileEditor({ request, onClose }: { request: EditorRequest; onClose: (savedId?: string) => void }) {
  const library = useStore((s) => s.library)!;
  const unit: TempUnit = library.settings.unit;
  const [draft, setDraft] = useState<Profile | null>(null);
  const [preview, setPreview] = useState<ProfilePreview | null>(null);
  const [selected, setSelected] = useState(3);
  const [dirty, setDirty] = useState(!request.profileId);
  const [picking, setPicking] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const side = useRef<HTMLElement>(null);

  useEffect(() => {
    let current = true;
    void attempt(load(request, library.profiles, library.settings.machine?.id ?? null)).then((p) => {
      if (!current) return;
      if (p) setDraft(p);
      else onClose();
    });
    return () => {
      current = false;
    };
    // Opened once: later changes to the library must not overwrite what is being edited.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Rust draws the curve and the lanes. The name has no bearing on them.
  const shape = draft && JSON.stringify({ ...draft, name: "preview" });
  useEffect(() => {
    if (!shape) return;
    let current = true;
    void attempt(api.profilePreview(JSON.parse(shape))).then((p) => current && p && setPreview(p));
    return () => {
      current = false;
    };
  }, [shape]);

  if (!draft?.curve || !draft.plan) return <div className="page muted">Opening…</div>;
  const points = draft.curve.points;
  const plan = draft.plan;
  const drop = points[points.length - 1];
  const fc = points.find((p) => p.role === "fc_start")!;

  const change = (next: Partial<Profile>) => {
    setDraft((d) => d && { ...d, ...next });
    setDirty(true);
  };
  const setPoints = (next: Point[]) => change({ curve: { interpolation: "monotone-cubic", points: next } });
  const move = (i: number, t: number, bt: number) => {
    setPoints(movePoint(points, i, t, bt));
    setSelected(i);
  };
  const stepBt = (p: Point, d: number) => fromUnit(Math.round(toUnit(p.bt, unit)) + d, unit);
  /** A new point sits on the curve as it is now. */
  const addPoint = (t: number) => {
    const near = preview?.curve.reduce((a, b) => (Math.abs(b.t - t) < Math.abs(a.t - t) ? b : a));
    const added = near && insertPoint(points, t, Math.round(near.bt));
    if (!added) return;
    setPoints(added.points);
    setSelected(added.index);
  };
  const setSteps = (channel: Planned, steps: Step[]) => change({ plan: { ...plan, [channel]: steps } });
  const showLane = (channel: Planned) => side.current?.querySelector(`[data-plan="${channel}"]`)?.scrollIntoView({ behavior: "smooth", block: "start" });

  const template = draft.createdFrom?.type === "template" ? (draft.createdFrom.id as Template) : draft.createdFrom?.type === "blank" ? "blank" : null;
  const start = (key: Template) => {
    change({ curve: { interpolation: "monotone-cubic", points: TEMPLATES[key].points.map((p) => ({ ...p })) }, createdFrom: key === "blank" ? { type: "blank" } : { type: "template", id: key } });
    setSelected(3);
  };
  const tolerance = draft.follow.toleranceC;
  const autoCharge = draft.charge.autoDetect;
  const save = () => void attempt(api.saveProfile(draft)).then((p) => p && onClose(p.id));

  return (
    <div className="pe">
      <div className="pe-bar">
        <div className="grow">
          <div className="small muted">Automations / {request.profileId ? "Edit profile" : "New profile"}</div>
          <input className="pe-name" aria-label="Profile name" value={draft.name} onChange={(e) => change({ name: e.target.value })} />
        </div>
        <span className="small pe-summary">
          <span className="muted">Total</span> <b>{clock(drop.t)}</b>
          <span className="muted">DTR</span> <b>{Math.round(((drop.t - fc.t) / drop.t) * 100)}%</b>
          <span className="muted">Drop</span> <b>{temp(drop.bt, unit, 0)}</b>
        </span>
        <button type="button" className="btn-ghost" onClick={() => (dirty ? setLeaving(true) : onClose(request.profileId))}>Cancel</button>
        <button type="button" className="btn-cta pe-save" disabled={!draft.name.trim()} onClick={save}>Save profile</button>
      </div>

      <div className="pe-main">
        <section className="card pe-graph" aria-label="Curve and control plan">
          <div className="wrap-row" style={{ gap: 10 }}>
            <span className="small muted">Start from</span>
            <Segmented
              label="Start from"
              options={Object.entries(TEMPLATES).map(([key, t]) => [key, t.name] as const) as unknown as readonly (readonly [string, string])[]}
              value={template ?? ""}
              onChange={(key) => start(key as Template)}
            />
            <button type="button" className="btn on-s2" style={{ height: 44, fontSize: 13 }} onClick={() => setPicking(true)}>Copy a past roast…</button>
            <span className="grow" />
            <span className="xs muted row" style={{ gap: 14 }}>
              <span><span className="key" style={{ background: "var(--bt)" }} /> Target bean</span>
              <span><span className="key" style={{ background: "var(--ror)" }} /> RoR it implies</span>
            </span>
          </div>
          <div className="plot-wrap">
            {preview && <EditorGraph points={points} preview={preview} selected={selected} unit={unit} onSelect={setSelected} onMove={move} onAdd={addPoint} onLane={showLane} />}
          </div>
        </section>

        <aside className="pe-side" aria-label="Profile settings" ref={side}>
          <section className="box" aria-label="Curve points">
            <div className="box-head">
              <h2 className="h3">Curve points</h2>
              <button type="button" className="mini" onClick={() => addPoint(Math.round((points[points.length - 2].t + drop.t) / 10) * 5)}>+ Point</button>
            </div>
            {points.map((p, i) => {
              const name = pointName(points, i);
              return (
                <div key={i} className={i === selected ? "prow sel" : "prow"} role="group" aria-label={name}>
                  <span className="row" style={{ gap: 0, alignItems: "center", minWidth: 0 }}>
                    <button type="button" className="nm" onClick={() => setSelected(i)}>{name}</button>
                    {p.role === "custom" && (
                      <button type="button" className="x" aria-label={`Remove ${name}`} onClick={() => { setPoints(points.filter((_, j) => j !== i)); setSelected(i - 1); }}>×</button>
                    )}
                  </span>
                  <Stepper label={`${name} time`} text={clock(p.t)} onStep={(d) => move(i, p.t + 5 * d, p.bt)} />
                  <Stepper label={`${name} temperature`} text={temp(p.bt, unit, 0)} onStep={(d) => move(i, p.t, stepBt(p, d))} />
                </div>
              );
            })}
          </section>

          {PLANNED.map((channel) => (
            <section key={channel} className="box" data-plan={channel} aria-label={`${CHANNELS[channel]} plan`} style={{ boxShadow: `inset 3px 0 0 var(--${channel})` }}>
              <div className="box-head">
                <h2 className="h3">{CHANNELS[channel]}</h2>
                <button type="button" className="mini" aria-label={`Add ${CHANNELS[channel]} step`} onClick={() => setSteps(channel, [...plan[channel], nextStep(plan[channel], points)])}>+ Step</button>
              </div>
              <div className="xs muted" style={{ margin: "0 4px 8px" }}>{HINTS[channel]}</div>
              {ordered(plan[channel], points).map(({ step, index }, n) => (
                <StepRow
                  key={index}
                  channel={channel}
                  step={step}
                  points={points}
                  n={n + 1}
                  removable={plan[channel].length > 1}
                  onChange={(next) => setSteps(channel, plan[channel].map((s, j) => (j === index ? next : s)))}
                  onRemove={() => setSteps(channel, plan[channel].filter((_, j) => j !== index))}
                />
              ))}
            </section>
          ))}

          <section className="box pe-rows" aria-label="Charge and following">
            <div>
              <span className="grow"><span className="t1">Stay within</span><span className="xs muted">While Heat is Auto</span></span>
              <Segmented
                label="Stay within"
                options={[2, 3, 5].map((v) => [v, `± ${Math.round(rateToUnit(v, unit))}°`] as const)}
                value={tolerance}
                onChange={(toleranceC) => change({ follow: { ...draft.follow, toleranceC } })}
              />
            </div>
            <div>
              <span className="grow"><span className="t1">Preheat to</span><span className="xs muted">From the Charge point</span></span>
              <b>{temp(points[0].bt, unit, 0)}</b>
            </div>
            <div>
              <span className="grow">
                <span className="t1">Start when beans go in</span>
                <span className="xs muted">Bean temp drops {Math.round(rateToUnit(autoCharge.dropC, unit))}° within {autoCharge.withinS} s</span>
              </span>
              <Switch checked={autoCharge.enabled} label="Start when beans go in" onChange={(enabled) => change({ charge: { autoDetect: { ...autoCharge, enabled } } })} />
            </div>
          </section>
        </aside>
      </div>

      {picking && (
        <RoastPicker
          title="Copy a past roast"
          roasts={library.roasts}
          confirm="Copy its curve"
          onClose={() => setPicking(false)}
          onPick={(roastId) => {
            setPicking(false);
            // The curve only: the plans stay as they are.
            void attempt(api.profileFromRoast(roastId)).then((copy) => {
              if (!copy?.curve) return;
              change({ curve: copy.curve, createdFrom: copy.createdFrom, referenceRoastId: roastId });
              setSelected(3);
            });
          }}
        />
      )}
      {leaving && <Confirm title="Discard your changes?" message="The profile will not be saved." confirm="Discard" cancel="Keep editing" onCancel={() => setLeaving(false)} onConfirm={() => onClose(request.profileId)} />}
    </div>
  );
}
