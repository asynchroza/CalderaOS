// One roast's graph at full size. Hover reads any moment, a click pins it, ← → step through it.
import { useEffect, useRef, useState, type MouseEvent } from "react";
import { GAP_S } from "../../components/RoastChart";
import { LANES, RoastSheet, SHEET_HEIGHT, SHEET_MIN_HEIGHT, SHEET_WIDTH, endOf, xToTime, type SheetShow } from "../../components/RoastSheet";
import type { RoastDetail } from "../../ipc/bindings/RoastDetail";
import type { TempUnit } from "../../ipc/bindings/TempUnit";
import { EVENTS, batchNumber, clock, elapsed, longDate, loss, rateToUnit, sharePct, temp, timeOfDay } from "../../lib/format";
import { axisEnd, describe, nearest, resolve, type Aim, type Cursor } from "../../lib/graph";

const CHIPS = [
  ["bt", "Bean", "var(--bt)"],
  ["et", "Air temp", "var(--et)"],
  ["ror", "RoR", "var(--ror)"],
  ["lanes", "Controls", "var(--heat)"],
] as const;

interface Props {
  detail: RoastDetail;
  profile: string | undefined;
  unit: TempUnit;
  show: SheetShow;
  onShow: (show: SheetShow) => void;
  onMoveTp: (by: number) => void;
  onClose: () => void;
}

/** The values recorded at the cursor, for the strip above the graph. */
function Readout({ detail, unit, show, cursor }: { detail: RoastDetail; unit: TempUnit; show: SheetShow; cursor: Cursor | null }) {
  if (!cursor) return <span className="small gd-idle">Hover the graph to read any moment. Near an event, the cursor snaps to it. Click to pin.</span>;
  const { title, context } = describe(cursor, detail.roast.events, detail.phases);
  const sample = nearest(detail.roast.samples, cursor.t, GAP_S);
  const rate = nearest(detail.ror, cursor.t, 1);
  const values = [
    show.bt && ["var(--bt)", "Bean", temp(sample?.bt, unit)],
    show.et && ["var(--et)", "Air temp", temp(sample?.et, unit)],
    show.ror && ["var(--ror)", "RoR", rate ? `${rateToUnit(rate.v, unit).toFixed(1)}°/m` : "—"],
    ...(show.lanes ? LANES.map((lane) => [lane.color, lane.name, sample ? `${Math.round(sample[lane.key])}%` : "—"]) : []),
  ].filter((v): v is string[] => !!v);

  return (
    <>
      <span className="gd-time">{clock(cursor.t)}</span>
      <span className="gd-moment">
        <b>{title}</b>
        <span className="xs">{context}</span>
      </span>
      {values.map(([color, name, value]) => (
        <span className="gd-value" key={name} data-value={name}>
          <span><i style={{ background: color }} />{name}</span>
          <b>{value}</b>
        </span>
      ))}
    </>
  );
}

