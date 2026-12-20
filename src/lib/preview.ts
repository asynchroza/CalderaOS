// The small roast preview in History: roast data in, drawing instructions out. Pure, so it can be
// tested and cached. The component only turns these into SVG elements. See the History preview spec.
//
// Colours are CSS variables, so one drawing works in both themes. Temperatures come in as °C and
// are drawn in the unit shown; the shape of the RoR line does not depend on the unit.
import type { Phases } from "../ipc/bindings/Phases";
import type { Roast } from "../ipc/bindings/Roast";
import type { TempUnit } from "../ipc/bindings/TempUnit";
import { clock, rateToUnit, toUnit } from "./format";
import { phaseSpans } from "./phases";

export const WIDTH = 420;
export const HEIGHT = 196;
/** The plot box. */
export const LEFT = 8;
export const RIGHT = 412;
export const TOP = 4;
export const BOTTOM = 172;
const BASELINE = 190;

const ROR_WINDOW = 30;
const ROR_SMOOTH = 30;
/** A guide-line label this close to the curve (in px) would be crossed by it. */
const CLEAR_PX = 12;
const LABEL_SPAN_PX = 30;

export interface Reading {
  t: number;
  bt: number;
}
export interface Mark {
  t: number;
  bt: number | null;
}
export interface PreviewRoast {
  /** Seconds since charge, bean °C, as saved. */
  readings: Reading[];
  tp?: Mark;
  firstCrack?: Mark;
  drop?: Mark;
  charge?: Mark;
  phases: Phases;
}

export type Anchor = "start" | "middle" | "end";
export type Item =
  | { kind: "rect"; x: number; y: number; width: number; height: number; fill: string; opacity?: number }
  | { kind: "line"; x1: number; x2: number; y1: number; y2: number; stroke: string }
  | { kind: "path"; id: "bt" | "ror"; d: string; stroke: string; width: number; opacity?: number }
  | { kind: "circle"; cx: number; cy: number; r: number; stroke: string }
  | { kind: "text"; role: "guide" | "marker" | "ror" | "bottom"; x: number; y: number; text: string; size: number; weight?: number; fill: string; anchor: Anchor };

export interface Preview {
  items: Item[];
  /** What a screen reader says about the button. */
  label: string;
  /** The bean curve as drawn, for checking labels against it. */
  curve: [number, number][];
  /** The RoR end value, in °C per minute. */
  rorEnd: number | null;
}

const round1 = (v: number) => Math.round(v * 10) / 10;
const deg = (v: number) => `${Math.round(v)}°`;

/** Bean temperature at `t`, by linear interpolation between the readings. */
function sampler(rs: Reading[]) {
  return (t: number) => {
    if (t <= rs[0].t) return rs[0].bt;
    let lo = 0;
    let hi = rs.length - 1;
    if (t >= rs[hi].t) return rs[hi].bt;
    while (hi - lo > 1) {
      const m = (lo + hi) >> 1;
      if (rs[m].t <= t) lo = m;
      else hi = m;
    }
    const a = rs[lo];
    const b = rs[hi];
    return a.bt + ((b.bt - a.bt) * (t - a.t)) / (b.t - a.t);
  };
}

/** The RoR the preview draws: a 30 s delta, then a 30 s centred average, from TP + 30 s. °C per minute. */
export function smoothRor(BT: (t: number) => number, tp: number, end: number): [number, number][] {
  const start = tp + ROR_WINDOW;
  const pts: [number, number][] = [];
  for (let t = start; t <= end; t += 2) {
    let sum = 0;
    let n = 0;
    for (let u = Math.max(start, t - ROR_SMOOTH / 2); u <= Math.min(end, t + ROR_SMOOTH / 2); u += 2) {
      sum += ((BT(u) - BT(u - ROR_WINDOW)) * 60) / ROR_WINDOW;
      n++;
    }
    pts.push([t, sum / n]);
  }
  return pts;
}

/** The bean scale: from (lowest − 10) rounded down to 10, to (highest + 6) rounded up to 10. */
export function beanScale(rs: Reading[]): { lo: number; hi: number } {
  let min = Infinity;
  let max = -Infinity;
  for (const r of rs) {
    if (r.bt < min) min = r.bt;
    if (r.bt > max) max = r.bt;
  }
  return { lo: Math.floor((min - 10) / 10) * 10, hi: Math.ceil((max + 6) / 10) * 10 };
}

/** The RoR scale: 0 to the larger of 25 and the peak rounded up to 5. */
export const rorScale = (peak: number) => Math.max(25, Math.ceil(peak / 5) * 5);

