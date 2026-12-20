// The machine's indicator in the header, and the panel it opens: live temperatures and cooling
// the machine down. Rust runs the cool down; this shows it and sends intents.
import { useCallback, useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router";
import type { Channel } from "../ipc/bindings/Channel";
import { CHANNELS, clock, temp } from "../lib/format";
import { send, useStore } from "../store";
import { Dialog, Popover } from "./ui";

const COLOURS: Partial<Record<Channel, string>> = { heat: "var(--heat)", air: "var(--air)", drum: "var(--drum)" };
const LINKS = { usb: "USB", bluetooth: "Bluetooth" } as const;

function useMachine() {
  const state = useStore((s) => s.state)!;
  const library = useStore((s) => s.library)!;
  const machine = library.machines.find((m) => m.id === library.settings.machine?.id);
  const colour =
    state.connection === "disconnected" ? "var(--danger)" : state.connection !== "connected" || state.session.hot ? "var(--warm)" : "var(--on)";
  return { state, library, machine, name: machine?.name ?? "Roaster", colour };
}

export function MachinePill() {
  const { state, library, name, colour } = useMachine();
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const close = useCallback(() => setAnchor(null), []);
  const s = state.session;
  const unit = library.settings.unit;
  const cooling = s.cooldown;
  const now = s.et == null ? "" : `, ${Math.round(parseFloat(temp(s.et, unit, 0)))} degrees`;
  const label = cooling ? `${name}, cooling${now}` : s.hot ? `${name}, hot${now}` : `${name}, ${state.connection}`;

  return (
    <>
      <button
        type="button"
        className={cooling ? "machine cooling" : s.hot ? "machine hot" : "machine"}
        title={state.endpoint ?? undefined}
        aria-label={label}
        aria-haspopup="dialog"
        aria-expanded={!!anchor}
        onClick={(e) => setAnchor(anchor ? null : e.currentTarget)}
      >
        {cooling ? (
          <>
            <span className="fill" style={{ width: `${Math.round(cooling.progress * 100)}%` }} />
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="var(--et)" strokeWidth="2.2" strokeLinecap="round" aria-hidden="true">
              <path d="M12 2v20M4 7l16 10M4 17 20 7" />
            </svg>
            <b>Cooling · {temp(s.et, unit, 0)}</b>
            <span className="muted">→ {temp(cooling.finishC, unit, 0)}</span>
          </>
        ) : (
          <>
            <span className="dot" style={{ background: colour }} />
            <span>{name}</span>
            {s.hot && <span className="badge" style={{ color: "var(--warm)" }}>{temp(s.et, unit, 0)}</span>}
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="var(--mu)" strokeWidth="2.4" strokeLinecap="round" aria-hidden="true">
              <path d="m6 9 6 6 6-6" />
            </svg>
          </>
        )}
      </button>
      {anchor && (
        <Popover anchor={anchor} side="below" width={380} label="Machine" onClose={close}>
          <MachinePanel anchor={anchor} onClose={close} />
        </Popover>
      )}
    </>
  );
}

function MachinePanel({ anchor, onClose }: { anchor: HTMLElement; onClose: () => void }) {
  const { state, library, machine, name, colour } = useMachine();
  const navigate = useNavigate();
  const [asking, setAsking] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const s = state.session;
  const { unit, cooldown: settings } = library.settings;
  const run = s.cooldown;
  const connected = state.connection === "connected";
  const link = LINKS[library.settings.machine?.link ?? "usb"];

  // The button just pressed is replaced by another: keep the keyboard in the panel.
  useEffect(() => {
    if (document.activeElement === document.body) root.current?.closest<HTMLElement>('[role="dialog"]')?.focus();
  }, [!!run]);

  const start = () => void send({ type: "start_machine_cooldown" });
  const answer = (cool: boolean) => {
    setAsking(false);
    anchor.focus();
    if (cool) start();
  };
  const goToSettings = (section: string) => {
    onClose();
    navigate("/settings");
    // The tab has to exist before it can be scrolled.
    setTimeout(() => document.getElementById(section)?.scrollIntoView?.({ block: "start" }));
  };

  // A drum slower than the lowest setting is left as it is.
  const drum = settings.drumStart ?? s.controls.drum;
  const finish = temp(run?.finishC ?? settings.finishC, unit, 0);
  const plan = (from: number, to: number) => (from > 0 ? `${Math.round(from)}% → eases down to ${Math.round(Math.min(from, to))}% → off at ${finish}` : "Off, and stays off");
  const channels = (machine?.controls ?? []).map((c) => c.channel).filter((c) => c in COLOURS);

  return (
    // Space and D mark the roast; neither should while the machine panel is being used.
    <div ref={root} className="stack machine-panel" style={{ gap: 14 }} onKeyDown={(e) => (e.key === " " || e.key.toLowerCase() === "d") && e.stopPropagation()}>
      <div className="row" style={{ alignItems: "center", gap: 10 }}>
        <span className="machine-icon">
          <svg width="22" height="22" viewBox="0 0 44 44" fill="none" stroke="currentColor" strokeWidth="2.6" strokeLinejoin="round" aria-hidden="true">
            <path d="M16 6h12l-3 8h-6z" /><rect x="7" y="14" width="30" height="20" rx="6" /><circle cx="22" cy="24" r="5" />
          </svg>
        </span>
        <span className="grow">
          <b style={{ display: "block", fontSize: 16 }}>{name}</b>
          {/* The driver asks for a reading twice a second. */}
          <span className="xs muted">{link} · {state.connection}{connected ? " · 2 readings/s" : ""}</span>
        </span>
        <span className="dot" style={{ width: 8, height: 8, background: colour }} />
      </div>

      <div className="grid2" style={{ gap: 8, gridTemplateColumns: "1fr 1fr" }}>
        <div className="stat">
          <span className="xs muted">Air (drum)</span>
          <b style={{ fontSize: 20, color: run ? "var(--et)" : s.hot ? "var(--warm)" : undefined }}>{temp(s.et, unit, 0)}</b>
        </div>
        <div className="stat"><span className="xs muted">Bean probe</span><b style={{ fontSize: 20 }}>{temp(s.bt, unit)}</b></div>
      </div>

      {run ? (
        <>
          <div className="stack">
            <div className="between">
              <b style={{ fontSize: 16 }}>Cooling down</b>
              <span className="xs muted">{run.etaS == null ? "estimating…" : `about ${clock(run.etaS)} left`}</span>
            </div>
            <div className="track cool" role="progressbar" aria-label="Cooling progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(run.progress * 100)}>
              <span style={{ width: `${Math.round(run.progress * 100)}%` }} />
            </div>
            <div className="between xs muted"><span>Started at {temp(run.startC, unit, 0)}</span><span>Done at {finish}</span></div>
          </div>
          <div className="cd-bars">
            {channels.map((c) => (
              <div key={c} style={{ display: "contents", color: COLOURS[c] }}>
                <b>{CHANNELS[c]}</b>
                <span className="track"><span style={{ width: `${s.controls[c]}%`, background: COLOURS[c] }} /></span>
                <b style={{ textAlign: "right", color: "var(--tx)" }}>{Math.round(s.controls[c])}%</b>
              </div>
            ))}
          </div>
          {run.stalled && (
            <div className="banner stack" role="alert">
              The roaster isn't responding to cooling commands
              <button type="button" className="btn on-s2" onClick={() => void send({ type: "retry_machine_cooldown" })}>Retry</button>
            </div>
          )}
          <button type="button" className="btn on-s2" onClick={() => void send({ type: "stop_machine_cooldown" })}>Stop cooling</button>
          <div className="xs muted" style={{ textAlign: "center" }}>You can switch tabs or close this panel. Charging a new roast stops cooling.</div>
        </>
      ) : (
        <>
          <button
            type="button"
            className="btn-cta"
            style={{ height: 52, fontSize: 16 }}
            disabled={!s.canCoolDown}
            onClick={() => (s.phase === "roasting" && settings.askDuringRoast ? setAsking(true) : start())}
          >
            Cool down machine
          </button>
          <div className="xs muted" style={{ textAlign: "center", lineHeight: 1.45 }}>
            {!connected
              ? "Connect the roaster to cool it down."
              : !s.canCoolDown
                ? `The machine is already cool (below ${finish}).`
                : `Heat goes to 0 now. Air and Drum slow down gradually as the drum cools, and everything stops at ${finish}.`}
          </div>
          <div className="stat stack" style={{ gap: 6 }}>
            <div className="between">
              <span className="small muted" style={{ fontWeight: 600 }}>What happens</span>
              <button type="button" className="text-link xs" onClick={() => goToSettings("machine-cooldown")}>Edit in Settings</button>
            </div>
            <div className="cd-plan">
              <b style={{ color: COLOURS.heat }}>Heat</b><span>0% straight away</span>
              <b style={{ color: COLOURS.air }}>Air</b><span>{plan(settings.airStart, settings.airMin)}</span>
              <b style={{ color: COLOURS.drum }}>Drum</b><span>{plan(drum, settings.drumMin)}</span>
            </div>
          </div>
        </>
      )}

      <div className="divider" />
      <div className="row">
        <button type="button" className="btn-ghost" style={{ flex: 1 }} onClick={() => void send({ type: "reconnect" })}>Reconnect</button>
        <button type="button" className="btn-ghost" style={{ flex: 1 }} onClick={() => goToSettings("machine")}>Machine settings</button>
      </div>

      {asking && <ConfirmCooling onAnswer={answer} />}
    </div>
  );
}

function ConfirmCooling({ onAnswer }: { onAnswer: (cool: boolean) => void }) {
  const primary = useRef<HTMLButtonElement>(null);
  // Runs after the dialog has opened, which would otherwise focus the first button.
  useEffect(() => primary.current?.focus(), []);
  return (
    <Dialog alert title="Cool down during this roast?" onClose={() => onAnswer(false)}>
      <p className="muted" style={{ marginTop: 0 }}>The heat goes to 0 now, so the beans stop roasting. The roast keeps recording until you press Drop.</p>
      <div className="row" style={{ justifyContent: "flex-end" }}>
        <button type="button" className="btn on-s2" onClick={() => onAnswer(false)}>Keep roasting</button>
        <button ref={primary} type="button" className="btn" style={{ background: "var(--cta)", color: "var(--oncta)" }} onClick={() => onAnswer(true)}>Cool down</button>
      </div>
    </Dialog>
  );
}