/** The sheet height that gives it the same shape as the space it is in, so none is left empty. */
function useSheetHeight() {
  const space = useRef<HTMLDivElement>(null);
  const [height, setHeight] = useState(SHEET_HEIGHT);
  useEffect(() => {
    const el = space.current;
    if (!el) return;
    const fit = () => el.clientWidth && setHeight(Math.max(SHEET_MIN_HEIGHT, Math.floor((SHEET_WIDTH * el.clientHeight) / el.clientWidth)));
    fit();
    if (typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(fit);
    watch.observe(el);
    return () => watch.disconnect();
  }, []);
  return [space, height] as const;
}

export function GraphDialog({ detail, profile, unit, show, onShow, onMoveTp, onClose }: Props) {
  const { roast, phases } = detail;
  const { samples, events } = roast;
  const [hover, setHover] = useState<Aim | null>(null);
  const [pinned, setPinned] = useState<Aim | null>(null);
  const cursor = resolve(pinned ?? hover, events);
  const end = endOf(samples, events);

  const dialog = useRef<HTMLDialogElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const [space, height] = useSheetHeight();
  const graph = useRef<SVGSVGElement>(null);
  const pressedOutside = useRef(false);
  useEffect(() => {
    const d = dialog.current;
    if (d && !d.open) d.showModal?.();
    // The sheet itself, so no button starts out ringed.
    body.current?.focus();
  }, []);

  // Read by the key handler, which is attached once.
  const now = useRef({ cursor, end, onClose });
  now.current = { cursor, end, onClose };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const { cursor, end, onClose } = now.current;
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      } else if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
        e.preventDefault();
        const step = (e.shiftKey ? 10 : 1) * (e.key === "ArrowLeft" ? -1 : 1);
        // Exact, so the seconds around an event can be stepped through.
        setPinned({ t: Math.max(0, Math.min(end, (cursor?.t ?? 0) + step)), exact: true });
      } else if (e.key === "Tab") {
        const all = [...(dialog.current?.querySelectorAll<HTMLElement>("button") ?? [])];
        const first = all[0];
        const last = all[all.length - 1];
        const inside = all.includes(document.activeElement as HTMLElement);
        if (e.shiftKey && (!inside || document.activeElement === first)) {
          e.preventDefault();
          last?.focus();
        } else if (!e.shiftKey && document.activeElement === last) {
          e.preventDefault();
          first?.focus();
        }
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);

  /** The whole second under the pointer. The drawing is centred when the height limits its size. */
  const timeAt = (e: MouseEvent) => {
    const box = graph.current!.getBoundingClientRect();
    const scale = Math.min(box.width / SHEET_WIDTH, box.height / height) || 1;
    const x = (e.clientX - box.left - (box.width - SHEET_WIDTH * scale) / 2) / scale;
    return Math.max(0, Math.min(Math.round(end), Math.round(xToTime(x, axisEnd(end)))));
  };

  return (
    <dialog
      ref={dialog}
      className="graph-dialog"
      aria-labelledby="graph-title"
      onCancel={(e) => { e.preventDefault(); onClose(); }}
      // A click on the dialog element itself, not on what fills it, is a click on the scrim.
      onPointerDown={(e) => (pressedOutside.current = e.target === dialog.current)}
      onClick={(e) => e.target === dialog.current && pressedOutside.current && onClose()}
    >
      <div className="gd" ref={body} tabIndex={-1}>
        <div className="gd-head">
          <div className="grow">
            <div className="small muted">{batchNumber(roast.batch)} · {longDate(roast.startedAt)} · {timeOfDay(roast.startedAt)} · {roast.machine.name}</div>
            <h2 id="graph-title" className="gd-title">
              {roast.coffee || "Unnamed"}
              {profile && <span className="muted"> · {profile}</span>}
            </h2>
          </div>
          <div className="row" role="group" aria-label="Lines shown" style={{ gap: 4, flexWrap: "wrap" }}>
            {CHIPS.map(([key, name, color]) => (
              <button type="button" key={key} className="chip" aria-pressed={show[key]} onClick={() => onShow({ ...show, [key]: !show[key] })}>
                <span style={{ width: 12, height: 3, borderRadius: 2, background: color }} />
                {name}
              </button>
            ))}
          </div>
          <button type="button" className="btn-icon gd-close" aria-label="Close (Esc)" title="Close (Esc)" onClick={onClose}>
            <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18" /></svg>
          </button>
        </div>
        <div className="gd-body">
          <div className="gd-col">
            <div className="small gd-phases">
              {([["Drying", phases.drying, phases.dryingShare, 0], ["Maillard", phases.maillard, phases.maillardShare, 0], ["Development", phases.development, phases.developmentShare, 1]] as const).map(([name, seconds, share, decimals]) => (
                <span key={name}>
                  <span className="muted">{name}</span> <b>{seconds == null ? "—" : elapsed(seconds)}</b>
                  {seconds != null && <span className="muted"> {sharePct(share, decimals)}</span>}
                </span>
              ))}
            </div>
            <div className="gd-readout" aria-live="polite">
              <Readout detail={detail} unit={unit} show={show} cursor={cursor} />
            </div>
            <div ref={space} className="gd-plot">
              <RoastSheet
                phases={phases}
                svgRef={graph}
                samples={samples}
                events={events}
                ror={detail.ror}
                unit={unit}
                show={show}
                height={height}
                cursor={cursor}
                pinned={!!pinned}
                role="img"
                aria-label="Roast curves with Heat, Air and Drum lanes"
                onMouseMove={(e) => !pinned && setHover({ t: timeAt(e) })}
                onMouseLeave={() => setHover(null)}
                onClick={(e) => {
                  const t = timeAt(e);
                  const event = resolve({ t }, events)?.event;
                  setPinned(pinned ? null : event ? { ev: event.type } : { t });
                  setHover({ t });
                }}
              />
            </div>
          </div>
          <aside className="gd-events" aria-label="Events">
            <h3 className="h3">Events</h3>
            <div onMouseLeave={() => setHover(null)}>
              {events.map((e) => (
                <div key={e.type} className={cursor?.event?.type === e.type ? "gd-event on" : "gd-event"} onMouseEnter={() => setHover({ ev: e.type })}>
                  <span className="gd-marker" />
                  <button type="button" onClick={() => setPinned(pinned && "ev" in pinned && pinned.ev === e.type ? null : { ev: e.type })}>
                    <b>{EVENTS[e.type]}{e.estimated ? " (est.)" : e.auto ? " (auto)" : ""}</b>
                    <span className="xs muted">{clock(e.t)} · {temp(e.bt, unit)}</span>
                  </button>
                  {e.type === "tp" && (
                    <span className="row" style={{ gap: 4 }}>
                      <button type="button" className="chip" aria-label="Move turning point 1 second earlier" onClick={() => onMoveTp(-1)}>−1 s</button>
                      <button type="button" className="chip" aria-label="Move turning point 1 second later" onClick={() => onMoveTp(1)}>+1 s</button>
                    </span>
                  )}
                </div>
              ))}
            </div>
            <div className="divider" />
            <div className="gd-totals">
              <div className="stat"><span className="xs muted">Total</span><b>{elapsed(phases.total)}</b></div>
              <div className="stat"><span className="xs muted">Weight loss</span><b>{loss(roast.greenWeightG, roast.roastedWeightG)}</b></div>
            </div>
            <p className="xs muted gd-hint">Hover an event here or near its marker on the graph to jump the cursor to it. Click to pin. ← → step 1 s, Shift for 10 s. Esc closes.</p>
          </aside>
        </div>
      </div>
    </dialog>
  );
}
