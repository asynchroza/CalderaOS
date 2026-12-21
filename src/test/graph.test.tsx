// The History graph dialog: opening, the cursor, and what it reads.
import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import type { Event } from "../ipc/bindings/Event";
import type { Phases } from "../ipc/bindings/Phases";
import { RoastChart } from "../components/RoastChart";
import { axisEnd, describe as describeMoment, resolve } from "../lib/graph";
import { History } from "../screens/History";
import { appState, arrange, calls, library } from "./fixtures";

const event = (type: Event["type"], t: number, bt: number, auto = false) => ({ type, t, bt, auto }) as Event;
const events = [event("charge", 0, 169.5), event("tp", 40, 91.9, true), event("dry_end", 248, 155.1, true), event("fc_start", 431, 189.3), event("drop", 528, 204.9)];
const phases: Phases = {
  total: 528, finished: true, current: "development",
  drying: 248, maillard: 183, development: 97,
  dryingShare: (248 / 528) * 100, maillardShare: (183 / 528) * 100, developmentShare: (97 / 528) * 100, dtr: 97 / 528,
};
// One reading a second, each value recognisable from its time.
const samples = Array.from({ length: 529 }, (_, t) => ({ t, bt: 100 + t / 10, et: 150 + t / 100, heat: t < 431 ? 60 : 45, air: 30, drum: 60, target: 220 }));
const ror = samples.filter((s) => s.t >= 70).map((s) => ({ t: s.t, v: s.t / 100 }));

const roast = {
  id: "r", batch: 1, coffee: "Sheka", startedAt: "2026-12-20T18:29:00+02:00", machine: { name: "Kaleido M2 Lite" },
  profileId: null, profileRevision: null, greenWeightG: 150, roastedWeightG: 131, notes: "", samples, events, automationsRun: [], undone: [],
};
const summary = { id: "r", batch: 1, coffee: "Sheka", startedAt: roast.startedAt, profileId: null, profileRevision: null, greenWeightG: 150, roastedWeightG: 131, lossPct: 12.7, totalS: 528, dtr: 0.18, notes: "", chargeEt: 166.6, soakS: 120, batchInSession: 2 };

/** Where a time sits on the sheet, whose axis ends at 10:00 and which jsdom draws at full size. */
const at = (t: number) => ({ clientX: 40 + (t * 945) / 600, clientY: 100 });

async function openGraph() {
  arrange(appState(), { ...library, roasts: [summary] }, { roast_detail: { roast, ror, phases } });
  render(<MemoryRouter><History /></MemoryRouter>);
  const thumb = await screen.findByRole("button", { name: /^Roast graph: charge/ });
  fireEvent.click(thumb);
  const dialog = screen.getByRole("dialog");
  const graph = dialog.querySelector<SVGSVGElement>(".gd-plot svg")!;
  graph.getBoundingClientRect = () => ({ left: 0, top: 0, width: 1000, height: 580 }) as DOMRect;
  const pill = () => dialog.querySelector("[data-pill]")?.textContent;
  const readout = () => dialog.querySelector(".gd-readout")!.textContent;
  const press = (key: string, shiftKey = false) => fireEvent.keyDown(document, { key, shiftKey });
  return { thumb, dialog, graph, pill, readout, press };
}

describe("cursor maths", () => {
  it("snaps within 6 s of an event, unless the time is exact", () => {
    expect(resolve({ t: 437 }, events)).toMatchObject({ t: 431, event: { type: "fc_start" } });
    expect(resolve({ t: 438 }, events)).toEqual({ t: 438 });
    expect(resolve({ t: 432, exact: true }, events)).toEqual({ t: 432 });
  });

  it("names the moment", () => {
    expect(describeMoment({ t: 333 }, events, phases)).toEqual({ title: "Maillard", context: "1:25 into Maillard" });
    expect(describeMoment({ t: 192 }, events, phases)).toEqual({ title: "Drying", context: "3:12 into drying" });
    expect(describeMoment({ t: 471 }, events, phases)).toEqual({ title: "Development", context: "0:40 into development · DTR 8%" });
    expect(describeMoment(resolve({ ev: "charge" }, events)!, events, phases).context).toBe("Roast starts");
    expect(describeMoment(resolve({ ev: "drop" }, events)!, events, phases).context).toBe("Total 8:48 · development 1:37 · DTR 18.4%");
    expect(describeMoment(resolve({ ev: "tp" }, events)!, events, phases).title).toBe("Turning point · auto");
  });

  it("ends the axis on a whole minute, no sooner than 10:00", () => {
    expect(axisEnd(528)).toBe(600);
    expect(axisEnd(605)).toBe(660);
  });
});

