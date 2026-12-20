// The development block, the phase strip and the shading, as they follow what Rust sends.
import { render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { describe, expect, it } from "vitest";
import type { Phases } from "../ipc/bindings/Phases";
import { elapsed, phaseText, sharePct } from "../lib/format";
import { Roast } from "../screens/Roast";
import { appState, arrange, noPhases } from "./fixtures";

const show = () => render(<MemoryRouter><Roast /></MemoryRouter>);

/** What Rust sends for a roast with dry end at 4:17 and first crack at 8:00, `now` seconds in. */
function phasesAt(now: number, opts: { fc?: number; dropped?: boolean } = {}): Phases {
  const dry = 257;
  const total = now;
  const share = (s: number | null) => (s == null ? null : (s / total) * 100);
  const fc = opts.fc;
  const development = fc == null ? null : total - fc;
  const maillard = (fc ?? total) - dry;
  return {
    total,
    finished: !!opts.dropped,
    current: fc != null ? "development" : "maillard",
    drying: dry,
    maillard,
    development,
    dryingShare: share(dry),
    maillardShare: share(maillard),
    developmentShare: share(development),
    dtr: development == null ? null : development / total,
  };
}

const marks = (opts: { fc?: number; drop?: number }) => [
  { type: "charge", t: 0, bt: 200 },
  { type: "dry_end", t: 257, bt: 150 },
  ...(opts.fc == null ? [] : [{ type: "fc_start", t: opts.fc, bt: 196 }]),
  ...(opts.drop == null ? [] : [{ type: "drop", t: opts.drop, bt: 208 }]),
] as never[];

const roasting = (t: number, opts: { fc?: number; drop?: number } = {}) =>
  appState({
    phase: opts.drop == null ? "roasting" : "cooling",
    t,
    coolingS: 12,
    events: marks(opts),
    phases: phasesAt(t, { fc: opts.fc, dropped: opts.drop != null }),
  });

const block = () => screen.getByRole("group", { name: /^Development/ });
const strip = () => screen.getByRole("group", { name: "Roast phases" });

describe("development time on the Roast screen", () => {
  it("shows development next to the timer, and the same numbers in the strip (§6.1)", () => {
    arrange(roasting(552, { fc: 480 }));
    show();
    expect(block().getAttribute("aria-label")).toBe("Development 1:12, 13.0 percent of the roast");
    expect(within(block()).getByText("1:12")).toBeTruthy();
    expect(within(block()).getByText("13.0%")).toBeTruthy();
    expect(strip().textContent).toContain("Development 1:12 13.0%");
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("9:12");
  });

  it("says development has not started before first crack, and shades nothing (§6.2)", () => {
    arrange(roasting(440));
    const view = show();
    expect(block().getAttribute("aria-label")).toBe("Development not started");
    expect(within(block()).getByText("0:00")).toBeTruthy();
    expect(within(block()).getByText("starts at first crack")).toBeTruthy();
    expect(strip().textContent).toContain("Development —");
    expect(view.container.querySelector("[data-development]")).toBeNull();
  });

  it("freezes at the drop: 2:00 and 20.0 % (§6.4)", () => {
    arrange(roasting(600, { fc: 480, drop: 600 }));
    show();
    expect(block().getAttribute("aria-label")).toBe("Development 2:00, 20.0 percent of the roast");
    expect(strip().textContent).toContain("Development 2:00 20.0%");
    expect(screen.getByText(/^Dropped · 10:00/)).toBeTruthy();
  });

  it("gives Drying and Maillard whole percents and times as m:ss (§6.5)", () => {
    arrange(roasting(552, { fc: 480 }));
    show();
    expect(strip().textContent).toContain("Drying 4:17 47%");
    expect(strip().textContent).toContain("Maillard 3:43 40%");
  });

  it("hides the block before charge, and names the phase in the status line", () => {
    arrange(appState({ phase: "preheating" }));
    const view = show();
    expect(screen.queryByRole("group", { name: /^Development/ })).toBeNull();
    view.unmount();

    arrange(roasting(300));
    show();
    expect(screen.getByText("Roasting · Maillard")).toBeTruthy();
  });

  it("has no target and nothing to judge the share by (§6.10)", () => {
    arrange(roasting(552, { fc: 480 }));
    show();
    expect(within(block()).queryByText(/target|ideal|too/i)).toBeNull();
    // No colour that judges the number: the values keep the text colour.
    expect(block().querySelectorAll("[style*=color]").length).toBe(0);
    expect(screen.getAllByRole("button", { name: /^Drop/ }).length).toBeGreaterThan(0);
  });

  it("shades from first crack to now, behind the curves, and labels it only when wide enough (§6.7)", () => {
    arrange(roasting(552, { fc: 480 }));
    const view = show();
    const area = view.container.querySelector("[data-development]")!;
    expect(area.querySelector("rect")).toBeTruthy();
    expect(area.textContent).toBe("1:12 · 13.0%");
    // Behind the curves: before them in the drawing.
    const all = [...view.container.querySelectorAll("svg.chart *")];
    expect(all.indexOf(area)).toBeLessThan(all.indexOf(view.container.querySelector("[data-series=bt]")!));
    expect(view.container.querySelector("[data-event=fc_start] text")?.textContent).toBe("First crack 8:00 · 196°");
    view.unmount();

    arrange(roasting(552, { fc: 540 }));
    const narrow = show();
    expect(narrow.container.querySelector("[data-development] rect")).toBeTruthy();
    expect(narrow.container.querySelector("[data-development] text")).toBeNull();
  });
});

describe("phase formats (§3)", () => {
  it("floors the seconds", () => {
    expect(elapsed(72.9)).toBe("1:12");
    expect(elapsed(599.99)).toBe("9:59");
    expect(elapsed(-3)).toBe("0:00");
  });

  it("rounds Drying and Maillard to whole percents and gives Development one decimal", () => {
    expect(sharePct(46.5)).toBe("47%");
    expect(sharePct(13, 1)).toBe("13.0%");
    expect(sharePct(null, 1)).toBe("—");
    expect(phaseText(72, 13, 1)).toBe("1:12 · 13.0%");
    expect(phaseText(null, null)).toBe("—");
  });

  it("is what the empty state shows", () => {
    expect(noPhases.development).toBeNull();
  });
});
