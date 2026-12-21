// What differs between two versions of a profile, as text. Which versions exist is decided in Rust.
import type { Point } from "../ipc/bindings/Point";
import type { ProfileVersion } from "../ipc/bindings/ProfileVersion";
import type { Step } from "../ipc/bindings/Step";
import type { TempUnit } from "../ipc/bindings/TempUnit";
import { describeRule } from "./describe";
import { CHANNELS, EVENTS, clock, rateToUnit, temp } from "./format";
import { PLANNED, pointName } from "./profile";

/** `before` is null for something added, `after` for something removed. */
export interface Change { label: string; before: string | null; after: string | null }
export interface Section { title: string; changes: Change[] }

/** One thing a version holds. Items with the same key are the same thing in another version. */
interface Item {
  key: string;
  label: string;
  value: string;
  /** Said along with the value when the thing moved. */
  when?: string;
  /** Lets a point or step moved a little be matched with where it was. */
  t?: number;
}

const MOVED_S = 30;

/** Keys repeated within one list are told apart by their order. */
function numbered(items: Item[]) {
  const seen: Record<string, number> = {};
  return items.map((i) => ({ ...i, key: `${i.key}#${(seen[i.key] = (seen[i.key] ?? 0) + 1)}` }));
}

function changes(before: Item[], after: Item[]): Change[] {
  const old = numbered(before);
  const next = numbered(after);
  const pairs = new Map<Item, Item>();
  const taken = new Set<Item>();
  const pair = (a: Item, b: Item) => {
    pairs.set(a, b);
    taken.add(b);
  };
  for (const a of old) {
    const same = next.find((b) => b.key === a.key);
    if (same) pair(a, same);
  }
  for (const a of old) {
    if (pairs.has(a) || a.t === undefined) continue;
    const near = next
      .filter((b) => !taken.has(b) && b.t !== undefined && Math.abs(b.t - a.t!) <= MOVED_S)
      .sort((x, y) => Math.abs(x.t! - a.t!) - Math.abs(y.t! - a.t!))[0];
    if (near) pair(a, near);
  }

  const full = (i: Item) => (i.when ? `${i.when} · ${i.value}` : i.value);
  const out: Change[] = [];
  for (const a of old) {
    const b = pairs.get(a);
    if (!b) out.push({ label: a.label, before: full(a), after: null });
    else if (a.when !== b.when) out.push({ label: a.label, before: full(a), after: full(b) });
    else if (a.value !== b.value) out.push({ label: a.when ? `${a.label}, ${a.when}` : a.label, before: a.value, after: b.value });
  }
  for (const b of next) if (!taken.has(b)) out.push({ label: b.label, before: null, after: full(b) });
  return out;
}

function curve(points: Point[], unit: TempUnit): Item[] {
  return points.map((p, i) => {
    const custom = p.role === "custom";
    return {
      key: custom ? `custom@${p.t}` : p.role,
      label: custom ? "Extra point" : pointName(points, i),
      when: clock(p.t),
      value: temp(p.bt, unit, 0),
      t: custom ? p.t : undefined,
    };
  });
}

function steps(list: Step[]): Item[] {
  return list.map((s) => {
    const at = s.at;
    return {
      key: at.type === "time" ? `t${at.t}` : at.event,
      label: "Step",
      when: at.type === "time" ? clock(at.t) : `at ${EVENTS[at.event]}`,
      value: s.value === "auto" ? "Auto" : `${s.value}% ${s.transition}`,
      t: at.type === "time" ? at.t : undefined,
    };
  });
}

function rules(version: ProfileVersion, unit: TempUnit): Item[] {
  return version.rules.map((r) => {
    const d = describeRule(r, unit);
    const repeat = r.repeat === "while" ? ` · repeats${r.hysteresis === undefined ? "" : ` (re-arms by ${r.hysteresis})`}` : "";
    return { key: r.id, label: r.name, value: `${d.when} → ${d.then}${repeat}${r.enabled ? "" : " · off"}` };
  });
}

/** `batch` names a reference roast. */
function settings({ profile: p }: ProfileVersion, unit: TempUnit, roast: (id: string) => string, machine: (id: string) => string): Item[] {
  const item = (label: string, value: string): Item => ({ key: label, label, value });
  const auto = p.charge.autoDetect;
  return [
    item("Stay within", `± ${+rateToUnit(p.follow.toleranceC, unit).toFixed(1)}°`),
    item("Most heat", `${p.follow.maxHeat}%`),
    item("Start when beans go in", auto.enabled ? `On: ${Math.round(rateToUnit(auto.dropC, unit))}° fall within ${auto.withinS} s` : "Off"),
    item("Reference roast", p.referenceRoastId ? roast(p.referenceRoastId) : "None"),
    item("Roaster", p.machineId ? machine(p.machineId) : "Any"),
  ];
}

/** Only what differs, grouped. */
export function compareVersions(
  before: ProfileVersion,
  after: ProfileVersion,
  unit: TempUnit,
  roast: (id: string) => string,
  machine: (id: string) => string,
): Section[] {
  const sections: Section[] = [
    { title: "Curve points", changes: changes(curve(before.profile.curve?.points ?? [], unit), curve(after.profile.curve?.points ?? [], unit)) },
    ...PLANNED.map((c) => ({ title: CHANNELS[c], changes: changes(steps(before.profile.plan?.[c] ?? []), steps(after.profile.plan?.[c] ?? [])) })),
    { title: "Automations", changes: changes(rules(before, unit), rules(after, unit)) },
    { title: "Settings", changes: changes(settings(before, unit, roast, machine), settings(after, unit, roast, machine)) },
  ];
  return sections.filter((s) => s.changes.length > 0);
}
