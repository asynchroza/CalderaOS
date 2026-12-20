// The machine pill, its panel and the cool down settings. Rust runs the cool down itself.
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { describe, expect, it } from "vitest";
import type { SessionView } from "../ipc/bindings/SessionView";
import { Shell } from "../components/Shell";
import { useStore } from "../store";
import { appState, arrange, calls, intents, library, settings } from "./fixtures";

const hot: Partial<SessionView> = { bt: 193, et: 211, hot: true, canCoolDown: true, controls: { heat: 0, air: 20, drum: 60, target: 200, cooling: 0 } };
const run = { startC: 211, finishC: 50, progress: 0.25, etaS: 323, stalled: false };
const show = async (session: Partial<SessionView> = hot, lib = library) => {
  arrange(appState(session), lib);
  render(<MemoryRouter><Shell /></MemoryRouter>);
  await act(async () => {});
};
const pill = () => screen.getByRole("button", { name: /^Kaleido M2 Lite/ });
const open = () => fireEvent.click(pill());
const panel = () => within(screen.getByRole("dialog", { name: "Machine" }));
const button = (name: string) => panel().getByRole("button", { name });

describe("Machine pill", () => {
  it("shows that an idle machine is hot, and stops when it is not", async () => {
    await show();
    expect(pill().getAttribute("aria-label")).toBe("Kaleido M2 Lite, hot, 211 degrees");
    expect(pill().textContent).toContain("211°");
    act(() => useStore.setState({ state: appState({ et: 40 }) }));
    expect(pill().getAttribute("aria-label")).toBe("Kaleido M2 Lite, connected");
    expect(pill().textContent).not.toContain("°");
  });

  it("shows a run and how far along it is", async () => {
    await show({ ...hot, hot: false, et: 193, cooldown: run });
    expect(pill().getAttribute("aria-label")).toBe("Kaleido M2 Lite, cooling, 193 degrees");
    expect(pill().textContent).toBe("Cooling · 193°→ 50°");
    expect(pill().querySelector<HTMLElement>(".fill")!.style.width).toBe("25%");
  });
});

