// The one header every tab shares, and the tabs under it. A tab is created the first time it is
// opened and never unmounted after that, so switching is instant and nothing typed is lost. The
// roast itself runs in Rust and does not care which tab is showing.
import { useEffect, useState } from "react";
import { Link, useLocation, useNavigate } from "react-router";
import { ViewActive } from "../lib/view";
import { EVENTS, clock, roastStage, temp } from "../lib/format";
import { Automations } from "../screens/Automations";
import { Help } from "../screens/Help";
import { History } from "../screens/History";
import { Roast } from "../screens/Roast";
import { Settings } from "../screens/Settings";
import { send, useStore } from "../store";

const TABS = [
  { path: "/", name: "Roast", view: Roast },
  { path: "/automations", name: "Automations", view: Automations },
  { path: "/history", name: "History", view: History },
  { path: "/settings", name: "Settings", view: Settings },
  { path: "/help", name: "Help", view: Help },
];

/**
 * For a button that marks the roast from another tab. Space means "next stage" on the Roast tab
 * and nothing elsewhere, so it must not press this even while it has focus, and a click must not
 * leave the focus here. Enter still works.
 */
const noSpace = {
  onMouseDown: (e: React.MouseEvent) => e.preventDefault(),
  onKeyDown: (e: React.KeyboardEvent) => e.key === " " && e.preventDefault(),
  onKeyUp: (e: React.KeyboardEvent) => e.key === " " && e.preventDefault(),
};

/** What is going on away from the Roast tab, and the button for the next step. */
function LivePill({ away }: { away: boolean }) {
  const s = useStore((st) => st.state!.session);
  const settings = useStore((st) => st.library!.settings);
  const navigate = useNavigate();
  const unit = settings.unit;
  const stage = s.phase === "roasting" ? roastStage(s.events) : s.phase === "preheating" ? "Preheating" : s.phase === "cooling" ? "Cooling" : "";

  return (
    <>
      {/* Says when the stage changes. Reading out the ticking timer would never stop. */}
      <span className="sr-only" aria-live="polite">{stage}</span>
      {away && s.phase !== "idle" && (
        <div className="live" role="group" aria-label="Live roast">
          <button type="button" className="go" onClick={() => navigate("/")}>
            <span className="dot" style={{ width: 8, height: 8, background: s.phase === "preheating" ? "var(--warm)" : s.phase === "cooling" ? "var(--et)" : "var(--danger)" }} />
            {s.phase === "preheating" && (
              <>
                <span>Preheating</span>
                <span className="muted">{temp(s.bt, unit, 0)} → {temp(s.preheat?.target ?? settings.preheat.target, unit, 0)}</span>
              </>
            )}
            {s.phase === "roasting" && (
              <>
                <span className="time">{clock(s.t)}</span>
                <span className="muted">{stage} · {temp(s.bt, unit)}</span>
              </>
            )}
            {s.phase === "cooling" && (
              <>
                <span>Cooling</span>
                <span className="muted">{clock(s.coolingS)} · not saved yet</span>
              </>
            )}
          </button>
          {/* The same step the big button on the Roast tab would take. */}
          {s.phase === "preheating" && <button type="button" className="next" {...noSpace} onClick={() => void send({ type: "charge" })}>Charge</button>}
          {s.phase === "roasting" && <button type="button" className="next" {...noSpace} onClick={() => void send({ type: "next_stage" })}>{EVENTS[s.nextStage ?? "drop"]}</button>}
        </div>
      )}
    </>
  );
}

function Header({ active }: { active: string }) {
  const state = useStore((s) => s.state)!;
  const library = useStore((s) => s.library)!;
  const machine = library.machines.find((m) => m.id === library.settings.machine?.id);
  const dot = state.connection === "connected" ? "var(--on)" : state.connection === "disconnected" ? "var(--danger)" : "var(--warm)";
  const busy = state.session.phase !== "idle";

  return (
    <header className="app-header">
      <span className="brand">CalderaOS</span>
      <nav className="tabs" aria-label="Main">
        {TABS.map((t, i) => (
          <Link key={t.path} to={t.path} className="tab" aria-current={t.path === active ? "page" : undefined} title={`${t.name} (Ctrl/⌘+${i + 1})`}>
            {t.name}
            {t.path === "/" && busy && <span className="dot live-dot" aria-hidden="true" />}
          </Link>
        ))}
      </nav>
      <span className="grow" />
      <LivePill away={active !== "/"} />
      {state.simulated && <span className="badge">Simulated roaster</span>}
      <span className="machine" title={state.endpoint ?? undefined}>
        <span className="dot" style={{ background: dot }} />
        {machine?.name ?? "Roaster"}
        <span className="sr-only">: {state.connection}</span>
      </span>
    </header>
  );
}

export function Shell() {
  const { pathname } = useLocation();
  const navigate = useNavigate();
  const known = TABS.some((t) => t.path === pathname);
  const active = known ? pathname : "/";
  const [opened, setOpened] = useState([active]);
  if (!opened.includes(active)) setOpened([...opened, active]);

  useEffect(() => {
    if (!known) navigate("/", { replace: true });
  }, [known, navigate]);

  // Ctrl/⌘ + 1–5, from anywhere.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey) return;
      const tab = TABS[Number(e.key) - 1];
      if (!tab) return;
      e.preventDefault();
      navigate(tab.path);
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [navigate]);

  // A field on the tab being left must not go on taking the keys, Space above all.
  useEffect(() => {
    const focused = document.activeElement;
    if (focused instanceof HTMLElement && focused.closest("[data-view]:not([data-active])")) focused.blur();
  }, [active]);

  return (
    <div className="shell">
      <Header active={active} />
      <div className="views">
        {TABS.filter((t) => opened.includes(t.path)).map((t) => (
          // Hidden rather than removed from layout, so each tab keeps its scroll position.
          <div key={t.path} className="view" data-view={t.name} data-active={t.path === active || undefined} style={{ visibility: t.path === active ? undefined : "hidden" }}>
            <ViewActive.Provider value={t.path === active}>
              <t.view />
            </ViewActive.Provider>
          </div>
        ))}
      </div>
    </div>
  );
}
