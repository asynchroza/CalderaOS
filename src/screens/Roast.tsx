// The home screen: idle → preheating → roasting → cooling (docs/spec/02-roast.html).
import { useCallback, useEffect, useState } from "react";
import { Link } from "react-router";
import * as api from "../ipc/api";
import type { AppState } from "../ipc/bindings/AppState";
import type { Library } from "../ipc/bindings/Library";
import type { Sample } from "../ipc/bindings/Sample";
import { RoastChart } from "../components/RoastChart";
import { Confirm } from "../components/ui";
import { batchNumber, clock, temp, timeOfDay, rateToUnit } from "../lib/format";
import { send, useStore } from "../store";
import { AutomationsPopover, PreheatPopover, ProfilePopover } from "./roast/Popovers";
import { RightColumn } from "./roast/RightColumn";

const SERIES = [
  ["bt", "Bean", "var(--bt)"],
  ["et", "Air", "var(--et)"],
  ["ror", "RoR", "var(--ror)"],
  ["ref", "Reference", "var(--mu)"],
] as const;

/** Space, D and Ctrl/⌘+Z (spec §4). */
function useShortcuts() {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement;
      if (e.repeat || e.altKey || /INPUT|TEXTAREA|SELECT/.test(target.tagName)) return;
      if (document.querySelector("dialog[open]")) return;
      const undo = (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z";
      if (undo) {
        e.preventDefault();
        void send({ type: "undo" });
      } else if (e.ctrlKey || e.metaKey) return;
      else if (e.code === "Space") {
        // A button reached with the keyboard keeps its normal Space behaviour.
        if (target.matches("button:focus-visible, a:focus-visible")) return;
        e.preventDefault();
        void send({ type: "next_stage" });
      } else if (e.key.toLowerCase() === "d") void send({ type: "drop" });
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);
}

function useReference(id: string | null) {
  const [reference, setReference] = useState<Sample[] | undefined>();
  useEffect(() => {
    setReference(undefined);
    let current = true;
    if (id) api.roastDetail(id).then((d) => current && setReference(d.roast.samples), () => {});
    return () => {
      current = false;
    };
  }, [id]);
  return reference;
}

function status(state: AppState, library: Library): [string, string] {
  const s = state.session;
  const unit = library.settings.unit;
  const has = (kind: string) => s.events.some((e) => e.type === kind);
  switch (s.phase) {
    case "idle":
      if (!s.connected) return [state.connection === "disconnected" ? "Roaster not found" : "Looking for the roaster…", "var(--warm)"];
      return s.controls.heat > 0 ? [`Roaster connected, heater on at ${Math.round(s.controls.heat)}%`, "var(--warm)"] : ["Roaster connected, not heating", "var(--mu)"];
    case "preheating": {
      const eta = s.preheat?.ready ? "ready" : s.preheat?.etaS != null ? `about ${Math.max(1, Math.round(s.preheat.etaS / 60))} min` : null;
      return [`Heating to ${temp(library.settings.preheat.target, unit, 0)}${eta ? ` · ${eta}` : ""}`, "var(--warm)"];
    }
    case "roasting":
      return [has("fc_start") ? "Development" : has("dry_end") ? "Maillard" : "Drying", "var(--mu)"];
    case "cooling": {
      const drop = s.events.find((e) => e.type === "drop");
      return [`Dropped at ${clock(drop?.t ?? s.t)} · cooling ${clock(s.coolingS)}`, "var(--et)"];
    }
  }
}

const TITLES = { idle: "Idle", preheating: "Preheating", cooling: "Cooling" } as const;

