// The roast graph, drawn as SVG.
import { memo, useState, type MouseEvent, type Ref } from "react";
import type { Event } from "../ipc/bindings/Event";
import type { ProfilePreview } from "../ipc/bindings/ProfilePreview";
import type { RorPoint } from "../ipc/bindings/RorPoint";
import type { Sample } from "../ipc/bindings/Sample";
import type { TempUnit } from "../ipc/bindings/TempUnit";
import { clock, fromUnit, temp } from "../lib/format";;
import { nearest, resolve } from "../lib/graph";

/** A pause longer than this between readings is drawn as a gap. */
export const GAP_S = 5;
export const TEMP_MIN = 60;
export const TEMP_MAX = 270;
export const ROR_MAX = 30;

/** An SVG path through readings, lifting the pen over gaps. */
export function linePath<T extends { t: number }>(points: T[], value: (p: T) => number, x: (t: number) => number, y: (v: number) => number) {
  let d = "";
  let previous = -Infinity;
  for (const p of points) {
    const move = p.t - previous > GAP_S;
    d += `${move ? "M" : "L"}${x(p.t).toFixed(1)} ${y(value(p)).toFixed(1)}`;
    previous = p.t;
  }
  return d;
}

/** Gridlines sit on round numbers in the unit shown. */
export const tempTicks = (unit: TempUnit) => (unit === "F" ? [500, 400, 300, 200] : [270, 220, 170, 120, 70]);
/** The right-hand scale: what to print, and where that is in °C per minute. */
export const rorTicks = (unit: TempUnit) => (unit === "F" ? [18, 36, 54] : [10, 20, 30]).map((shown) => ({ shown, value: unit === "F" ? (shown * 5) / 9 : shown }));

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

export interface ProfileOverlay {
  preview: ProfilePreview;
  tolerance: number;
  /** Not being followed right now. */
  faded: boolean;
  /** Until first crack has been heard. */
  showFc: boolean;
}

/** First crack to now (or the drop), shaded behind the curves. */
export interface Development {
  from: number;
  to: number;
  /** `1:12 · 13.0%`, as Rust worked it out. */
  text: string;
}

/** The shaded area is labelled only when it is wide enough to hold it. */
const LABEL_MIN_WIDTH = 70;
/** A time label this close to the cursor's pill is left out. */
const PILL_CLEAR = 44;

interface Props {
  samples: Sample[];
  events?: Event[];
  reference?: Sample[];
  ror?: RorPoint[];
  /** Draws the "now" line at the last sample. */
  live?: boolean;
  show?: { bt?: boolean; et?: boolean; ror?: boolean; ref?: boolean };
  markers?: Marker[];
  /** The profile being followed, or shown for reference, under the live curves. */
  profile?: ProfileOverlay;
  development?: Development;
  unit: TempUnit;
  label: string;
  palette?: typeof CSS_PALETTE;
  svgRef?: Ref<SVGSVGElement>;
}

const LABELS: Partial<Record<Event["type"], string>> = { tp: "TP", dry_end: "Dry end", fc_start: "FC", sc_start: "SC" };

/** The profile's band, curve and rise, with the stages still to come. */
function ProfileUnder({ profile, X, Y, YR, path, unit, c, ror }: {
  profile: ProfileOverlay;
  X: (t: number) => number;
  Y: (v: number) => number;
  YR: (r: number) => number;
  path: <T extends { t: number }>(points: T[], value: (p: T) => number, y: (v: number) => number) => string;
  unit: TempUnit;
  c: typeof CSS_PALETTE;
  ror: boolean;
}) {
  const { preview, tolerance, faded, showFc } = profile;
  // The plunge after charge is not controlled, so the band starts at the turning point.
  const controlled = preview.curve.filter((p) => p.t >= preview.tpT);
  const edge = (points: typeof controlled, offset: number) => points.map((p) => `${X(p.t).toFixed(1)} ${Y(p.bt + offset).toFixed(1)}`);
  const band = controlled.length > 1 ? `M${edge(controlled, tolerance).join("L")}L${edge(controlled, -tolerance).reverse().join("L")}Z` : "";
  const mark = (t: number, bt: number, text: string) => (
    <g>
      <circle cx={X(t)} cy={Y(bt)} r={4} fill={c.dot} stroke="var(--prof)" strokeWidth={2} />
      <text x={X(t)} y={Y(bt) - 12} textAnchor="middle" fontSize={11} fontWeight={600} fill="var(--prof)" fontFamily="Inter, sans-serif">{text}</text>
    </g>
  );
  return (
    <g data-profile>
      <path data-series="band" d={band} fill="var(--prof)" opacity={faded ? 0.07 : 0.16} />
      <path data-series="profile" d={path(preview.curve, (p) => p.bt, Y)} fill="none" stroke="var(--prof)" strokeWidth={1.5} strokeDasharray="5 5" opacity={faded ? 0.45 : 0.9} />
      {ror && <path d={path(preview.ror, (p) => Math.max(0, Math.min(ROR_MAX, p.v)), YR)} fill="none" stroke={c.ror} strokeWidth={1.2} strokeDasharray="3 5" opacity={0.35} />}
      {showFc && mark(preview.fcT, preview.fcBt, `First crack ~${clock(preview.fcT)}`)}
      {mark(preview.dropT, preview.dropBt, `Drop ${clock(preview.dropT)} · ${temp(preview.dropBt, unit, 0)}`)}
    </g>
  );
}

