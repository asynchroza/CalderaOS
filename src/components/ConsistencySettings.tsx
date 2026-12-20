// What keeps one batch like the next.
import type { Consistency } from "../ipc/bindings/Consistency";
import type { TempUnit } from "../ipc/bindings/TempUnit";
import { rateToUnit } from "../lib/format";
import { ControlRow, Segmented } from "./ui";

export function ConsistencySettings({ settings, unit, onChange }: { settings: Consistency; unit: TempUnit; onChange: (s: Consistency) => void }) {
  const row = (key: keyof Consistency, label: string, step: number, min: number, max: number, degrees: boolean) => (
    <ControlRow
      nested
      label={label}
      value={degrees ? Math.round(rateToUnit(settings[key], unit) * 10) / 10 : settings[key]}
      unit={degrees ? "°" : "s"}
      onStep={(d) => onChange({ ...settings, [key]: Math.max(min, Math.min(max, settings[key] + d * step)) })}
    />
  );
  return (
    <section>
      <h2 className="h3">Batch to batch</h2>
      <div className="card rows">
        <div><span className="text t2">The drum keeps heat from the roast before. These help each batch start and run alike.</span></div>
        <div>
          <span className="text"><span className="t1">Ready to charge: air within</span><span className="t2">Of the air temperature your profile's reference roast was charged at</span></span>
          {row("readyBandC", "Air within ±", 0.5, 0.5, 10, true)}
        </div>
        <div>
          <span className="text"><span className="t1">Air holds still for</span><span className="t2">Before the roaster counts as ready</span></span>
          <Segmented label="Air holds still for" value={settings.readyHoldS} options={[[30, "30 s"], [60, "60 s"], [90, "90 s"], [120, "2 min"]]} onChange={(readyHoldS) => onChange({ ...settings, readyHoldS })} />
        </div>
        <div>
          <span className="text"><span className="t1">Preheat lower after the first batch</span><span className="t2">Taken off the preheat temperature from the second batch of a session. 0 is off.</span></span>
          {row("nextBatchOffsetC", "Lower by", 1, 0, 20, true)}
        </div>
        <div>
          <span className="text"><span className="t1">Warn when ahead or behind by</span><span className="t2">While following a profile</span></span>
          {row("driftS", "Time", 1, 3, 60, false)}
        </div>
        <div>
          <span className="text"><span className="t1">Warn when hotter or colder by</span><span className="t2">Turning point, and air temperature at each checkpoint</span></span>
          {row("driftC", "Temperature", 1, 1, 30, true)}
        </div>
      </div>
    </section>
  );
}
