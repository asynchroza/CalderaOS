// Port of the reference chart in docs/spec/assets/chart.js.
import { memo, type Ref } from "react";
import type { Event } from "../ipc/bindings/Event";
import type { RorPoint } from "../ipc/bindings/RorPoint";
import type { Sample } from "../ipc/bindings/Sample";
import type { TempUnit } from "../ipc/bindings/TempUnit";
import { clock, fromUnit } from "../lib/format";

/** A pause longer than this between readings is drawn as a gap. */
const GAP_S = 5;
const TEMP_MIN = 60;
const TEMP_MAX = 270;
const ROR_MAX = 30;

export const CSS_PALETTE = {
  grid: "var(--grid)",
  text: "var(--mu)",
  bt: "var(--bt)",
  et: "var(--et)",
  ror: "var(--ror)",
  ref: "var(--mu)",
  dot: "var(--s1)",
  marker: "var(--s2)",
  markerText: "var(--tx)",
  selected: "var(--tx)",
  selectedText: "var(--s1)",
};

export interface Marker {
  t: number;
  bt: number;
  n: number;
  selected: boolean;
}

interface Props {
  samples: Sample[];
  events?: Event[];
  reference?: Sample[];
  ror?: RorPoint[];
  /** Draws the "now" line at the last sample. */
  live?: boolean;
  show?: { bt?: boolean; et?: boolean; ror?: boolean; ref?: boolean };
  markers?: Marker[];
  unit: TempUnit;
  label: string;
  palette?: typeof CSS_PALETTE;
  svgRef?: Ref<SVGSVGElement>;
}

const LABELS: Partial<Record<Event["type"], string>> = { tp: "TP", dry_end: "Dry end", fc_start: "FC", sc_start: "SC" };

export const RoastChart = memo(function RoastChart(props: Props) {
  const { samples, events = [], reference, ror = [], live, markers = [], unit, label, svgRef } = props;
  const c = props.palette ?? CSS_PALETTE;
  const show = { bt: true, et: true, ror: true, ref: true, ...props.show };

  const last = samples.length ? samples[samples.length - 1].t : 0;
  const tMax = Math.max(720, last + 60, reference?.length ? reference[reference.length - 1].t : 0);
  const X = (t: number) => 40 + t * (945 / tMax);
  const Y = (v: number) => 460 - (v - TEMP_MIN) * (430 / (TEMP_MAX - TEMP_MIN));
  const YR = (r: number) => 460 - r * (430 / ROR_MAX);

  function path<T extends { t: number }>(points: T[], value: (p: T) => number, y: (v: number) => number) {
    let d = "";
    let previous = -Infinity;
    for (const p of points) {
      const move = p.t - previous > GAP_S;
      d += `${move ? "M" : "L"}${X(p.t).toFixed(1)} ${y(value(p)).toFixed(1)}`;
      previous = p.t;
    }
    return d;
  }

  /** Bean temperature near `t`, for events marked while there was no reading. */
  const nearestBt = (t: number) => {
    let best: Sample | undefined;
    for (const s of samples) if (!best || Math.abs(s.t - t) < Math.abs(best.t - t)) best = s;
    return best?.bt;
  };

  // Gridlines sit on round numbers in the unit shown.
  const ticks = unit === "F" ? [500, 400, 300, 200] : [270, 220, 170, 120, 70];
  const rorTicks = unit === "F" ? [18, 36, 54] : [10, 20, 30];
  const rorScale = unit === "F" ? 5 / 9 : 1;
  const step = tMax > 1440 ? 4 : 2;
  const minutes = Array.from({ length: Math.floor(tMax / 60 / step) + 1 }, (_, i) => i * step);
  const now = live ? samples[samples.length - 1] : undefined;
  const font = { fontFamily: "Inter, sans-serif" };

  return (
    <svg ref={svgRef} className="chart" viewBox="0 0 1000 500" role="img" aria-label={label}>
      <g stroke={c.grid} strokeWidth={1}>
        {ticks.map((v) => (
          <line key={v} x1={40} x2={985} y1={Y(fromUnit(v, unit))} y2={Y(fromUnit(v, unit))} />
        ))}
      </g>
      <g fontSize={10} fill={c.text} {...font}>
        {ticks.map((v) => (
          <text key={v} x={34} y={Y(fromUnit(v, unit)) + 3.5} textAnchor="end">{v}</text>
        ))}
        {rorTicks.map((r, i) => (
          <text key={r} x={983} y={YR(r * rorScale) - 5} textAnchor="end">{i === 2 ? `${r} °/min` : r}</text>
        ))}
        {minutes.map((m) => (
          <text key={m} x={X(m * 60)} y={492} textAnchor={m === 0 ? "start" : "middle"}>{m}:00</text>
        ))}
      </g>

      {show.ref && reference && (
        <path d={path(reference, (p) => p.bt, Y)} fill="none" stroke={c.ref} strokeWidth={1.5} strokeDasharray="4 5" />
      )}
      {show.et && <path data-series="et" d={path(samples, (p) => p.et, Y)} fill="none" stroke={c.et} strokeWidth={2.2} strokeLinejoin="round" />}
      {show.ror && ror.length > 0 && (
        <path data-series="ror" d={path(ror, (p) => Math.max(0, Math.min(ROR_MAX, p.v)), YR)} fill="none" stroke={c.ror} strokeWidth={1.8} strokeLinejoin="round" />
      )}
      {show.bt && <path data-series="bt" d={path(samples, (p) => p.bt, Y)} fill="none" stroke={c.bt} strokeWidth={3} strokeLinejoin="round" />}

      {events.map((e) => {
        const text = LABELS[e.type];
        const bt = e.bt ?? nearestBt(e.t);
        if (!text || bt === undefined) return null;
        return (
          <g key={e.type} data-event={e.type}>
            <circle cx={X(e.t)} cy={Y(bt)} r={4} fill={c.dot} stroke={c.bt} strokeWidth={2} />
            <text x={X(e.t)} y={Y(bt) + 20} textAnchor="middle" fontSize={10} fontWeight={600} fill={c.text} {...font}>
              {e.type === "tp" ? `${text} ${clock(e.t)}` : text}
            </text>
          </g>
        );
      })}

      {now && (
        <>
          <line x1={X(now.t)} x2={X(now.t)} y1={30} y2={472} stroke={c.text} strokeDasharray="2 3" />
          {show.et && <circle cx={X(now.t)} cy={Y(now.et)} r={4} fill={c.et} />}
          {show.bt && <circle cx={X(now.t)} cy={Y(now.bt)} r={5.5} fill={c.bt} />}
        </>
      )}

      {markers.map((m) => (
        <g key={m.n} data-marker={m.n}>
          <line x1={X(m.t)} x2={X(m.t)} y1={Y(m.bt) - 16} y2={Y(m.bt)} stroke={c.text} />
          <circle cx={X(m.t)} cy={Y(m.bt) - 26} r={10} fill={m.selected ? c.selected : c.marker} />
          <text x={X(m.t)} y={Y(m.bt) - 22} textAnchor="middle" fontSize={11} fontWeight={700} fill={m.selected ? c.selectedText : c.markerText} {...font}>
            {m.n}
          </text>
        </g>
      ))}
    </svg>
  );
});
