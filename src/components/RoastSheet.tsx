// A past roast on one sheet: the curves, with Heat, Air and Drum underneath on the same time axis,
// and a cursor that reads any moment. The curves are drawn once; only the cursor layer follows
// the pointer.
import { memo, type Ref, type SVGProps } from "react";
import type { Event } from "../ipc/bindings/Event";
import type { Phases } from "../ipc/bindings/Phases";
import type { RorPoint } from "../ipc/bindings/RorPoint";
import type { Sample } from "../ipc/bindings/Sample";
import type { TempUnit } from "../ipc/bindings/TempUnit";
import { clock, fromUnit } from "../lib/format";
import { axisEnd, nearest, type Cursor } from "../lib/graph";
import { GAP_S, ROR_MAX, TEMP_MAX, TEMP_MIN, linePath, rorTicks, tempTicks } from "./RoastChart";

export const SHEET_WIDTH = 1000;
export const SHEET_HEIGHT = 580;
/** Shorter than this the curves are too flat to read, so the sheet shrinks as a whole. */
export const SHEET_MIN_HEIGHT = 480;
const LEFT = 40;
const PLOT_WIDTH = 945;
const PLOT_TOP = 40;
/** A time label this close to the cursor's pill is left out. */
const PILL_CLEAR = 44;

export const LANES = [
  { key: "heat", name: "Heat", color: "var(--heat)", top: 392 },
  { key: "air", name: "Air", color: "var(--air)", top: 440 },
  { key: "drum", name: "Drum", color: "var(--drum)", top: 488 },
] as const;

export interface SheetShow {
  bt: boolean;
  et: boolean;
  ror: boolean;
  lanes: boolean;
}

export const EVERYTHING: SheetShow = { bt: true, et: true, ror: true, lanes: true };

export const endOf = (samples: Sample[], events: Event[]) => events.find((e) => e.type === "drop")?.t ?? samples[samples.length - 1]?.t ?? 0;
export const timeToX = (t: number, tMax: number) => LEFT + t * (PLOT_WIDTH / tMax);
export const xToTime = (x: number, tMax: number) => ((x - LEFT) * tMax) / PLOT_WIDTH;

/** Where things sit on a sheet this tall. Only the plot stretches: what is under it moves along. */
function layout(height: number) {
  const extra = height - SHEET_HEIGHT;
  const bottom = 380 + extra;
  return {
    extra,
    bottom,
    Y: (v: number) => bottom - (v - TEMP_MIN) * ((bottom - PLOT_TOP) / (TEMP_MAX - TEMP_MIN)),
    YR: (r: number) => bottom - Math.max(0, Math.min(ROR_MAX, r)) * ((bottom - PLOT_TOP) / ROR_MAX),
  };
}
const laneY = (top: number, v: number) => top + 36 - (Math.max(0, Math.min(100, v)) / 100) * 32;

interface Data {
  phases: Phases;
  samples: Sample[];
  events: Event[];
  ror: RorPoint[];
  unit: TempUnit;
  show: SheetShow;
  /** In the sheet's units, against its width of 1000. */
  height?: number;
}

const Curves = memo(function Curves({ phases, samples, events, ror, unit, show, height = SHEET_HEIGHT }: Data) {
  const { extra, bottom, Y, YR } = layout(height);
  const end = endOf(samples, events);
  const tMax = axisEnd(end);
  const X = (t: number) => timeToX(t, tMax);
  // Where each phase starts, from the times Rust worked out.
  const fcFrom = phases.development == null ? undefined : phases.total - phases.development;
  const bars = [
    { from: 0, to: Math.min(phases.drying ?? 0, fcFrom ?? Infinity), color: "var(--p1)" },
    { from: phases.drying ?? 0, to: (phases.drying ?? 0) + (phases.maillard ?? 0), color: "var(--p2)", started: phases.maillard != null },
    { from: fcFrom ?? 0, to: phases.total, color: "var(--p3)", started: fcFrom !== undefined },
  ];

  return (
    <>
      {bars.map((p) => p.started !== false && p.to - p.from > 0 && (
        <rect key={p.color} x={X(p.from) + (p.from ? 2 : 0)} y={20} width={Math.max(0, X(p.to) - X(p.from) - 4)} height={6} rx={3} fill={p.color} />
      ))}
      <g stroke="var(--grid)">
        {tempTicks(unit).map((v) => <line key={v} x1={LEFT} x2={LEFT + PLOT_WIDTH} y1={Y(fromUnit(v, unit))} y2={Y(fromUnit(v, unit))} />)}
      </g>
      <g fontSize={11} fill="var(--mu)">
        {tempTicks(unit).map((v) => <text key={v} x={34} y={Y(fromUnit(v, unit)) + 4} textAnchor="end">{v}</text>)}
        {rorTicks(unit).map((r, i) => (
          <text key={r.shown} x={983} y={YR(r.value) - 6} textAnchor="end">{i === 2 ? `${r.shown} °/min` : r.shown}</text>
        ))}
      </g>
      {events.filter((e) => e.type !== "charge").map((e) => (
        <line key={e.type} x1={X(e.t)} x2={X(e.t)} y1={PLOT_TOP} y2={show.lanes ? 540 + extra : bottom} stroke="var(--mu)" strokeDasharray="2 4" opacity={0.35} />
      ))}
      {show.et && <path data-series="et" d={linePath(samples, (p) => p.et, X, Y)} fill="none" stroke="var(--et)" strokeWidth={2} strokeLinejoin="round" />}
      {show.ror && ror.length > 0 && <path data-series="ror" d={linePath(ror, (p) => p.v, X, YR)} fill="none" stroke="var(--ror)" strokeWidth={1.4} strokeLinejoin="round" />}
      {show.bt && <path data-series="bt" d={linePath(samples, (p) => p.bt, X, Y)} fill="none" stroke="var(--bt)" strokeWidth={2.6} strokeLinejoin="round" />}
      {show.lanes && LANES.map((lane) => ({ ...lane, top: lane.top + extra })).map((lane) => (
        <g key={lane.key} data-lane={lane.key}>
          <rect x={LEFT} y={lane.top} width={PLOT_WIDTH} height={40} rx={6} fill="var(--s2)" opacity={0.7} />
          <path d={linePath(samples, (p) => p[lane.key], X, (v) => laneY(lane.top, v))} fill="none" stroke={lane.color} strokeWidth={2} />
          <text x={34} y={lane.top + 24} textAnchor="end" fontSize={11} fontWeight={700} fill={lane.color}>{lane.name}</text>
        </g>
      ))}
    </>
  );
});

