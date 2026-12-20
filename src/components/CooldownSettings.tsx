// Settings → Machine cool down. Saved for the machine as soon as they change; Rust keeps them
// within their limits.
import type { CooldownSettings as Cooldown } from "../ipc/bindings/CooldownSettings";
import type { TempUnit } from "../ipc/bindings/TempUnit";
import { temp, toUnit } from "../lib/format";
import { send } from "../store";
import { Switch } from "./ui";

/** The preview's starting temperature, and the drum speed shown for "Current". */
const EXAMPLE_C = 212;
const EXAMPLE_DRUM = 60;

function Stepper({ label, text, onStep }: { label: string; text: string; onStep: (direction: 1 | -1) => void }) {
  return (
    <span className="valbox" role="group" aria-label={label}>
      <button type="button" aria-label={`Lower ${label}`} onClick={() => onStep(-1)}>−</button>
      <span>{text}</span>
      <button type="button" aria-label={`Raise ${label}`} onClick={() => onStep(1)}>+</button>
    </span>
  );
}

function Preview({ c, unit }: { c: Cooldown; unit: TempUnit }) {
  const drum = c.drumStart ?? EXAMPLE_DRUM;
  const y = (percent: number) => 140 - percent * 1.2;
  const line = (from: number, to: number) => `M40 ${y(from)} L740 ${y(Math.min(from, to))} L740 ${y(0)}`;
  const from = temp(EXAMPLE_C, unit, 0);
  const finish = temp(c.finishC, unit, 0);
  return (
    <div style={{ flexDirection: "column", alignItems: "stretch", gap: 8 }}>
      <div>
        <b className="small">Preview</b>
        <span className="small muted" style={{ marginLeft: 10 }}>From {from} (example) to {finish}{c.drumStart === null ? `, drum shown at ${EXAMPLE_DRUM}%` : ""}</span>
      </div>
      <svg viewBox="0 0 760 170" style={{ width: "100%", height: "auto" }} role="img" aria-label="Air and Drum settings against air temperature" fontFamily="Inter, sans-serif" fontSize={11}>
        <g stroke="var(--s2)">{[100, 50, 0].map((p) => <line key={p} x1={40} x2={740} y1={y(p)} y2={y(p)} />)}</g>
        <g fill="var(--mu)">
          {[100, 50, 0].map((p) => <text key={p} x={34} y={y(p) + 4} textAnchor="end">{p}%</text>)}
          <text x={40} y={162}>{from} · cooling starts</text>
          <text x={740} y={162} textAnchor="end">{finish} · off</text>
        </g>
        <path d={line(c.airStart, c.airMin)} fill="none" stroke="var(--air)" strokeWidth={2.5} />
        <path d={line(drum, c.drumMin)} fill="none" stroke="var(--drum)" strokeWidth={2.5} />
        <path d="M40 140 L740 140" stroke="var(--heat)" strokeWidth={2.5} strokeDasharray="6 5" />
        <g fontWeight={700}>
          <text x={48} y={y(c.airStart) - 6} fill="var(--air)">Air</text>
          <text x={48} y={y(drum) + 16} fill="var(--drum)">Drum</text>
          <text x={48} y={134} fill="var(--heat)">Heat 0%</text>
        </g>
      </svg>
    </div>
  );
}

export function CooldownSettings({ settings: c, unit, onChange }: { settings: Cooldown; unit: TempUnit; onChange: (c: Cooldown) => void }) {
  const set = (change: Partial<Cooldown>) => onChange({ ...c, ...change });
  const percent = (label: string, value: number, key: "airStart" | "airMin" | "drumMin") => (
    <span className="cap">
      {label.endsWith("start") ? "Start" : "Lowest before off"}
      <Stepper label={label} text={`${Math.round(value)}%`} onStep={(d) => set({ [key]: value + 5 * d })} />
    </span>
  );
  // 100% is followed by "Current", which keeps the speed the drum already has.
  const drumStart = (d: 1 | -1) => {
    if (c.drumStart === null) return d < 0 ? set({ drumStart: 95 }) : undefined;
    const next = c.drumStart + 5 * d;
    set({ drumStart: next > 100 ? null : next });
  };

  return (
    <section id="machine-cooldown" aria-label="Machine cool down">
      <h2 className="h3" style={{ marginBottom: 2 }}>Machine cool down</h2>
      <div className="small muted" style={{ margin: "0 0 8px 4px" }}>Used by <b style={{ color: "var(--tx)" }}>Cool down machine</b> in the machine panel. Saved for this machine.</div>
      <div className="card rows">
        <div>
          <span className="text"><span className="t1">Heat</span><span className="t2">Always switched off first. Not adjustable.</span></span>
          <b style={{ color: "var(--heat)" }}>0% straight away</b>
        </div>
        <div>
          <span className="text">
            <span className="t1">Finish at</span>
            <span className="t2">Air and Drum switch off when the air temperature reaches this ({Math.round(toUnit(30, unit))}–{Math.round(toUnit(100, unit))}°)</span>
          </span>
          <Stepper label="finish temperature" text={temp(c.finishC, unit, 0)} onStep={(d) => set({ finishC: c.finishC + 5 * d })} />
        </div>
        <div>
          <span className="text"><span className="t1" style={{ color: "var(--air)" }}>Air</span><span className="t2">Starts high to pull heat out, then eases down as the drum cools</span></span>
          {percent("Air start", c.airStart, "airStart")}
          {percent("Air minimum", c.airMin, "airMin")}
        </div>
        <div>
          <span className="text"><span className="t1" style={{ color: "var(--drum)" }}>Drum</span><span className="t2">Keeps turning so the drum cools evenly, then slows down. "Current" keeps the speed it had.</span></span>
          <span className="cap">
            Start
            <Stepper label="Drum start" text={c.drumStart === null ? "Current" : `${Math.round(c.drumStart)}%`} onStep={drumStart} />
          </span>
          {percent("Drum minimum", c.drumMin, "drumMin")}
        </div>
        <Preview c={c} unit={unit} />
        <div>
          <span className="text"><span className="t1">Show as hot above</span><span className="t2">When not roasting, the machine pill gets a warm outline and shows the temperature</span></span>
          <Stepper label="hot threshold" text={temp(c.hotC, unit, 0)} onStep={(d) => set({ hotC: c.hotC + 5 * d })} />
        </div>
        <div>
          <span className="text"><span className="t1">Ask before cooling during a roast</span><span className="t2">Cooling mid-roast stops the heat, so confirm first</span></span>
          <Switch checked={c.askDuringRoast} label="Ask before cooling during a roast" onChange={(askDuringRoast) => set({ askDuringRoast })} />
        </div>
        <div>
          <span className="text"><span className="t1">Cool down automatically after saving a roast</span><span className="t2">Starts when you press Save roast. Charging again cancels it.</span></span>
          <Switch checked={c.autoAfterSave} label="Cool down automatically after saving a roast" onChange={(autoAfterSave) => set({ autoAfterSave })} />
        </div>
      </div>
      <div style={{ display: "flex", justifyContent: "flex-end", paddingTop: 6 }}>
        <button type="button" className="btn-ghost" onClick={() => void send({ type: "reset_cooldown_settings" })}>Reset to defaults</button>
      </div>
    </section>
  );
}
