// Reading a past roast at one moment. Display only: nothing here changes a roast.
import type { Event } from "../ipc/bindings/Event";
import type { EventType } from "../ipc/bindings/EventType";
import type { Phases } from "../ipc/bindings/Phases";
import { EVENTS, clock, elapsed, roastStage, sharePct } from "./format";

/** The cursor jumps to an event this close. */
export const SNAP_S = 6;
const SHORTEST_AXIS_S = 600;

/** Where the cursor was put: on an event, or at a time. `exact` times never snap. */
export type Aim = { ev: EventType } | { t: number; exact?: boolean };

export interface Cursor {
  t: number;
  event?: Event;
}

export function resolve(aim: Aim | null, events: Event[]): Cursor | null {
  if (!aim) return null;
  if ("ev" in aim) {
    const event = events.find((e) => e.type === aim.ev);
    return event ? { t: event.t, event } : null;
  }
  let event: Event | undefined;
  if (!aim.exact) {
    for (const e of events) {
      const away = Math.abs(e.t - aim.t);
      if (away <= SNAP_S && (!event || away < Math.abs(event.t - aim.t))) event = e;
    }
  }
  return event ? { t: event.t, event } : { t: aim.t };
}

/** The point nearest `t`, or nothing if there is none within `within` seconds. */
export function nearest<T extends { t: number }>(points: T[], t: number, within: number): T | undefined {
  let best: T | undefined;
  for (const p of points) if (!best || Math.abs(p.t - t) < Math.abs(best.t - t)) best = p;
  return best && Math.abs(best.t - t) <= within ? best : undefined;
}

/** The end of the time axis: the next whole minute after the roast, and at least 10:00. */
export const axisEnd = (end: number) => Math.max(SHORTEST_AXIS_S, Math.ceil(end / 60) * 60);

/** What the moment is called, and how far into the roast it is. */
export function describe(cursor: Cursor, events: Event[], phases: Phases): { title: string; context: string } {
  const { t, event } = cursor;
  const past = events.filter((e) => e.t <= t);
  const stage = roastStage(past);
  const start = past.find((e) => e.type === (stage === "Development" ? "fc_start" : "dry_end"))?.t ?? 0;
  const into = `${clock(t - start)} into ${stage === "Maillard" ? stage : stage.toLowerCase()}`;
  const dtr = stage === "Development" && t > 0 ? ` · DTR ${Math.round((100 * (t - start)) / t)}%` : "";
  if (!event) return { title: stage, context: into + dtr };

  const how = event.estimated ? " · estimated" : event.auto ? " · auto" : "";
  const title = EVENTS[event.type] + how;
  if (event.type === "charge") return { title, context: "Roast starts" };
  if (event.type === "drop") {
    const developed = phases.development == null ? "" : ` · development ${elapsed(phases.development)} · DTR ${sharePct(phases.developmentShare, 1)}`;
    return { title, context: `Total ${elapsed(phases.total)}${developed}` };
  }
  return { title, context: into + dtr };
}
