// The editor's graph: the target curve on top, one lane per control below. The SVG stretches to
// the card, so lines do not scale with it and all text sits in HTML on top.
import { useRef } from "react";
import type { Point } from "../../ipc/bindings/Point";
import type { ProfilePreview } from "../../ipc/bindings/ProfilePreview";
import type { TempUnit } from "../../ipc/bindings/TempUnit";
import { CHANNELS, clock, fromUnit, temp, toUnit } from "../../lib/format";
import { PLANNED, pointName, type Planned } from "../../lib/profile";

const TEMP_MIN = 60;
const TEMP_MAX = 270;
const ROR_MAX = 30;
/** The curve takes the top 600 of 1000 units; each lane takes 100 below. */
const Y = (v: number) => 600 - ((v - TEMP_MIN) / (TEMP_MAX - TEMP_MIN)) * 580;
const YR = (r: number) => 600 - (Math.max(0, Math.min(ROR_MAX, r)) / ROR_MAX) * 580;
const LANE_TOP: Record<Planned, number> = { heat: 630, air: 750, drum: 870 };
const pc = (v: number) => `${(v / 10).toFixed(2)}%`;

interface Props {
  points: Point[];
  preview: ProfilePreview;
  selected: number;
  unit: TempUnit;
  onSelect: (i: number) => void;
  onMove: (i: number, t: number, bt: number) => void;
  onAdd: (t: number) => void;
  onLane: (channel: Planned) => void;
}

