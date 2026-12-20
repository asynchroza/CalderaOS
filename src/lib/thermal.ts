// Words for the machine's heat: what a charge is waiting for, and how a roast has drifted.
import type { Drift } from "../ipc/bindings/Drift";
import type { Readiness } from "../ipc/bindings/Readiness";
import type { TempUnit } from "../ipc/bindings/TempUnit";
import { rateToUnit, temp } from "./format";

const degrees = (c: number, unit: TempUnit) => `${Math.abs(rateToUnit(c, unit)).toFixed(1)}°`;

export function waitingText(r: Readiness, airTarget: number | null, unit: TempUnit): string {
  switch (r.state) {
    case "heating":
      return "Bean temperature is still settling";
    case "soaking":
      return "Air temperature is still moving, so the drum hasn't settled";
    case "air_off": {
      const where = airTarget == null ? "" : ` ${temp(airTarget, unit)}`;
      return `Air is ${degrees(r.by_c, unit)} ${r.by_c > 0 ? "above" : "below"} the reference roast's${where}`;
    }
    case "ready":
      return "Bean and air temperatures are steady";
  }
}

export function driftText(d: Drift, unit: TempUnit): string {
  const where = d.checkpointC == null ? "Turning point" : temp(d.checkpointC, unit, 0);
  const seconds = Math.round(Math.abs(d.lateS));
  if (!d.reached) return `${where} not reached yet · ${seconds} s behind the reference`;
  const parts = [seconds ? `${seconds} s ${d.lateS > 0 ? "behind" : "ahead"}` : "on time"];
  if (d.btC != null) parts.push(`bean ${degrees(d.btC, unit)} ${d.btC > 0 ? "higher" : "lower"}`);
  if (d.etC != null) parts.push(`air ${degrees(d.etC, unit)} ${d.etC > 0 ? "hotter" : "colder"}`);
  return `${where}: ${parts.join(" · ")}`;
}

export function ordinal(n: number) {
  const tail = n % 100 >= 11 && n % 100 <= 13 ? "th" : (["th", "st", "nd", "rd"][n % 10] ?? "th");
  return `${n}${tail}`;
}
