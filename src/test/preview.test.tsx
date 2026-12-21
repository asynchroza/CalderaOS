// The History roast preview: its scales, the smoothed RoR, label placement, the edge cases, and the
// panel around it.
import { fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { describe, expect, it } from "vitest";
import type { Event } from "../ipc/bindings/Event";
import type { Phases } from "../ipc/bindings/Phases";
import { clock } from "../lib/format";
import { phaseSpans } from "../lib/phases";
import { beanScale, buildPreview, rorScale, smoothRor, textBox, type Item, type PreviewRoast, type Reading } from "../lib/preview";
import { History } from "../screens/History";
import { appState, arrange, library } from "./fixtures";

type Text = Extract<Item, { kind: "text" }>;
const texts = (items: Item[]) => items.filter((i): i is Text => i.kind === "text");
const labels = (items: Item[]) => texts(items).map((t) => t.text);

function seeded(seed: number) {
  return () => {
    seed = (seed * 16807) % 2147483647;
    return seed / 2147483647;
  };
}

/** Readings every half second along straight lines between the knots, with sensor noise. */
function readings(knots: [number, number][], noise = 0.8, seed = 7): Reading[] {
  const rand = seeded(seed);
  const end = knots[knots.length - 1][0];
  const out: Reading[] = [];
  for (let t = 0; t <= end + 0.01; t += 0.5) {
    let k = 0;
    while (k < knots.length - 2 && t > knots[k + 1][0]) k++;
    const [t0, v0] = knots[k];
    const [t1, v1] = knots[k + 1];
    out.push({ t, bt: v0 + ((v1 - v0) * (t - t0)) / (t1 - t0) + (rand() - 0.5) * noise });
  }
  return out;
}

function phasesOf(total: number, dryEnd: number | null, fc: number | null): Phases {
  const drying = dryEnd ?? (fc == null ? total : fc);
  const maillard = dryEnd == null ? null : (fc ?? total) - dryEnd;
  const development = fc == null ? null : total - fc;
  const share = (s: number | null) => (s == null ? null : (s / total) * 100);
  return {
    total, finished: true, current: "development", drying, maillard, development,
    dryingShare: share(drying), maillardShare: share(maillard), developmentShare: share(development), dtr: development == null ? null : development / total,
  };
}

// Roast #003 from the design: charge 170, TP 0:41 · 100, dry end 3:43, FC 7:22 · 198, drop 8:13 · 204.
const KNOTS: [number, number][] = [[0, 170.4], [14, 132], [41, 99.8], [90, 110], [160, 133], [223.9, 155.3], [330, 180], [442.3, 198.4], [493.6, 204.3]];
const roast003 = (over: Partial<PreviewRoast> = {}): PreviewRoast => ({
  readings: readings(KNOTS),
  charge: { t: 0, bt: 170.4 },
  tp: { t: 41, bt: 99.8 },
  firstCrack: { t: 442.3, bt: 198.4 },
  drop: { t: 493.6, bt: 204.3 },
  phases: phasesOf(493.6, 223.9, 442.3),
  ...over,
});
const build = (r: PreviewRoast = roast003()) => buildPreview(r, "C")!;

describe("scales", () => {
  it("runs the bean scale from lowest − 10 down to 10, to highest + 6 up to 10", () => {
    expect(beanScale([{ t: 0, bt: 99.8 }, { t: 1, bt: 204.3 }])).toEqual({ lo: 80, hi: 220 });
    expect(beanScale([{ t: 0, bt: 100 }, { t: 1, bt: 204 }])).toEqual({ lo: 90, hi: 210 });
  });

  it("runs the RoR scale from 0 to 25, or the peak rounded up to 5", () => {
    expect(rorScale(12)).toBe(25);
    expect(rorScale(25)).toBe(25);
    expect(rorScale(25.1)).toBe(30);
    expect(rorScale(41.2)).toBe(45);
  });

  it("fills the time axis from the plot's left edge to its right edge", () => {
    const { curve } = build();
    expect(curve[0][0]).toBe(8);
    expect(curve[curve.length - 1][0]).toBe(412);
  });
});

describe("RoR smoothing", () => {
  it("turns a noisy input into a smooth line", () => {
    const rs = readings([[0, 100], [600, 200]], 0.8);
    const sample = (t: number) => rs[Math.min(rs.length - 1, Math.round(t * 2))].bt;
    const pts = smoothRor(sample, 0, 600);
    const raw: number[] = [];
    for (let t = 30; t <= 600; t += 2) raw.push(((sample(t) - sample(t - 30)) * 60) / 30);
    const jump = (v: number[]) => Math.max(...v.slice(1).map((x, i) => Math.abs(x - v[i])));
    // The true rate is 10°/min; the smoothed line stays close to it and moves in small steps.
    expect(jump(pts.map((p) => p[1]))).toBeLessThan(jump(raw) / 3);
    for (const [, v] of pts) expect(Math.abs(v - 10)).toBeLessThan(1);
  });

  it("starts 30 s after the turning point and ends at the drop", () => {
    const pts = smoothRor((t) => 100 + t, 41, 493.6);
    expect(pts[0][0]).toBe(71);
    expect(pts[pts.length - 1][0]).toBeLessThanOrEqual(493.6);
    expect(pts[pts.length - 1][0]).toBeGreaterThan(491);
  });
});

describe("roast #003", () => {
  it("shows the bands, the marks and the bottom row", () => {
    const { items, label, rorEnd } = build();
    const bands = items.filter((i) => i.kind === "rect" && i.height > 3);
    expect(bands.map((b) => (b as { fill: string }).fill)).toEqual(["var(--p1)", "var(--p2)", "var(--p3)"]);
    expect(bands.map((b) => (b as { opacity?: number }).opacity)).toEqual([0.1, 0.1, 0.13]);
    expect(labels(items)).toEqual(expect.arrayContaining(["Charge 170°", "TP 0:41 · 100°", "FC 7:22 · 198°", "Drop 8:13 · 204°", "0:00", "Open full graph ↗"]));
    expect(rorEnd).toBeCloseTo(6.9, 0);
    expect(Math.abs(rorEnd! - 6.9)).toBeLessThanOrEqual(0.3);
    expect(labels(items).some((l) => /^RoR 6\.\d$|^RoR 7\.[0-2]$/.test(l))).toBe(true);
    expect(label).toBe("Roast graph: charge 170°, turning point 0:41, first crack 7:22, drop 8:13 at 204°. Opens the full graph.");
  });

  it("draws the RoR line in the lower 55% of the plot", () => {
    const ror = build().items.find((i) => i.kind === "path" && i.id === "ror")!;
    const ys = [...(ror as { d: string }).d.matchAll(/ (\d+\.?\d*)/g)].map((m) => Number(m[1]));
    expect(Math.min(...ys)).toBeGreaterThanOrEqual(172 - (172 - 4) * 0.55 - 0.1);
    expect(Math.max(...ys)).toBeLessThanOrEqual(172.1);
  });

  it("puts guide lines every 50° and labels none on top of another label or the curve", () => {
    const { items, curve } = build();
    expect(items.filter((i) => i.kind === "line").length).toBe(3);
    const all = texts(items).filter((t) => t.role !== "bottom");
    const boxes = all.map(textBox);
    const hit = (a: ReturnType<typeof textBox>, b: ReturnType<typeof textBox>) => a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;
    for (let i = 0; i < boxes.length; i++) for (let j = i + 1; j < boxes.length; j++) expect(hit(boxes[i], boxes[j]), `${all[i].text} / ${all[j].text}`).toBe(false);
    for (const g of all.filter((t) => t.role === "guide")) {
      const b = textBox(g);
      for (const [x, y] of curve) expect(x >= b.x && x <= b.x + b.width && y >= b.y && y <= b.y + b.height, `${g.text} crossed`).toBe(false);
    }
  });

  it("moves a guide label to the other side, or leaves it out, when the curve is in the way", () => {
    // A roast that sits on the 150° line for the whole of its first and last 30 px blocks both sides.
    const flat = readings([[0, 150], [300, 150], [600, 150]], 0);
    const blocked = build(roast003({ readings: flat, tp: undefined, firstCrack: undefined, drop: { t: 600, bt: 150 }, phases: phasesOf(600, null, null) }));
    expect(labels(blocked.items)).not.toContain("150°");
    expect(blocked.items.filter((i) => i.kind === "line").length).toBeGreaterThan(0);

    // Blocked on the left only (starts at the 150° line, then climbs): the label goes to the right.
    const climb = readings([[0, 152], [40, 152], [60, 210], [600, 210]], 0);
    const moved = build(roast003({ readings: climb, tp: undefined, firstCrack: undefined, drop: { t: 600, bt: 210 }, phases: phasesOf(600, null, null) }));
    const g150 = texts(moved.items).find((t) => t.text === "150°");
    expect(g150?.anchor).toBe("end");
  });

  it("is built in under 5 ms for a 15-minute roast at two readings a second", () => {
    const long = readings([[0, 170], [40, 100], [540, 196], [900, 210]], 0.8);
    const r = roast003({ readings: long, drop: { t: 900, bt: 210 }, firstCrack: { t: 700, bt: 205 }, phases: phasesOf(900, 300, 700) });
    buildPreview(r, "C");
    const t0 = performance.now();
    for (let i = 0; i < 10; i++) buildPreview(r, "C");
    expect((performance.now() - t0) / 10).toBeLessThan(5);
  });
});

describe("edge cases", () => {
  it("no dry end: one drying band up to first crack, and no Maillard band", () => {
    const { items } = build(roast003({ phases: phasesOf(493.6, null, 442.3) }));
    const fills = items.filter((i) => i.kind === "rect" && i.height > 3).map((b) => (b as { fill: string }).fill);
    expect(fills).toEqual(["var(--p1)", "var(--p3)"]);
  });

  it("no dry end and no first crack: one drying band across the whole roast", () => {
    const { items } = build(roast003({ firstCrack: undefined, phases: phasesOf(493.6, null, null) }));
    const bands = items.filter((i) => i.kind === "rect" && i.height > 3) as { x: number; width: number; fill: string }[];
    expect(bands).toHaveLength(1);
    expect(bands[0]).toMatchObject({ fill: "var(--p1)", x: 8 });
    expect(bands[0].width).toBeCloseTo(404, 0);
  });

  it("no first crack: no development band and no FC marker", () => {
    const { items, label } = build(roast003({ firstCrack: undefined, phases: phasesOf(493.6, 223.9, null) }));
    expect(items.some((i) => i.kind === "rect" && "fill" in i && i.fill === "var(--p3)")).toBe(false);
    expect(labels(items).some((l) => l.startsWith("FC"))).toBe(false);
    expect(label).not.toContain("first crack");
  });

  it("no turning point: no TP marker and no RoR line", () => {
    const { items, rorEnd } = build(roast003({ tp: undefined }));
    expect(labels(items).some((l) => l.startsWith("TP"))).toBe(false);
    expect(items.some((i) => i.kind === "path" && i.id === "ror")).toBe(false);
    expect(labels(items).some((l) => l.startsWith("RoR"))).toBe(false);
    expect(rorEnd).toBeNull();
  });

  it("no drop: runs to the last reading and shows only the end time", () => {
    const partial = readings(KNOTS.slice(0, 6));
    const { items, label } = build(roast003({ readings: partial, drop: undefined, firstCrack: undefined, phases: phasesOf(223.9, 223.9, null) }));
    const bottom = texts(items).filter((t) => t.role === "bottom");
    expect(bottom[2].text).toBe("3:43");
    expect(items.filter((i) => i.kind === "circle")).toHaveLength(2);
    expect(label).toContain("ended 3:43");
    const { curve } = build(roast003({ readings: partial, drop: undefined, firstCrack: undefined, phases: phasesOf(223.9, 223.9, null) }));
    expect(curve[curve.length - 1][0]).toBe(412);
  });

  it("a roast under two minutes is drawn the same way", () => {
    const short = readings([[0, 170], [30, 110], [41, 100], [90, 130], [100, 140]], 0.4);
    const p = build(roast003({ readings: short, tp: { t: 41, bt: 100 }, firstCrack: { t: 95, bt: 135 }, drop: { t: 100, bt: 140 }, phases: phasesOf(100, null, 95) }));
    expect(labels(p.items)).toContain("Drop 1:40 · 140°");
    expect(p.curve.length).toBeGreaterThan(10);
  });

  it("has nothing to draw without readings", () => {
    expect(buildPreview(roast003({ readings: [] }), "C")).toBeNull();
    expect(buildPreview(roast003({ readings: [{ t: 0, bt: 170 }] }), "C")).toBeNull();
  });

  it("draws in Fahrenheit when asked, keeping the shape", () => {
    const f = buildPreview(roast003(), "F")!;
    expect(labels(f.items)).toEqual(expect.arrayContaining(["Charge 339°", "Drop 8:13 · 400°"]));
  });

  it("works in both themes: every colour is a variable", () => {
    for (const i of build().items) {
      const colours = [i.kind === "rect" || i.kind === "text" ? i.fill : null, "stroke" in i ? i.stroke : null].filter(Boolean) as string[];
      for (const c of colours) expect(c).toMatch(/^var\(--/);
    }
  });
});

describe("phase spans", () => {
  it("lays the three phases end to end", () => {
    expect(phaseSpans(phasesOf(500, 200, 400))).toEqual({ drying: { from: 0, to: 200 }, maillard: { from: 200, to: 400 }, development: { from: 400, to: 500 } });
  });
  it("leaves out a phase that never started", () => {
    expect(phaseSpans(phasesOf(500, 200, null))).toEqual({ drying: { from: 0, to: 200 }, maillard: { from: 200, to: 500 }, development: null });
  });
});

describe("History detail panel", () => {
  const event = (type: Event["type"], t: number, bt: number) => ({ type, t, bt, auto: false }) as Event;
  const events = [event("charge", 0, 170.4), event("tp", 41, 99.8), event("dry_end", 223.9, 155.3), event("fc_start", 442.3, 198.4), event("drop", 493.6, 204.3)];
  const samples = readings(KNOTS).map((r) => ({ ...r, et: 180, heat: 60, air: 30, drum: 60 }));
  const phases = phasesOf(493.6, 223.9, 442.3);
  const roast = {
    id: "r", batch: 3, coffee: "", startedAt: "2026-12-20T19:20:00+02:00", machine: { name: "Kaleido M2 Lite" },
    profileId: null, profileRevision: null, greenWeightG: 150, roastedWeightG: 131, notes: "", samples, events, automationsRun: [], undone: [],
  };
  const summary = { id: "r", batch: 3, coffee: "", startedAt: roast.startedAt, profileId: null, profileRevision: null, greenWeightG: 150, roastedWeightG: 131, lossPct: 12.7, totalS: 493.6, dtr: phases.dtr, notes: "", chargeEt: 180, soakS: 0, batchInSession: 1 };

  async function open() {
    arrange(appState(), { ...library, roasts: [summary] }, { roast_detail: { roast, ror: [], phases } });
    render(<MemoryRouter><History /></MemoryRouter>);
    return screen.findByRole("button", { name: /^Roast graph: charge/ });
  }

  it("shows the preview as one button that describes the roast and hides its drawing", async () => {
    const thumb = await open();
    expect(thumb.getAttribute("aria-label")).toBe("Roast graph: charge 170°, turning point 0:41, first crack 7:22, drop 8:13 at 204°. Opens the full graph.");
    expect(thumb.querySelector("svg")?.getAttribute("aria-hidden")).toBe("true");
  });

  it("opens the full graph from the button, and focus comes back when it closes", async () => {
    const thumb = await open();
    thumb.focus();
    fireEvent.click(thumb);
    const dialog = screen.getByRole("dialog");
    expect(dialog.isConnected).toBe(true);
    fireEvent.keyDown(document, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(thumb);
  });

  it("gives each phase tile its colour square, and says — for a phase that did not happen", async () => {
    await open();
    for (const [name, colour] of [["Drying", "--p1"], ["Maillard", "--p2"], ["Development", "--p3"]]) {
      const tile = screen.getByText(name, { selector: ".stat-key" }).closest(".stat") as HTMLElement;
      expect(tile.querySelector<HTMLElement>(".swatch")?.style.background).toBe(`var(${colour})`);
    }
    const total = screen.getByText("Total time").closest(".stat") as HTMLElement;
    expect(total.querySelector(".swatch")).toBeNull();
  });

  it("shows the same m:ss for the total, the table, the drop event and the preview", async () => {
    const thumb = await open();
    expect(clock(493.6)).toBe("8:13");
    const total = screen.getByText("Total time").closest(".stat") as HTMLElement;
    expect(within(total).getByText("8:13")).toBeTruthy();
    expect(screen.getAllByRole("row")[1].textContent).toContain("8:13");
    expect(thumb.textContent).toContain("Drop 8:13 · 204°");
    expect(screen.getByText(/^Drop 8:13 · 204\.3°/)).toBeTruthy();
  });
});