describe("History graph dialog", () => {
  it("opens empty, and closes on Esc, × and the scrim with focus back on the small graph", async () => {
    const { thumb, dialog, readout, press } = await openGraph();
    expect(readout()).toContain("Hover the graph to read any moment");
    press("Escape");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(thumb);
    expect(dialog.isConnected).toBe(false);

    fireEvent.click(thumb);
    fireEvent.click(screen.getByRole("button", { name: "Close (Esc)" }));
    expect(screen.queryByRole("dialog")).toBeNull();

    fireEvent.click(thumb);
    const again = screen.getByRole("dialog");
    fireEvent.pointerDown(again);
    fireEvent.click(again);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("reads the recorded values at the second under the pointer", async () => {
    const { dialog, graph, pill, readout } = await openGraph();
    fireEvent.mouseMove(graph, at(333));
    expect(pill()).toBe("5:33");
    expect(readout()).toContain("Maillard1:25 into Maillard");
    expect(readout()).toContain("Bean133.3°Air temp153.3°RoR3.3°/mHeat60%Air30%Drum60%");
    // The label under the pill makes way for it.
    expect(dialog.querySelector('[data-minute="6"]')).toBeNull();
    expect(dialog.querySelector('[data-minute="5"]')).toBeTruthy();
    fireEvent.mouseLeave(graph);
    expect(pill()).toBeUndefined();
  });

  it("snaps to an event and highlights its row and marker", async () => {
    const { dialog, graph, pill, readout } = await openGraph();
    fireEvent.mouseMove(graph, at(435));
    expect(pill()).toBe("7:11");
    expect(readout()).toContain("First crack");
    expect(dialog.querySelector(".gd-event.on")!.textContent).toContain("First crack");
    expect(dialog.querySelector('.gd-plot [data-event="fc_start"]')!.getAttribute("r")).toBe("6.5");
    fireEvent.mouseEnter(dialog.querySelectorAll(".gd-event")[2]);
    expect(pill()).toBe("4:08");
  });

  it("pins on click and steps from there without snapping back", async () => {
    const { dialog, graph, pill, press } = await openGraph();
    fireEvent.click(graph, at(429));
    expect(dialog.textContent).toContain("pinned · click to release");
    fireEvent.mouseMove(graph, at(100));
    expect(pill()).toBe("7:11");
    press("ArrowRight", true);
    press("ArrowRight");
    expect(pill()).toBe("7:22");
    press("ArrowLeft", true);
    press("ArrowLeft");
    expect(pill()).toBe("7:11");
    press("ArrowRight");
    expect(pill()).toBe("7:12");
    fireEvent.click(graph, at(100));
    expect(dialog.textContent).not.toContain("pinned · click to release");
  });

  it("starts the keyboard at 0:00", async () => {
    const { pill, press } = await openGraph();
    press("ArrowRight");
    expect(pill()).toBe("0:01");
  });

  it("hides a line with its dot and value, and remembers the choice", async () => {
    const { thumb, dialog, graph, readout, press } = await openGraph();
    fireEvent.mouseMove(graph, at(333));
    fireEvent.click(screen.getByRole("button", { name: "Controls" }));
    fireEvent.click(screen.getByRole("button", { name: "RoR" }));
    expect(dialog.querySelector("[data-lane]")).toBeNull();
    expect(dialog.querySelector('.gd-plot [data-series="ror"]')).toBeNull();
    expect(dialog.querySelector('[data-dot="ror"]')).toBeNull();
    expect(dialog.querySelector('[data-dot="heat"]')).toBeNull();
    expect(readout()).not.toMatch(/RoR|Heat|Drum/);
    press("Escape");
    fireEvent.click(thumb);
    expect(screen.getByRole("button", { name: "RoR" }).getAttribute("aria-pressed")).toBe("false");
  });

  it("takes the shape of the space it is given", async () => {
    const width = vi.spyOn(Element.prototype, "clientWidth", "get").mockReturnValue(800);
    const tall = vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(600);
    const { dialog, graph } = await openGraph();
    expect(graph.getAttribute("viewBox")).toBe("0 0 1000 750");
    // The plot grew, so what is under it moved down by the same amount.
    expect(dialog.querySelector('.gd-plot [data-minute="0"]')!.getAttribute("y")).toBe("738");
    width.mockRestore();
    tall.mockRestore();
  });

  it("still moves the turning point", async () => {
    await openGraph();
    fireEvent.click(screen.getAllByRole("button", { name: /1 second later/ }).at(-1)!);
    expect(calls("update_roast")[0]).toMatchObject({ id: "r", tp_t: 41 });
  });
});

describe("roast chart cursor", () => {
  /** Where a time sits on the chart, whose axis ends at 12:00 and which jsdom draws at full size. */
  const over = (t: number) => ({ clientX: 40 + (t * 945) / 720, clientY: 100 });

  function chart() {
    const view = render(<RoastChart label="Roast curves" unit="C" samples={samples} events={events} ror={ror} />);
    const svg = view.container.querySelector("svg")!;
    svg.getBoundingClientRect = () => ({ left: 0, top: 0, width: 1000, height: 500 }) as DOMRect;
    const area = svg.querySelector("[data-hover]")!;
    const pill = () => svg.querySelector("[data-pill]")?.textContent;
    return { svg, area, pill };
  }

  it("shows the time under the pointer until it leaves", () => {
    const { svg, area, pill } = chart();
    expect(pill()).toBeUndefined();
    fireEvent.mouseMove(area, over(333));
    expect(pill()).toBe("5:33");
    expect(svg.querySelectorAll("[data-dot]")).toHaveLength(3);
    fireEvent.mouseLeave(area);
    expect(pill()).toBeUndefined();
  });

  it("snaps to an event such as first crack", () => {
    const { area, pill } = chart();
    fireEvent.mouseMove(area, over(435));
    expect(pill()).toBe("7:11");
  });

  it("reads past the last reading, with nothing to mark there", () => {
    const { svg, area, pill } = chart();
    fireEvent.mouseMove(area, over(660));
    expect(pill()).toBe("11:00");
    expect(svg.querySelector("[data-dot]")).toBeNull();
  });

  it("labels every minute, leaving out the one under the pill", () => {
    const { svg, area } = chart();
    expect(svg.querySelectorAll("[data-minute]")).toHaveLength(13);
    fireEvent.mouseMove(area, over(300));
    expect(svg.querySelector('[data-minute="5"]')).toBeNull();
    expect(svg.querySelectorAll("[data-minute]")).toHaveLength(12);
  });
});
