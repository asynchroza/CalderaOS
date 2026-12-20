// The right-hand column of Profiles & automations. Every change is saved straight away.
import { useState } from "react";
import type { Action } from "../ipc/bindings/Action";
import type { Channel } from "../ipc/bindings/Channel";
import type { ControlSpec } from "../ipc/bindings/ControlSpec";
import type { EventType } from "../ipc/bindings/EventType";
import type { Rule } from "../ipc/bindings/Rule";
import type { TempUnit } from "../ipc/bindings/TempUnit";
import type { Trigger } from "../ipc/bindings/Trigger";
import { CommitInput, Confirm, Segmented, Switch } from "../components/ui";
import { describeRule } from "../lib/describe";
import { CHANNELS, EVENTS, clock, controlText, fromUnit, isSwitch, rateFromUnit, rateToUnit, toUnit } from "../lib/format";

const DEFAULT_TRIGGERS: Record<Trigger["type"], Trigger> = {
  event: { type: "event", event: "fc_start" },
  temp: { type: "temp", probe: "bt", op: ">=", value: 190 },
  time: { type: "time", after: "fc_start", seconds: 60 },
  ror: { type: "ror", op: "<=", value: 5, after: "fc_start" },
};

function Stepper({ text, label, onStep }: { text: string; label: string; onStep: (d: 1 | -1) => void }) {
  return (
    <div className="valbox" role="group" aria-label={label}>
      <button type="button" aria-label={`Lower ${label}`} onClick={() => onStep(-1)}>−</button>
      <span>{text}</span>
      <button type="button" aria-label={`Raise ${label}`} onClick={() => onStep(1)}>+</button>
    </div>
  );
}

function EventSelect({ value, onChange, label }: { value: EventType; onChange: (e: EventType) => void; label: string }) {
  return (
    <select className="sel" aria-label={label} value={value} onChange={(e) => onChange(e.target.value as EventType)}>
      {Object.entries(EVENTS).map(([key, name]) => (
        <option key={key} value={key}>{name}</option>
      ))}
    </select>
  );
}

interface Props {
  rule: Rule;
  unit: TempUnit;
  specs: ControlSpec[];
  onChange: (rule: Rule) => void;
  onDuplicate: () => void;
  onDelete: () => void;
}