/**
 * The time axis, and a cursor that reads the time under the pointer, snapping to events. It keeps
 * its own state, so following the pointer does not redraw the curves.
 */
function TimeAxis({ tMax, events, samples, ror, show, X, Y, YR, c }: {
  tMax: number;
  events: Event[];
  samples: Sample[];
  ror: RorPoint[];
  show: { bt: boolean; et: boolean; ror: boolean };
  X: (t: number) => number;
  Y: (v: number) => number;
  YR: (r: number) => number;
  c: typeof CSS_PALETTE;
}) {
  // Where the pointer is, not the time there: the axis grows under a pointer held still.
  const [pointer, setPointer] = useState<number | null>(null);
  const perSecond = X(1) - X(0);
  const cursor = pointer === null ? null : resolve({ t: Math.max(0, Math.min(tMax, Math.round((pointer - X(0)) / perSecond))) }, events);
  const cx = cursor ? X(cursor.t) : 0;
  const pill = Math.min(cx, 972);
  const sample = cursor ? nearest(samples, cursor.t, GAP_S) : undefined;
  const rate = cursor ? nearest(ror, cursor.t, 1) : undefined;
  const step = tMax > 1500 ? 2 : 1;
  const minutes = Array.from({ length: Math.floor(tMax / 60 / step) + 1 }, (_, i) => i * step);
  const dot = (cy: number, r: number, fill: string, key: string) => <circle data-dot={key} cx={cx} cy={cy} r={r} fill={fill} stroke="var(--s1)" strokeWidth={2} />;

  const follow = (e: MouseEvent<SVGRectElement>) => {
    const box = e.currentTarget.ownerSVGElement!.getBoundingClientRect();
    // The drawing is centred when the box is not its shape.
    const scale = Math.min(box.width / 1000, box.height / 500) || 1;
    setPointer((e.clientX - box.left - (box.width - 1000 * scale) / 2) / scale);
  };

  return (
    <g fontFamily="Inter, sans-serif">
      <g fontSize={10} fill={c.text}>
        {minutes.map((m) => (cursor && Math.abs(X(m * 60) - pill) < PILL_CLEAR ? null : (
          <text key={m} data-minute={m} x={X(m * 60)} y={492} textAnchor={m === 0 ? "start" : "middle"}>{m}:00</text>
        )))}
      </g>
      {cursor && (
        <g data-cursor>
          <line x1={cx} x2={cx} y1={30} y2={479} stroke={c.selected} strokeWidth={1.2} />
          {sample && show.bt && dot(Y(sample.bt), 5.5, c.bt, "bt")}
          {sample && show.et && dot(Y(sample.et), 4.5, c.et, "et")}
          {rate && show.ror && dot(YR(Math.max(0, Math.min(ROR_MAX, rate.v))), 4.5, c.ror, "ror")}
          <rect x={pill - 28} y={478} width={56} height={21} rx={10.5} fill="var(--cta)" />
          <text data-pill x={pill} y={492.5} textAnchor="middle" fontSize={12} fontWeight={700} fill="var(--oncta)">{clock(cursor.t)}</text>
        </g>
      )}
      <rect data-hover x={0} y={0} width={1000} height={500} fill="none" pointerEvents="all" cursor="crosshair" onMouseMove={follow} onMouseLeave={() => setPointer(null)} />
    </g>
  );
}