export function Roast() {
  const state = useStore((s) => s.state)!;
  const library = useStore((s) => s.library)!;
  const samples = useStore((s) => s.samples);
  const [show, setShow] = useState({ bt: true, et: true, ror: true, ref: true });
  const [popover, setPopover] = useState<{ kind: "auto" | "profile" | "preheat"; anchor: HTMLElement } | null>(null);
  const close = useCallback(() => setPopover(null), []);
  const toggle = (kind: "auto" | "profile" | "preheat", anchor: HTMLElement) => setPopover((p) => (p?.kind === kind ? null : { kind, anchor }));
  useShortcuts();

  const s = state.session;
  const unit = library.settings.unit;
  const before = s.phase === "idle" || s.phase === "preheating";
  const reference = useReference(s.setup.referenceRoastId);
  const [statusText, statusColor] = status(state, library);
  const machine = library.machines.find((m) => m.id === library.settings.machine?.id);
  const dot = state.connection === "connected" ? "var(--on)" : state.connection === "disconnected" ? "var(--danger)" : "var(--warm)";
  const rulesOn = s.rules.filter((r) => r.status.state !== "off").length;
  const lost = !s.connected && !before;

  const ph = s.phases;
  const spread = (v: number | null) => (v == null ? "—" : clock(v));
  const rest = Math.max(30, 600 - ph.total);
  const quick = library.settings.quickButtons;
  const recent = library.roasts.slice(0, 3);

  return (
    <div className="page">
      <header className="top">
        <span className="brand">CalderaOS</span>
        <span className="pill-status" title={state.endpoint ?? undefined}>
          <span className="dot" style={{ background: dot }} />
          {machine?.name ?? "Roaster"}
          <span className="sr-only">: {state.connection}</span>
        </span>
        <span className="small muted">
          {[s.setup.coffee, `${s.setup.greenWeightG} g`, batchNumber(state.batch)].filter(Boolean).join(" · ")}
        </span>
        {state.simulated && <span className="badge">Simulated roaster</span>}
        <span className="grow" />
        <button type="button" className="btn" style={{ height: 44, fontSize: 13, padding: "0 14px" }} aria-expanded={popover?.kind === "auto"} onClick={(e) => toggle("auto", e.currentTarget)}>
          <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M13 2 4 14h7l-1 8 9-12h-7z" /></svg>
          Automations <span className="badge">{rulesOn}/{s.rules.length}</span>
        </button>
        <Link className="btn-icon" to="/history" aria-label="History">
          <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true"><circle cx="12" cy="12" r="9" /><path d="M12 7v5l3 2" /></svg>
        </Link>
        <Link className="btn-icon" to="/settings" aria-label="Settings">
          <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true"><path d="M4 7h10M18 7h2M4 17h4M12 17h8" /><circle cx="16" cy="7" r="2" /><circle cx="10" cy="17" r="2" /></svg>
        </Link>
      </header>

      {lost && <div className="banner" role="alert">Roaster disconnected, reconnecting… It can't be controlled until it's back.</div>}

      <section className="hero">
        <div>
          <div className="status-line" style={{ color: statusColor }}><span className="dot" style={{ background: statusColor }} />{statusText}</div>
          <h1 className="h-display">{s.phase === "roasting" ? clock(s.t) : TITLES[s.phase]}</h1>
        </div>
        <div className="metrics">
          <div><div className="mlabel"><span className="dot" style={{ background: "var(--bt)" }} />Bean</div><div className="metric">{temp(s.bt, unit)}</div></div>
          <div><div className="mlabel"><span className="dot" style={{ background: "var(--et)" }} />Air</div><div className="metric">{temp(s.et, unit)}</div></div>
          {s.phase === "roasting" && (
            <div>
              <div className="mlabel"><span className="dot" style={{ background: "var(--ror)" }} />RoR</div>
              <div className="metric">{s.ror == null ? "—" : rateToUnit(s.ror, unit).toFixed(1)}<span className="muted" style={{ fontSize: 15, fontWeight: 500 }}> °/min</span></div>
            </div>
          )}
        </div>
      </section>

      <div className="roast-body">
        <div className="stack" style={{ gap: 10, minWidth: 0 }}>
          <section className="card chart-card" aria-label="Roast graph">
            <div className="wrap-row" style={{ gap: "8px 20px" }}>
              {!before && (
                <div className="phase-text">
                  <span><span className="muted">Drying</span> <b>{spread(ph.drying)}</b></span>
                  <span><span className="muted">Maillard</span> <b>{spread(ph.maillard)}</b></span>
                  <span>
                    <span className="muted">Development</span> <b>{spread(ph.development)}</b>
                    {ph.dtr != null && <span className="muted"> DTR {Math.round(ph.dtr * 100)}%</span>}
                  </span>
                </div>
              )}
              <span className="grow" />
              <div className="row" style={{ gap: 4, flexWrap: "wrap" }}>
                {SERIES.map(([key, name, color]) => (
                  <button type="button" key={key} className="chip" aria-pressed={show[key]} onClick={() => setShow((v) => ({ ...v, [key]: !v[key] }))}>
                    <span style={{ width: 10, height: 3, borderRadius: 2, background: color }} />{name}
                  </button>
                ))}
              </div>
            </div>
            <div className="phasebar" aria-hidden="true" style={{ visibility: before ? "hidden" : "visible" }}>
              {([["drying", "--p1"], ["maillard", "--p2"], ["development", "--p3"]] as const).map(([key, color]) =>
                ph[key] ? <span key={key} style={{ flex: `${ph[key]} 1 0`, background: `var(${color})` }} /> : null,
              )}
              <span style={{ flex: `${rest} 1 0`, background: "var(--s2)" }} />
            </div>
            <RoastChart
              label="Roast curves"
              unit={unit}
              samples={before ? [] : samples}
              events={s.events}
              ror={before ? [] : state.ror}
              reference={reference}
              live={s.phase === "roasting"}
              show={show}
            />
            {before && (
              <div className="overlay">
                <div style={{ fontSize: 17, fontWeight: 600 }}>The graph starts when you press Charge</div>
                <div className="small muted" style={{ marginTop: 4 }}>Press Space or tap Charge as the beans go in</div>
              </div>
            )}
          </section>

          {before && recent.length > 0 && (
            <section className="wrap-row" aria-label="Roast again">
              <span className="small muted" style={{ marginRight: 4 }}>Roast again</span>
              {recent.map((r) => (
                <button type="button" key={r.id} className="btn" style={{ height: 44, borderRadius: 12, fontSize: 13 }} onClick={() => void send({ type: "roast_again", id: r.id })}>
                  {batchNumber(r.batch)} {r.coffee || "Unnamed"} · {clock(r.totalS)}
                </button>
              ))}
            </section>
          )}
          {s.phase === "roasting" && quick.length > 0 && (
            <section className="wrap-row" aria-label="Quick buttons">
              {quick.map((q, i) => (
                <button type="button" key={i} className="btn quick" title={q.command} onClick={() => void send({ type: "quick", command: q.command })}>{q.label}</button>
              ))}
            </section>
          )}
        </div>

        <RightColumn state={state} library={library} onProfile={(a) => toggle("profile", a)} onPreheatSettings={(a) => toggle("preheat", a)} />
      </div>

      {popover?.kind === "auto" && <AutomationsPopover anchor={popover.anchor} state={state} library={library} onClose={close} />}
      {popover?.kind === "profile" && before && <ProfilePopover anchor={popover.anchor} state={state} library={library} onClose={close} />}
      {popover?.kind === "preheat" && before && <PreheatPopover anchor={popover.anchor} state={state} library={library} onClose={close} />}
      {state.recovery && s.phase === "idle" && (
        <Confirm
          title={`Recover unsaved roast from ${timeOfDay(state.recovery.started_at)}?`}
          message={`${state.recovery.coffee || "A roast"} was not saved. Recovering it opens it so you can save it.`}
          confirm="Delete it"
          cancel="Recover"
          onCancel={() => void send({ type: "recover", accept: true })}
          onConfirm={() => void send({ type: "recover", accept: false })}
        />
      )}
    </div>
  );
}