export function RuleEditor({ rule, unit, specs, onChange, onDuplicate, onDelete }: Props) {
  const [confirming, setConfirming] = useState(false);
  const t = rule.trigger;
  const d = describeRule(rule, unit);
  const trigger = (next: Trigger) => onChange({ ...rule, trigger: next });
  const action = (i: number, next: Action) => onChange({ ...rule, actions: rule.actions.map((a, j) => (i === j ? next : a)) });
  const spec = (c: Channel) => specs.find((s) => s.channel === c) ?? { channel: c, min: 0, max: 100, step: 5 };
  // One step is one degree in whichever unit is shown.
  const stepTemp = (c: number, dir: number) => fromUnit(Math.round(toUnit(c, unit)) + dir, unit);

  const limit = t.type === "temp" && (
    <Stepper label="temperature" text={`${Math.round(toUnit(t.value, unit))}°`} onStep={(dir) => trigger({ ...t, value: stepTemp(t.value, dir) })} />
  );

  return (
    <>
      <div>
        <div className="lbl-caps">RULE</div>
        <CommitInput className="bare" style={{ fontSize: 20, fontWeight: 700 }} aria-label="Rule name" value={rule.name} onCommit={(name) => onChange({ ...rule, name })} />
        <div className="small muted">{d.when} → {d.then}</div>
      </div>

      {rule.locked ? (
        <div className="stack">
          <div className="lbl-caps">LIMIT</div>
          {limit}
          <div className="small muted">{d.then}</div>
        </div>
      ) : (
        <>
          <div className="stack" style={{ gap: 10 }}>
            <div className="lbl-caps">WHEN</div>
            <Segmented
              label="Trigger type"
              value={t.type}
              options={[["event", "Stage"], ["temp", "Temperature"], ["time", "Time"], ["ror", "RoR"]]}
              onChange={(type) => type !== t.type && trigger(DEFAULT_TRIGGERS[type])}
            />
            {t.type === "event" && (
              <div className="wrap-row small muted">
                The roast reaches <EventSelect label="Stage" value={t.event} onChange={(event) => trigger({ ...t, event })} />
              </div>
            )}
            {t.type === "temp" && (
              <div className="wrap-row">
                <Segmented label="Probe" value={t.probe} options={[["bt", "Bean"], ["et", "Air"]]} onChange={(probe) => trigger({ ...t, probe })} />
                <Segmented label="Comparison" value={t.op} options={[[">=", "≥"], ["<=", "≤"]]} onChange={(op) => trigger({ ...t, op })} />
                {limit}
              </div>
            )}
            {t.type === "time" && (
              <div className="wrap-row">
                <Stepper label="time" text={clock(t.seconds)} onStep={(dir) => trigger({ ...t, seconds: Math.max(0, t.seconds + 5 * dir) })} />
                <span className="small muted">after</span>
                <EventSelect label="After" value={t.after} onChange={(after) => trigger({ ...t, after })} />
              </div>
            )}
            {t.type === "ror" && (
              <div className="wrap-row">
                <Segmented label="Comparison" value={t.op} options={[[">=", "≥"], ["<=", "≤"]]} onChange={(op) => trigger({ ...t, op })} />
                <Stepper
                  label="rate of rise"
                  text={`${rateToUnit(t.value, unit).toFixed(1)} °/min`}
                  onStep={(dir) => trigger({ ...t, value: rateFromUnit(Math.max(0, Math.round((rateToUnit(t.value, unit) + 0.5 * dir) * 10) / 10), unit) })}
                />
                <span className="small muted">after</span>
                <EventSelect label="After" value={t.after} onChange={(after) => trigger({ ...t, after })} />
              </div>
            )}
          </div>

          <div className="stack">
            <div className="lbl-caps">THEN</div>
            {rule.actions.map((a, i) => (
              <div className="act" key={i}>
                {a.type === "set" ? (
                  <>
                    <select
                      aria-label="Control"
                      value={a.channel}
                      onChange={(e) => {
                        const channel = e.target.value as Channel;
                        // A level does not carry over to or from a temperature or a switch.
                        const isLevel = a.channel !== "target" && !isSwitch(a.channel);
                        const value = isSwitch(channel) ? 1 : channel === "target" ? 200 : isLevel ? a.value : 50;
                        action(i, { type: "set", channel, value });
                      }}
                    >
                      {specs.map((s) => (
                        <option key={s.channel} value={s.channel}>Set {CHANNELS[s.channel]}</option>
                      ))}
                    </select>
                    {isSwitch(a.channel) ? (
                      <Segmented label={CHANNELS[a.channel]} value={a.value > 0 ? 1 : 0} options={[[1, "On"], [0, "Off"]]} onChange={(value) => action(i, { ...a, value })} />
                    ) : (
                      <>
                      <span className="v">{controlText(a.channel, a.value, unit)}</span>
                      <button type="button" aria-label={`Lower ${CHANNELS[a.channel]}`} onClick={() => action(i, { ...a, value: Math.max(spec(a.channel).min, a.value - spec(a.channel).step) })}>−</button>
                      <button type="button" aria-label={`Raise ${CHANNELS[a.channel]}`} onClick={() => action(i, { ...a, value: Math.min(spec(a.channel).max, a.value + spec(a.channel).step) })}>+</button>
                      </>
                    )}
                  </>
                ) : (
                  <>
                    <span className="small muted">Alert</span>
                    <CommitInput aria-label="Alert message" style={{ marginLeft: 8 }} value={a.message} onCommit={(message) => action(i, { ...a, message })} />
                  </>
                )}
                <button type="button" aria-label="Remove action" onClick={() => onChange({ ...rule, actions: rule.actions.filter((_, j) => j !== i) })}>×</button>
              </div>
            ))}
            <div className="row">
              <button type="button" className="btn" style={{ height: 44, fontSize: 13 }} onClick={() => onChange({ ...rule, actions: [...rule.actions, { type: "set", channel: "air", value: 50 }] })}>+ Set a control</button>
              <button type="button" className="btn" style={{ height: 44, fontSize: 13 }} onClick={() => onChange({ ...rule, actions: [...rule.actions, { type: "alert", message: "Check the roast", level: "info" }] })}>+ Alert</button>
            </div>
          </div>
        </>
      )}

      <div className="stack" style={{ gap: 10 }}>
        <div className="lbl-caps">OPTIONS</div>
        {rule.locked ? (
          <div className="small muted">Runs every time the limit is crossed, again after it falls {Math.round(rateToUnit(rule.hysteresis ?? 5, unit))}° below.</div>
        ) : (
          <>
            {(t.type === "temp" || t.type === "ror") && (
              <Segmented
                label="Repeat"
                value={rule.repeat}
                options={[["once", "Once per roast"], ["while", "Every time it's true"]]}
                onChange={(repeat) => onChange({ ...rule, repeat, hysteresis: repeat === "while" ? (rule.hysteresis ?? (t.type === "ror" ? 1 : 5)) : rule.hysteresis })}
              />
            )}
            <div style={{ display: "flex", alignItems: "center" }}>
              <span className="grow" style={{ fontWeight: 500 }}>Turned on</span>
              <Switch checked={rule.enabled} label="Rule turned on" onChange={(enabled) => onChange({ ...rule, enabled })} />
            </div>
          </>
        )}
      </div>

      {!rule.locked && (
        <div className="row">
          <button type="button" className="btn-ghost" onClick={onDuplicate}>Duplicate</button>
          <span className="grow" />
          <button type="button" className="btn-ghost" style={{ color: "var(--danger)" }} onClick={() => setConfirming(true)}>Delete rule</button>
        </div>
      )}
      {confirming && (
        <Confirm title="Delete this rule?" message={`${d.when} → ${d.then}`} confirm="Delete" onCancel={() => setConfirming(false)} onConfirm={() => { setConfirming(false); onDelete(); }} />
      )}
    </>
  );
}