type Props = Data & {
  cursor?: Cursor | null;
  pinned?: boolean;
  svgRef?: Ref<SVGSVGElement>;
} & Omit<SVGProps<SVGSVGElement>, "cursor" | "ref">;

export function RoastSheet({ phases, samples, events, ror, unit, show, height = SHEET_HEIGHT, cursor, pinned, svgRef, ...svg }: Props) {
  const { extra, bottom, Y, YR } = layout(height);
  const tMax = axisEnd(endOf(samples, events));
  const X = (t: number) => timeToX(t, tMax);
  const step = tMax > 1500 ? 2 : 1;
  const minutes = Array.from({ length: Math.floor(tMax / 60 / step) + 1 }, (_, i) => i * step);
  const sample = cursor ? nearest(samples, cursor.t, GAP_S) : undefined;
  const rate = cursor ? nearest(ror, cursor.t, 1) : undefined;
  const cx = cursor ? X(cursor.t) : 0;
  const dot = (cy: number, r: number, fill: string, key: string) => <circle key={key} data-dot={key} cx={cx} cy={cy} r={r} fill={fill} stroke="var(--s1)" strokeWidth={2} />;

  return (
    <svg ref={svgRef} viewBox={`0 0 ${SHEET_WIDTH} ${height}`} preserveAspectRatio="xMidYMin meet" overflow="visible" fontFamily="Inter, sans-serif" {...svg}>
      <Curves phases={phases} samples={samples} events={events} ror={ror} unit={unit} show={show} height={height} />
      {events.map((e) => {
        const bt = e.bt ?? nearest(samples, e.t, GAP_S)?.bt;
        return bt !== undefined && <circle key={e.type} data-event={e.type} cx={X(e.t)} cy={Y(bt)} r={cursor?.event?.type === e.type ? 6.5 : 4.5} fill="var(--s1)" stroke="var(--bt)" strokeWidth={2} />;
      })}
      <g fontSize={11} fill="var(--mu)">
        {minutes.map((m) => (cursor && Math.abs(X(m * 60) - cx) < PILL_CLEAR ? null : <text key={m} data-minute={m} x={X(m * 60)} y={568 + extra} textAnchor="middle">{m}:00</text>))}
      </g>
      {cursor && (
        <g data-cursor>
          <line x1={cx} x2={cx} y1={PLOT_TOP} y2={show.lanes ? 548 + extra : bottom} stroke="var(--tx)" strokeWidth={1.2} />
          {sample && show.bt && dot(Y(sample.bt), 5.5, "var(--bt)", "bt")}
          {sample && show.et && dot(Y(sample.et), 4.5, "var(--et)", "et")}
          {rate && show.ror && dot(YR(rate.v), 4.5, "var(--ror)", "ror")}
          {sample && show.lanes && LANES.map((lane) => dot(laneY(lane.top + extra, sample[lane.key]), 4, lane.color, lane.key))}
          <rect x={cx - 28} y={553 + extra} width={56} height={22} rx={11} fill="var(--cta)" />
          <text data-pill x={cx} y={568.5 + extra} textAnchor="middle" fontSize={12} fontWeight={700} fill="var(--oncta)">{clock(cursor.t)}</text>
          {pinned && (
            <text x={cx + (cx > 800 ? -6 : 6)} y={50} textAnchor={cx > 800 ? "end" : "start"} fontSize={11} fontWeight={600} fill="var(--mu)">pinned · click to release</text>
          )}
        </g>
      )}
    </svg>
  );
}