describe("Machine panel", () => {
  it("says what will happen, from the saved settings, and starts at once", async () => {
    await show(hot, { ...library, settings: { ...settings, cooldown: { ...settings.cooldown, airStart: 80, finishC: 45 } } });
    open();
    const text = screen.getByRole("dialog", { name: "Machine" }).textContent;
    expect(text).toContain("80% → eases down to 30% → off at 45°");
    expect(text).toContain("60% → eases down to 20% → off at 45°");
    fireEvent.click(button("Cool down machine"));
    expect(intents()).toEqual([{ type: "start_machine_cooldown" }]);
  });

  it("does not offer to speed up a slow drum", async () => {
    await show({ ...hot, controls: { heat: 0, air: 0, drum: 5, target: 200, cooling: 0 } });
    open();
    expect(screen.getByRole("dialog", { name: "Machine" }).textContent).toContain("5% → eases down to 5%");
  });

  it("cannot cool a machine that is already cool", async () => {
    await show({ et: 40 });
    open();
    expect(button("Cool down machine")).toHaveProperty("disabled", true);
    expect(panel().getByText("The machine is already cool (below 50°).")).toBeTruthy();
  });

  it("asks first during a roast", async () => {
    await show({ ...hot, phase: "roasting", hot: false });
    open();
    fireEvent.click(button("Cool down machine"));
    const ask = () => screen.getByRole("alertdialog", { hidden: true });
    expect(document.activeElement?.textContent).toBe("Cool down");
    fireEvent.click(within(ask()).getByRole("button", { name: "Keep roasting", hidden: true }));
    expect(intents()).toEqual([]);
    expect(document.activeElement).toBe(pill());

    fireEvent.click(button("Cool down machine"));
    // Esc answers the question and leaves the panel open behind it.
    fireEvent.keyDown(ask(), { key: "Escape" });
    expect(screen.queryByRole("alertdialog", { hidden: true })).toBeNull();
    expect(screen.getByRole("dialog", { name: "Machine" })).toBeTruthy();

    fireEvent.click(button("Cool down machine"));
    fireEvent.click(within(ask()).getByRole("button", { name: "Cool down", hidden: true }));
    expect(intents()).toEqual([{ type: "start_machine_cooldown" }]);
  });

  it("does not ask when that is switched off", async () => {
    const lib = { ...library, settings: { ...settings, cooldown: { ...settings.cooldown, askDuringRoast: false } } };
    await show({ ...hot, phase: "roasting", hot: false }, lib);
    open();
    fireEvent.click(button("Cool down machine"));
    expect(intents()).toEqual([{ type: "start_machine_cooldown" }]);
  });

  it("shows the run, stops it, and offers to retry a roaster that is not responding", async () => {
    await show({ ...hot, hot: false, cooldown: run, controls: { heat: 0, air: 92, drum: 56, target: 200, cooling: 0 } });
    open();
    const sheet = screen.getByRole("dialog", { name: "Machine" });
    for (const text of ["about 5:23 left", "Started at 211°", "Done at 50°", "92%", "56%"]) expect(sheet.textContent).toContain(text);
    expect(panel().getByRole("progressbar").getAttribute("aria-valuenow")).toBe("25");
    fireEvent.click(button("Stop cooling"));
    act(() => useStore.setState({ state: appState({ ...hot, cooldown: { ...run, etaS: null, stalled: true } }) }));
    expect(sheet.textContent).toContain("estimating…");
    fireEvent.click(button("Retry"));
    expect(intents()).toEqual([{ type: "stop_machine_cooldown" }, { type: "retry_machine_cooldown" }]);
  });

  it("closes on Esc and gives the focus back to the pill", async () => {
    await show();
    open();
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    expect(screen.queryByRole("dialog", { name: "Machine" })).toBeNull();
    expect(document.activeElement).toBe(pill());
  });

  it("does not charge a roast when Space is pressed in it", async () => {
    await show();
    open();
    fireEvent.keyDown(screen.getByRole("dialog", { name: "Machine" }).firstElementChild!, { key: " ", code: "Space" });
    expect(intents()).toEqual([]);
  });

  it("says on the Roast tab that the machine is cooling", async () => {
    await show({ ...hot, hot: false, cooldown: run, controls: { heat: 0, air: 92, drum: 56, target: 200, cooling: 0 } });
    expect(screen.getByText("Cooling down · Heat off · Air 92% · Drum 56%")).toBeTruthy();
    expect(screen.getByRole("heading", { level: 1, name: "Cooling" })).toBeTruthy();
  });
});

describe("Cool down settings", () => {
  const section = async (change = {}) => {
    await show({}, { ...library, settings: { ...settings, cooldown: { ...settings.cooldown, ...change } } });
    fireEvent.click(screen.getByRole("link", { name: "Settings" }));
    return within(screen.getByRole("region", { name: "Machine cool down" }));
  };
  const saved = () => calls("save_settings").map((c) => c.settings.cooldown);

  it("saves each change straight away", async () => {
    const s = await section();
    fireEvent.click(s.getByRole("button", { name: "Raise finish temperature" }));
    fireEvent.click(s.getByRole("button", { name: "Lower Drum start" }));
    fireEvent.click(s.getByRole("switch", { name: "Cool down automatically after saving a roast" }));
    expect(saved().map((c) => [c.finishC, c.drumStart, c.autoAfterSave])).toEqual([[55, null, false], [50, 95, false], [50, null, true]]);
  });

  it("goes from 100% to the current drum speed", async () => {
    const s = await section({ drumStart: 100 });
    fireEvent.click(s.getByRole("button", { name: "Raise Drum start" }));
    expect(saved()[0].drumStart).toBeNull();
  });

  it("leaves the defaults to Rust", async () => {
    const s = await section();
    fireEvent.click(s.getByRole("button", { name: "Reset to defaults" }));
    expect(intents()).toEqual([{ type: "reset_cooldown_settings" }]);
  });
});