export function EditorGraph({ points, preview, selected, unit, onSelect, onMove, onAdd, onLane }: Props) {
  const plot = useRef<HTMLDivElement>(null);
  const dragging = useRef<number | null>(null);
  const last = points[points.length - 1].t;
  const tMax = Math.max(720, Math.ceil((last + 30) / 120) * 120);
  const X = (t: number) => (t / tMax) * 1000;

  /** Where the pointer is, in roast seconds and °C, on round steps. */
  const at = (e: React.PointerEvent | React.MouseEvent) => {
    const box = plot.current!.getBoundingClientRect();
    const t = ((e.clientX - box.left) / box.width) * tMax;
    const y = ((e.clientY - box.top) / box.height) * 1000;
    const bt = TEMP_MIN + ((600 - y) / 580) * (TEMP_MAX - TEMP_MIN);
    return { t: Math.round(t / 5) * 5, bt: fromUnit(Math.round(toUnit(bt, unit)), unit) };
  };

  const line = <T,>(list: T[], t: (p: T) => number, y: (p: T) => number) =>
    list.map((p, i) => `${i ? "L" : "M"}${X(t(p)).toFixed(1)} ${y(p).toFixed(1)}`).join("");
  const curve = line(preview.curve, (p) => p.t, (p) => Y(p.bt));
  const ticks = unit === "F" ? [500, 400, 300, 200] : [270, 220, 170, 120, 70];
  const rorTicks = unit === "F" ? [18, 36, 54] : [10, 20, 30];
  const phases = [
    ["Drying", 0, preview.dryT, "var(--p1)", 0.07],
    ["Maillard", preview.dryT, preview.fcT, "var(--p2)", 0.07],
    ["Development", preview.fcT, preview.dropT, "var(--p3)", 0.08],
  ] as const;
  const sel = points[selected];

  return (
    <div
      ref={plot}
      className="plot"
      onPointerMove={(e) => {
        if (dragging.current === null) return;
        const to = at(e);
        onMove(dragging.current, to.t, to.bt);
      }}
      onPointerUp={() => (dragging.current = null)}
      onPointerCancel={() => (dragging.current = null)}
    >
      <svg viewBox="0 0 1000 1000" preserveAspectRatio="none" role="img" aria-label="Target bean curve and control plans">
        {phases.map(([name, from, to, color, opacity]) => (
          <rect key={name} x={X(from)} y={0} width={X(to) - X(from)} height={600} fill={color} opacity={opacity} />
        ))}
        {ticks.map((v) => (
          <line key={v} x1={0} x2={1000} y1={Y(fromUnit(v, unit))} y2={Y(fromUnit(v, unit))} stroke="var(--grid)" vectorEffect="non-scaling-stroke" />
        ))}
        {PLANNED.map((channel) => {
          const top = LANE_TOP[channel];
          const LY = (v: number) => top + 92 - (v / 100) * 84;
          let d = "";
          let drawnTo: number | null = null;
          for (const s of preview.lanes[channel]) {
            if (s.start === null || s.end === null) {
              drawnTo = null;
              continue;
            }
            // Joined to the piece before with a vertical step.
            d += `${drawnTo === null ? "M" : "L"}${X(s.from)} ${LY(s.start)}L${X(s.to)} ${LY(s.end)}`;
            drawnTo = s.to;
          }
          return (
            <g key={channel}>
              <rect x={0} y={top} width={1000} height={100} fill="var(--s2)" />
              {preview.lanes[channel].filter((s) => s.start === null).map((s) => (
                <rect key={s.from} data-auto x={X(s.from)} y={top} width={X(s.to) - X(s.from)} height={100} fill={`var(--${channel})`} opacity={0.18} />
              ))}
              <path data-lane={channel} d={d} fill="none" stroke={`var(--${channel})`} strokeWidth={2.5} vectorEffect="non-scaling-stroke" />
            </g>
          );
        })}
        {[preview.dryT, preview.fcT, preview.dropT].map((t, i) => (
          <line key={i} x1={X(t)} x2={X(t)} y1={0} y2={990} stroke="var(--mu)" strokeDasharray="3 4" opacity={0.5} vectorEffect="non-scaling-stroke" />
        ))}
        <path data-series="ror" d={line(preview.ror, (p) => p.t, (p) => YR(p.v))} fill="none" stroke="var(--ror)" strokeWidth={2} vectorEffect="non-scaling-stroke" />
        <path data-series="bt" d={curve} fill="none" stroke="var(--bt)" strokeWidth={3.5} strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
        {/* A wider line to click on, for adding a point. */}
        <path d={curve} fill="none" stroke="transparent" strokeWidth={18} vectorEffect="non-scaling-stroke" style={{ cursor: "copy" }} onClick={(e) => onAdd(at(e).t)} />
      </svg>

      {ticks.map((v) => (
        <span key={v} className="plot-lbl" style={{ right: "calc(100% + 8px)", top: pc(Y(fromUnit(v, unit))), transform: "translateY(-50%)" }}>{v}</span>
      ))}
      {rorTicks.map((r) => (
        <span key={r} className="plot-lbl" style={{ left: "calc(100% + 8px)", top: pc(YR(unit === "F" ? (r * 5) / 9 : r)), transform: "translateY(-50%)" }}>{r}</span>
      ))}
      {Array.from({ length: tMax / 120 + 1 }, (_, i) => i * 2).map((m) => (
        <span key={m} className="plot-lbl" style={{ left: pc(X(m * 60)), top: "calc(100% + 4px)", transform: "translateX(-50%)" }}>{m}:00</span>
      ))}
      {phases.map(([name, from, , color]) => (
        <span key={name} className="plot-lbl" style={{ left: `calc(${pc(X(from))} + 5px)`, top: 6, fontWeight: 600, color }}>{name}</span>
      ))}
      {PLANNED.map((channel) => (
        <div key={channel}>
          <button type="button" className="plot-lane" style={{ top: pc(LANE_TOP[channel] + 50), color: `var(--${channel})` }} onClick={() => onLane(channel)}>{CHANNELS[channel]}</button>
          {preview.lanes[channel].map((s) => (
            <span
              key={s.from}
              className="plot-tag"
              style={{
                left: `calc(${pc(X(s.from))} + 3px)`,
                top: pc(s.start === null ? LANE_TOP[channel] + 34 : Math.max(LANE_TOP[channel] + 2, LANE_TOP[channel] + 66 - (s.start / 100) * 84)),
                color: `var(--${channel})`,
              }}
            >
              {s.start === null ? "Auto" : `${Math.round(s.start)}%`}
            </span>
          ))}
        </div>
      ))}
      {points.map((p, i) => (
        <button
          type="button"
          key={i}
          className="plot-dot"
          aria-pressed={i === selected}
          aria-label={`${pointName(points, i)} on the graph`}
          style={{ left: pc(X(p.t)), top: pc(Y(p.bt)) }}
          onPointerDown={(e) => {
            dragging.current = i;
            onSelect(i);
            plot.current?.setPointerCapture?.(e.pointerId);
          }}
          onClick={() => onSelect(i)}
        />
      ))}
      {sel && (
        <div className="plot-callout" style={{ left: `min(calc(${pc(X(sel.t))} + 14px), calc(100% - 190px))`, top: `max(24px, calc(${pc(Y(sel.bt))} - 44px))` }}>
          <b>{pointName(points, selected)}</b> <span className="muted">{clock(sel.t)} · {temp(sel.bt, unit, 0)}</span>
        </div>
      )}
    </div>
  );
}
