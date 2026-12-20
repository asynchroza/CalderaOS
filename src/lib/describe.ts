import type { Rule } from "../ipc/bindings/Rule";
import type { TempUnit } from "../ipc/bindings/TempUnit";
import { CHANNELS, EVENTS, clock, controlText, rateToUnit, toUnit } from "./format";

/** A rule as two short sentences: when it runs and what it does. */
export function describeRule(rule: Rule, unit: TempUnit) {
  const t = rule.trigger;
  const sign = (op: string) => (op === ">=" ? "≥" : "≤");
  let when: string;
  switch (t.type) {
    case "event":
      when = `At ${EVENTS[t.event]}`;
      break;
    case "temp":
      when = `${t.probe === "bt" ? "Bean" : "Air"} ${sign(t.op)} ${Math.round(toUnit(t.value, unit))}°`;
      break;
    case "time":
      when = `${clock(t.seconds)} after ${EVENTS[t.after]}`;
      break;
    case "ror":
      when = `RoR ${sign(t.op)} ${rateToUnit(t.value, unit).toFixed(1)}°/min`;
      break;
  }
  const then = rule.actions
    .map((a) => (a.type === "set" ? `${CHANNELS[a.channel]} ${controlText(a.channel, a.value, unit)}` : `Alert: ${a.message}`))
    .join(" · ");
  return { when, then };
}
