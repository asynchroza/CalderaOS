import { Link } from "react-router";
import type { AppState } from "../../ipc/bindings/AppState";
import type { Library } from "../../ipc/bindings/Library";
import * as api from "../../ipc/api";
import { ControlRow, Popover, Switch } from "../../components/ui";
import { describeRule } from "../../lib/describe";
import { CHANNELS, batchNumber, clock, controlNumber, controlUnit, isSwitch, temp } from "../../lib/format";
import { attempt, send } from "../../store";
import { machineControls } from "./RightColumn";

interface Props {
  anchor: HTMLElement;
  state: AppState;
  library: Library;
  onClose: () => void;
}

export function AutomationsPopover({ anchor, state, library, onClose }: Props) {
  const profile = library.profiles.find((p) => p.id === state.session.setup.profileId);
  return (
    <Popover anchor={anchor} side="below" onClose={onClose} label="Automations">
      <div style={{ display: "flex", alignItems: "center", marginBottom: 6 }}>
        <span className="h3">Automations</span>
        <span className="grow" />
        <Link to="/automations" className="small muted" style={{ textDecoration: "none" }}>Edit rules</Link>
      </div>
      <div className="xs muted" style={{ marginBottom: 4 }}>Safety + every roast{profile ? ` + ${profile.name}` : ""}</div>
      {state.session.rules.map(({ rule, status }) => {
        const d = describeRule(rule, library.settings.unit);
        const text = status.state === "always_on" ? "Always on" : status.state === "off" ? "Off" : status.state === "ran" ? `Ran ${clock(status.t)}` : "Armed";
        return (
          <div key={rule.id} className="rule-line">
            <div className="grow">
              <div style={{ fontSize: 14, fontWeight: 600 }}>{d.when}</div>
              <div className="small muted">{d.then}</div>
            </div>
            <span className="xs muted">{text}</span>
            {status.state !== "always_on" && (
              <Switch checked={rule.enabled} label={`Rule: ${rule.name}`} onChange={(enabled) => void send({ type: "toggle_rule", id: rule.id, enabled })} />
            )}
          </div>
        );
      })}
    </Popover>
  );
}

export function ProfilePopover({ anchor, state, library, onClose }: Props) {
  const setup = state.session.setup;
  const items = [
    { id: null, name: "No profile", meta: "Free roast, nothing to follow" },
    ...library.profiles.map((p) => {
      const end = p.curve?.points[p.curve.points.length - 1];
      const reference = library.roasts.find((r) => r.id === p.referenceRoastId);
      const meta = end
        ? `Follows a curve · ${clock(end.t)} · ${temp(end.bt, library.settings.unit, 0)}`
        : reference ? `Reference ${batchNumber(reference.batch)} · ${clock(reference.totalS)}` : "Reference roast missing";
      return { id: p.id, name: p.name, meta };
    }),
  ];
  return (
    <Popover anchor={anchor} side="left" onClose={onClose} label="Profile">
      <div style={{ display: "flex", alignItems: "center", marginBottom: 8 }}>
        <span className="h3">Profile</span>
        <span className="grow" />
        <Link to="/automations" className="small muted" style={{ textDecoration: "none" }}>Manage</Link>
      </div>
      {items.map((p) => {
        const selected = p.id === setup.profileId && (p.id === null || setup.follow);
        return (
          <button
            type="button"
            key={p.id ?? "none"}
            className="link-row"
            aria-pressed={selected}
            style={{ borderRadius: 14, background: selected ? "var(--s2)" : "transparent" }}
            onClick={() => {
              void send({ type: "set_setup", setup: { ...setup, profileId: p.id, follow: true } });
              onClose();
            }}
          >
            <span className="grow"><span className="v">{p.name}</span><span className="k">{p.meta}</span></span>
            {selected && "✓"}
          </button>
        );
      })}
    </Popover>
  );
}

export function PreheatPopover({ anchor, state, library, onClose }: Props) {
  const settings = library.settings;
  return (
    <Popover anchor={anchor} side="left" onClose={onClose} label="Preheat">
      <div className="h3">Preheat</div>
      <div className="small muted" style={{ margin: "4px 0 10px" }}>
        Applied when you press Preheat. Saved for this machine.
        {state.session.armed && ` The target comes from ${state.session.armed.name}.`}
      </div>
      <div className="stack" style={{ gap: 6 }}>
        {machineControls(library, state).filter(({ spec }) => !isSwitch(spec.channel) && !(state.session.armed && spec.channel === "target")).map(({ spec }) => {
          const value = settings.preheat[spec.channel];
          return (
            <ControlRow
              key={spec.channel}
              nested
              label={CHANNELS[spec.channel]}
              value={controlNumber(spec.channel, value, settings.unit)}
              unit={controlUnit(spec.channel)}
              onStep={(d) => {
                const next = Math.max(spec.min, Math.min(spec.max, value + d * spec.step));
                void attempt(api.saveSettings({ ...settings, preheat: { ...settings.preheat, [spec.channel]: next } }));
              }}
            />
          );
        })}
      </div>
      <div style={{ display: "flex", alignItems: "center", gap: 12, paddingTop: 10 }}>
        <span className="grow"><span className="v" style={{ fontSize: 14 }}>Tell me when it's ready</span><span className="k">Bean temperature steady for 1 min</span></span>
        <Switch checked={settings.preheatNotify} label="Tell me when preheat is ready" onChange={(preheatNotify) => void attempt(api.saveSettings({ ...settings, preheatNotify }))} />
      </div>
    </Popover>
  );
}
