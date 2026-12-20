// The development block beside the roast timer, and the strip of phases above the graph.
// Both only show what Rust worked out (`Phases`): nothing here adds up a roast.
import type { Phases } from "../ipc/bindings/Phases";
import { PHASE_NAMES, elapsed, sharePct } from "../lib/format";

/** Development time and its share of the roast. Keeps its place before first crack. */
export function DevelopmentBlock({ phases }: { phases: Phases }) {
  const { development, developmentShare } = phases;
  const started = development != null;
  return (
    <div
      className="dev"
      role="group"
      aria-label={started ? `Development ${elapsed(development)}, ${(developmentShare ?? 0).toFixed(1)} percent of the roast` : "Development not started"}
    >
      <div className="mlabel dev-label">
        <span className="dot" style={{ width: 7, height: 7, background: "var(--p3)" }} />
        <b>Development</b>
        <span> · time and share of roast</span>
      </div>
      <div className="dev-values">
        {started ? (
          <>
            <span>{elapsed(development)}</span>
            <span>{sharePct(developmentShare, 1)}</span>
          </>
        ) : (
          <>
            <span className="none">0:00</span>
            <span className="hint">starts at first crack</span>
          </>
        )}
      </div>
    </div>
  );
}

const CELLS = [
  ["drying", "--p1", 0],
  ["maillard", "--p2", 0],
  ["development", "--p3", 1],
] as const;

/** One cell per phase: its time and share over a bar. Wider for a longer phase, but never too narrow to read. */
export function PhaseStrip({ phases }: { phases: Phases }) {
  const columns = CELLS.map(([key]) => `${Math.max(150, phases[key] ?? 0)}fr`).join(" ");
  return (
    <div className="phase-strip" role="group" aria-label="Roast phases" style={{ gridTemplateColumns: columns }}>
      {CELLS.map(([key, color, decimals]) => {
        const seconds = phases[key];
        const share = phases[`${key}Share`];
        return (
          <div className="cell" key={key}>
            <div className="txt">
              <span className="muted">{PHASE_NAMES[key]}</span>{" "}
              {seconds == null ? (
                <span className="muted">—</span>
              ) : (
                <>
                  <b style={key === "development" ? { color: "var(--p3)" } : undefined}>{elapsed(seconds)}</b> <b>{sharePct(share, decimals)}</b>
                </>
              )}
            </div>
            <div className="bar" style={{ background: seconds == null ? "var(--s2)" : `var(${color})` }} />
          </div>
        );
      })}
    </div>
  );
}
