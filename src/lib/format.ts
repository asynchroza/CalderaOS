// Display only. Everything stored or sent to Rust is °C.
import type { Channel } from "../ipc/bindings/Channel";
import type { EventType } from "../ipc/bindings/EventType";
import type { PhaseName } from "../ipc/bindings/PhaseName";
import type { TempUnit } from "../ipc/bindings/TempUnit";

export const toUnit = (c: number, unit: TempUnit) => (unit === "F" ? (c * 9) / 5 + 32 : c);
export const fromUnit = (v: number, unit: TempUnit) => (unit === "F" ? ((v - 32) * 5) / 9 : v);
/** A rate or a difference: no offset. */
export const rateToUnit = (v: number, unit: TempUnit) => (unit === "F" ? (v * 9) / 5 : v);
export const rateFromUnit = (v: number, unit: TempUnit) => (unit === "F" ? (v * 5) / 9 : v);

export const temp = (c: number | null | undefined, unit: TempUnit, digits = 1) =>
  c == null ? "—" : `${toUnit(c, unit).toFixed(digits)}°`;

export function clock(seconds: number) {
  const s = Math.max(0, Math.round(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** `m:ss` for the roast timer and the phases: whole seconds, rounded down, so they always agree. */
export function elapsed(seconds: number) {
  const s = Math.max(0, Math.floor(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

export const PHASE_NAMES: Record<PhaseName, string> = { drying: "Drying", maillard: "Maillard", development: "Development" };
/** What colours the roast's current phase. Maillard uses `--warm`, which reads better than `--p2` on light. */
export const PHASE_COLORS: Record<PhaseName, string> = { drying: "var(--p1)", maillard: "var(--warm)", development: "var(--p3)" };

/** A phase's share of the roast: whole percent for Drying and Maillard, one decimal for Development. */
export const sharePct = (share: number | null | undefined, decimals = 0) => (share == null ? "—" : `${share.toFixed(decimals)}%`);

/** `1:12 · 13.0%`, or a dash for a phase that has not started. */
export const phaseText = (seconds: number | null | undefined, share: number | null | undefined, decimals = 0) =>
  seconds == null ? "—" : `${elapsed(seconds)} · ${sharePct(share, decimals)}`;

export const CHANNELS: Record<Channel, string> = { heat: "Heat", air: "Air", drum: "Drum", target: "Target", cooling: "Cooling tray fan" };

export const EVENTS: Record<EventType, string> = {
  charge: "Charge",
  tp: "Turning point",
  dry_end: "Dry end",
  fc_start: "First crack",
  sc_start: "Second crack",
  drop: "Drop",
};

export const controlUnit = (c: Channel) => (c === "target" ? "°" : "%");
export const controlNumber = (c: Channel, v: number, unit: TempUnit) => Math.round(c === "target" ? toUnit(v, unit) : v);
/** On or off, rather than a level. */
export const isSwitch = (c: Channel) => c === "cooling";
export const controlText = (c: Channel, v: number, unit: TempUnit) =>
  isSwitch(c) ? (v > 0 ? "on" : "off") : `${controlNumber(c, v, unit)}${controlUnit(c)}`;

export const batchNumber = (n: number) => `#${String(n).padStart(3, "0")}`;

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

// Read straight from the stored text so a roast keeps the local time it happened at.
export function shortDate(iso: string) {
  const [, month, day] = iso.slice(0, 10).split("-").map(Number);
  return `${day} ${MONTHS[month - 1] ?? ""}`;
}
export const longDate = (iso: string) => `${shortDate(iso)} ${iso.slice(0, 4)}`;
export const timeOfDay = (iso: string) => iso.slice(11, 16);

export const loss = (green: number, roasted: number | null) =>
  roasted && green > 0 ? `${(((green - roasted) / green) * 100).toFixed(1)}%` : "—";
export const percent = (ratio: number | null) => (ratio == null ? "—" : `${(ratio * 100).toFixed(1)}%`);

/** The part of the roast we are in, from what has been marked. */
export function roastStage(events: readonly { type: string }[]): "Drying" | "Maillard" | "Development" {
  const has = (kind: string) => events.some((e) => e.type === kind);
  return has("fc_start") ? "Development" : has("dry_end") ? "Maillard" : "Drying";
}