/** A rough box for a text item, enough to test that labels keep clear of each other. */
export function textBox(item: Extract<Item, { kind: "text" }>) {
  const width = item.text.length * item.size * 0.58;
  const x = item.anchor === "start" ? item.x : item.anchor === "middle" ? item.x - width / 2 : item.x - width;
  return { x, y: item.y - item.size * 0.8, width, height: item.size };
}

/** Builds the preview, or `null` for a roast with nothing to draw. */
export function buildPreview(roast: PreviewRoast, unit: TempUnit): Preview | null {
  const end0 = roast.drop?.t ?? roast.readings[roast.readings.length - 1]?.t ?? 0;
  const rsC = roast.readings.filter((r) => r.t >= 0 && r.t <= end0);
  if (rsC.length < 2 || end0 <= 0) return null;
  const end = end0;
  const rs = rsC.map((r) => ({ t: r.t, bt: toUnit(r.bt, unit) }));
  const BT = sampler(rs);
  const BTc = sampler(rsC);
  // Drawing only: a 5 s centred average hides probe noise at this size.
  const BTs = (t: number) => {
    let a = 0;
    let n = 0;
    for (let u = Math.max(0, t - 2.5); u <= Math.min(end, t + 2.5); u += 0.5) {
      a += BT(u);
      n++;
    }
    return a / n;
  };

  const { lo, hi } = beanScale(rs);
  const X = (t: number) => LEFT + (t / end) * (RIGHT - LEFT);
  const Y = (v: number) => BOTTOM - ((v - lo) / (hi - lo)) * (BOTTOM - TOP - 4);
  const items: Item[] = [];
  const text = (role: "guide" | "marker" | "ror" | "bottom", x: number, y: number, body: string, size: number, fill: string, anchor: Anchor, weight?: number) =>
    items.push({ kind: "text", role, x: round1(x), y: round1(y), text: body, size, weight, fill, anchor });

  // 1. Phase bands: a tint, and a 3 px line along its top.
  const spans = phaseSpans(roast.phases);
  for (const [span, color, opacity] of [
    [spans.drying, "--p1", 0.1],
    [spans.maillard, "--p2", 0.1],
    [spans.development, "--p3", 0.13],
  ] as const) {
    if (!span) continue;
    const x = X(span.from);
    const width = X(span.to) - x;
    if (width <= 0) continue;
    items.push({ kind: "rect", x: round1(x), y: TOP, width: round1(width), height: BOTTOM - TOP, fill: `var(${color})`, opacity });
    items.push({ kind: "rect", x: round1(x), y: TOP, width: round1(width), height: 3, fill: `var(${color})` });
  }

  // 2. Guide lines every 50° inside the scale. Their labels are placed after the RoR line.
  const guides: [number, number][] = [];
  for (let g = Math.ceil(lo / 50) * 50; g < hi; g += 50) {
    const gy = Y(g);
    if (gy < TOP + 14 || gy > BOTTOM - 4) continue;
    items.push({ kind: "line", x1: 0, x2: WIDTH, y1: round1(gy), y2: round1(gy), stroke: "var(--grid)" });
    guides.push([g, gy]);
  }
  const clear = (t0: number, t1: number, y: number) => {
    for (let k = 0; k <= 8; k++) {
      const tt = t0 + ((t1 - t0) * k) / 8;
      if (Math.abs(Y(BT(tt)) - (y - 6)) < CLEAR_PX) return false;
    }
    return true;
  };
  const labelWidth = (LABEL_SPAN_PX / (RIGHT - LEFT)) * end;

  // 3. RoR, on its own scale in the lower part of the plot.
  let rorLabelY: number | null = null;
  let rorEnd: number | null = null;
  if (roast.tp && roast.tp.t < end) {
    const pts = smoothRor(BTc, roast.tp.t, end);
    if (pts.length > 1) {
      const rmax = rorScale(Math.max(...pts.map((p) => p[1])));
      const RY = (r: number) => BOTTOM - (Math.max(0, r) / rmax) * (BOTTOM - TOP) * 0.55;
      const d = pts.map((p, i) => `${i ? "L" : "M"}${round1(X(p[0]))} ${round1(RY(p[1]))}`).join(" ");
      items.push({ kind: "path", id: "ror", d, stroke: "var(--ror)", width: 1.6, opacity: 0.85 });
      const last = pts[pts.length - 1];
      rorEnd = last[1];
      rorLabelY = RY(last[1]) - 6;
      text("ror", RIGHT - 2, rorLabelY, `RoR ${rateToUnit(last[1], unit).toFixed(1)}`, 10, "var(--ror)", "end", 600);
    }
  }

  for (const [g, y] of guides) {
    const rorClash = rorLabelY != null && Math.abs(rorLabelY - (y - 3)) < 12;
    const side = clear(0, labelWidth, y) ? "left" : clear(end - labelWidth, end, y) && !rorClash ? "right" : null;
    if (side) text("guide", side === "left" ? LEFT + 2 : RIGHT, y - 3, `${g}°`, 10, "var(--mu)", side === "left" ? "start" : "end");
  }

  // 4. The bean curve, one point per ~2 px. The first 20 s are raw, so the charge drop stays sharp.
  const step = Math.max(1, end / 200);
  const curve: [number, number][] = [];
  for (let s = 0; s <= end; s += step) curve.push([round1(X(s)), round1(Y(s < 20 ? BT(s) : BTs(s)))]);
  curve.push([round1(X(end)), round1(Y(BTs(end)))]);
  items.push({ kind: "path", id: "bt", d: `M${curve.map((p) => p.join(" ")).join(" L")}`, stroke: "var(--bt)", width: 2.6 });

  // 5. Markers. Their temperatures are the recorded ones; Drop has no label here.
  const place = {
    aboveRight: (x: number, y: number): [number, number, Anchor] => [x + 7, y - 7, "start"],
    below: (x: number, y: number): [number, number, Anchor] => (x < 40 ? [x + 7, y + 14, "start"] : [x, y + 16, "middle"]),
    left: (x: number, y: number): [number, number, Anchor] => [x - 8, y - 7, "end"],
  };
  const mark = (t: number, v: number, label: string, color: string, where: keyof typeof place | null) => {
    const x = X(t);
    const y = Y(v);
    items.push({ kind: "circle", cx: round1(x), cy: round1(y), r: 3.6, stroke: color });
    if (label && where) {
      const [px, py, anchor] = place[where](x, y);
      text("marker", px, py, label, 10.5, color, anchor, 600);
    }
  };
  const chargeBt = toUnit(roast.charge?.bt ?? BTc(0), unit);
  mark(0, chargeBt, `Charge ${deg(chargeBt)}`, "var(--tx)", "aboveRight");
  const tpBt = roast.tp && toUnit(roast.tp.bt ?? BTc(roast.tp.t), unit);
  if (roast.tp && roast.tp.t <= end && tpBt != null) mark(roast.tp.t, tpBt, `TP ${clock(roast.tp.t)} · ${deg(tpBt)}`, "var(--mu)", "below");
  const fcT = roast.phases.development == null ? null : roast.phases.total - roast.phases.development;
  const fcBt = roast.firstCrack && fcT != null ? toUnit(roast.firstCrack.bt ?? BTc(fcT), unit) : null;
  if (fcT != null && fcBt != null) mark(fcT, fcBt, `FC ${clock(fcT)} · ${deg(fcBt)}`, "var(--p3)", "left");
  const dropBt = roast.drop && toUnit(roast.drop.bt ?? BTc(end), unit);
  if (roast.drop && dropBt != null) mark(end, dropBt, "", "var(--tx)", null);

  // 6. The bottom row.
  text("bottom", LEFT, BASELINE, "0:00", 10, "var(--mu)", "start");
  text("bottom", WIDTH / 2, BASELINE, "Open full graph ↗", 10, "var(--mu)", "middle", 600);
  text("bottom", RIGHT, BASELINE, dropBt != null ? `Drop ${clock(end)} · ${deg(dropBt)}` : clock(end), 10, "var(--tx)", "end", 600);

  const label =
    `Roast graph: charge ${deg(chargeBt)}` +
    (roast.tp ? `, turning point ${clock(roast.tp.t)}` : "") +
    (fcT != null ? `, first crack ${clock(fcT)}` : "") +
    `, ${dropBt != null ? `drop ${clock(end)} at ${deg(dropBt)}` : `ended ${clock(end)}`}. Opens the full graph.`;
  return { items, label, curve, rorEnd };
}

/** The saved roast, as the preview wants it. Marks without a recorded temperature take the curve's. */
export function previewRoast(roast: Roast, phases: Phases): PreviewRoast {
  const mark = (type: string): Mark | undefined => {
    const e = roast.events.find((x) => x.type === type);
    return e && { t: e.t, bt: e.bt ?? null };
  };
  return {
    readings: roast.samples.map((s) => ({ t: s.t, bt: s.bt })),
    charge: mark("charge"),
    tp: mark("tp"),
    firstCrack: mark("fc_start"),
    drop: mark("drop"),
    phases,
  };
}
