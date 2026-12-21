// Editing a profile document: templates, limits and names. The curve, the lanes and everything
// that runs a roast are worked out in Rust (crates/caldera-core/src/profile.rs).
import type { Channel } from "../ipc/bindings/Channel";
import type { EventType } from "../ipc/bindings/EventType";
import type { Point } from "../ipc/bindings/Point";
import type { Profile } from "../ipc/bindings/Profile";
import type { Step } from "../ipc/bindings/Step";
import { EVENTS } from "./format";

export const MIN_GAP_S = 15;
export const MAX_DROP_S = 900;
export const MIN_BT = 60;
export const MAX_BT = 260;

export const PLANNED = ["heat", "air", "drum"] as const;
export type Planned = (typeof PLANNED)[number];
export const isPlanned = (c: Channel): c is Planned => (PLANNED as readonly Channel[]).includes(c);

/** The stages a step can wait for. */
export const STAGES: EventType[] = ["charge", "tp", "dry_end", "fc_start", "drop"];

const curve = (...at: [number, number][]): Point[] =>
  at.map(([t, bt], i) => ({ role: (["charge", "tp", "dry_end", "fc_start", "drop"] as const)[i], t, bt }));

export const TEMPLATES = {
  blank: { name: "Blank", points: curve([0, 200], [70, 90], [300, 150], [540, 196], [660, 210]) },
  light: { name: "Light filter", points: curve([0, 200], [70, 92], [270, 150], [480, 196], [585, 208]) },
  omni: { name: "Omni", points: curve([0, 205], [75, 95], [285, 152], [510, 197], [630, 212]) },
  espresso: { name: "Espresso", points: curve([0, 200], [80, 96], [300, 150], [540, 195], [690, 218]) },
} as const;
export type Template = keyof typeof TEMPLATES;

const time = (t: number, value: number | "auto", transition: Step["transition"] = "hold"): Step => ({ at: { type: "time", t }, value, transition });
const stage = (event: EventType, value: number, transition: Step["transition"] = "hold"): Step => ({ at: { type: "stage", event }, value, transition });

export function newProfile(machineId: string | null): Profile {
  return {
    format: "calderaos.profile",
    version: 1,
    id: "",
    revision: 1,
    name: "New profile",
    machineId,
    createdAt: "",
    createdFrom: { type: "template", id: "light" },
    curve: { interpolation: "monotone-cubic", points: TEMPLATES.light.points.map((p) => ({ ...p })) },
    plan: {
      // Heat comes down through the roast, as it would by hand. Waiting on stages rather than times
      // lets the one plan suit every template. Auto is left for the user to choose.
      heat: [time(0, 90, "ramp"), stage("dry_end", 75, "ramp"), stage("fc_start", 55, "ramp"), stage("drop", 40)],
      air: [time(0, 30), stage("dry_end", 40, "ramp"), stage("fc_start", 60), time(540, 75)],
      drum: [time(0, 70, "ramp"), stage("dry_end", 55), time(400, 55, "ramp"), stage("fc_start", 45)],
    },
    follow: { toleranceC: 3, maxHeat: 100 },
    charge: { autoDetect: { enabled: true, dropC: 10, withinS: 5 } },
    temporary: false,
  };
}

export function pointName(points: Point[], i: number) {
  const { role } = points[i];
  if (role !== "custom") return EVENTS[role];
  return `Point ${points.slice(0, i + 1).filter((p) => p.role === "custom").length}`;
}

const clamp = (v: number, min: number, max: number) => Math.max(min, Math.min(max, v));

/** Moves a point as far as the limits allow: in time order, 15 s apart, 60–260°. */
export function movePoint(points: Point[], i: number, t: number, bt: number): Point[] {
  const p = points[i];
  const earliest = i > 0 ? points[i - 1].t + MIN_GAP_S : 0;
  const latest = i === 0 ? 0 : i < points.length - 1 ? points[i + 1].t - MIN_GAP_S : MAX_DROP_S;
  const moved = { ...p, t: clamp(t, earliest, latest), bt: clamp(bt, MIN_BT, MAX_BT) };
  return points.map((q, j) => (j === i ? moved : q));
}

/** Adds a custom point, unless it would be too close to another. Returns where it went. */
export function insertPoint(points: Point[], t: number, bt: number): { points: Point[]; index: number } | null {
  const index = points.findIndex((p) => p.t > t);
  if (index < 1 || t - points[index - 1].t < MIN_GAP_S || points[index].t - t < MIN_GAP_S) return null;
  const added: Point = { role: "custom", t, bt: clamp(bt, MIN_BT, MAX_BT) };
  return { points: [...points.slice(0, index), added, ...points.slice(index)], index };
}

/** When a step is planned to happen. */
export const stepTime = (step: Step, points: Point[]) => {
  if (step.at.type === "time") return step.at.t;
  const event = step.at.event;
  return points.find((p) => p.role === event)?.t ?? 0;
};

/** Steps in the order they happen; those at the same moment keep their list order. */
export const ordered = (steps: Step[], points: Point[]) =>
  steps.map((step, index) => ({ step, index, t: stepTime(step, points) })).sort((a, b) => a.t - b.t || a.index - b.index);

/** A new step shortly after the last one, leaving the control where it was. */
export function nextStep(steps: Step[], points: Point[]): Step {
  const list = ordered(steps, points);
  const end = points[points.length - 1].t;
  const after = Math.max(...list.map((s) => s.t));
  const last = list.map((s) => s.step.value).filter((v): v is number => v !== "auto").pop();
  return time(clamp(after + 30, 0, Math.max(0, end - MIN_GAP_S)), last ?? 50);
}