export const RoastChart = memo(function RoastChart(props: Props) {
  const { samples, events = [], reference, ror = [], live, markers = [], profile, development, unit, label, svgRef } = props;
  const c = props.palette ?? CSS_PALETTE;
  const show = { bt: true, et: true, ror: true, ref: true, ...props.show };

  const last = samples.length ? samples[samples.length - 1].t : 0;
  const tMax = Math.max(720, last + 60, reference?.length ? reference[reference.length - 1].t : 0, profile ? profile.preview.dropT + 60 : 0);
  const X = (t: number) => 40 + t * (945 / tMax);
  const Y = (v: number) => 460 - (v - TEMP_MIN) * (430 / (TEMP_MAX - TEMP_MIN));
  const YR = (r: number) => 460 - r * (430 / ROR_MAX);

  const path = <T extends { t: number }>(points: T[], value: (p: T) => number, y: (v: number) => number) => linePath(points, value, X, y);

  /** Bean temperature near `t`, for events marked while there was no reading. */
  const nearestBt = (t: number) => {
    let best: Sample | undefined;
    for (const s of samples) if (!best || Math.abs(s.t - t) < Math.abs(best.t - t)) best = s;
    return best?.bt;
  };

  const ticks = tempTicks(unit);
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
        {rorTicks(unit).map((r, i) => (
          <text key={r.shown} x={983} y={YR(r.value) - 5} textAnchor="end">{i === 2 ? `${r.shown} °/min` : r.shown}</text>
        ))}
      </g>

      {development && (
        <g data-development>
          <rect x={X(development.from)} y={Y(TEMP_MAX)} width={Math.max(0, X(development.to) - X(development.from))} height={Y(TEMP_MIN) - Y(TEMP_MAX)} fill="var(--p3)" opacity={0.09} />
          <line x1={X(development.from)} x2={X(development.from)} y1={Y(TEMP_MAX)} y2={Y(TEMP_MIN)} stroke="var(--p3)" strokeWidth={1.5} opacity={0.7} />
          {X(development.to) - X(development.from) > LABEL_MIN_WIDTH && (
            <text x={(X(development.from) + X(development.to)) / 2} y={Y(TEMP_MIN) - 10} textAnchor="middle" fontSize={12} fontWeight={700} fill="var(--p3)" {...font}>
              {development.text}
            </text>
          )}
        </g>
      )}
      {show.ref && profile && <ProfileUnder profile={profile} X={X} Y={Y} YR={YR} path={path} unit={unit} c={c} ror={show.ror} />}
      {show.ref && reference && (
        <path d={path(reference, (p) => p.bt, Y)} fill="none" stroke={c.ref} strokeWidth={1.5} strokeDasharray="4 5" />
      )}
      {show.et && <path data-series="et" d={path(samples, (p) => p.et, Y)} fill="none" stroke={c.et} strokeWidth={2.2} strokeLinejoin="round" />}
      {show.ror && ror.length > 0 && (
        <path data-series="ror" d={path(ror, (p) => Math.max(0, Math.min(ROR_MAX, p.v)), YR)} fill="none" stroke={c.ror} strokeWidth={1.8} strokeLinejoin="round" />
      )}
      {show.bt && <path data-series="bt" d={path(samples, (p) => p.bt, Y)} fill="none" stroke={c.bt} strokeWidth={3} strokeLinejoin="round" />}

      {events.map((e) => {
        const text = e.estimated ? "FC (est.)" : profile && e.auto ? `${LABELS[e.type]} · auto` : LABELS[e.type];
        const bt = e.bt ?? nearestBt(e.t);
        if (!text || bt === undefined) return null;
        if (development && e.type === "fc_start") {
          return (
            <g key={e.type} data-event={e.type}>
              <circle cx={X(e.t)} cy={Y(bt)} r={4} fill={c.dot} stroke="var(--p3)" strokeWidth={2} />
              <text x={X(e.t) - 10} y={Y(bt) - 10} textAnchor="end" fontSize={11} fontWeight={600} fill="var(--p3)" {...font}>
                {`First crack${e.estimated ? " (est.)" : ""} ${clock(e.t)} · ${temp(bt, unit, 0)}`}
              </text>
            </g>
          );
        }
        return (
          <g key={e.type} data-event={e.type}>
            <circle cx={X(e.t)} cy={Y(bt)} r={4} fill={c.dot} stroke={c.bt} strokeWidth={2} />
            <text x={X(e.t)} y={Y(bt) + 20} textAnchor="middle" fontSize={10} fontWeight={600} fill={c.text} {...font}>
              {e.type === "tp" && !profile ? `${text} ${clock(e.t)}` : text}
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

      <TimeAxis tMax={tMax} events={events} samples={samples} ror={ror} show={show} X={X} Y={Y} YR={YR} c={c} />
    </svg>
  );
});
