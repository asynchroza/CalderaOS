import { act, fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { describe, expect, it } from "vitest";
import { Shell } from "../components/Shell";
import { useStore } from "../store";
import { appState, arrange, intents, library } from "./fixtures";

const roasting = appState({ phase: "roasting", t: 99, bt: 97, nextStage: "dry_end" });
const show = async (state = appState()) => {
  arrange(state);
  const view = render(<MemoryRouter><Shell /></MemoryRouter>);
  await act(async () => {});
  return view;
};
const tab = (name: string) => screen.getByRole("link", { name });
const go = (name: string) => fireEvent.click(tab(name));
const current = () => screen.getByRole("link", { current: "page" }).textContent;
const press = (init: KeyboardEventInit, target: Element = document.body) => fireEvent.keyDown(target, init);
const shown = (container: HTMLElement) => container.querySelector("[data-active]")!.getAttribute("data-view");
const pill = () => screen.queryByRole("group", { name: "Live roast" });

describe("Shared header and tabs", () => {
  it("has the same header on every tab and marks the current one", async () => {
    const view = await show();
    const header = view.container.querySelector("header.app-header")!;
    for (const name of ["Automations", "History", "Settings", "Roast"]) {
      go(name);
      expect(current()).toBe(name);
      expect(shown(view.container)).toBe(name);
      expect(view.container.querySelector("header.app-header")).toBe(header);
      expect(view.container.querySelectorAll("header")).toHaveLength(1);
    }
    expect(header.textContent).toContain("Kaleido M2 Lite");
    expect(header.querySelectorAll("a")).toHaveLength(5);
  });

  it("keeps a tab loaded, with what was typed in it", async () => {
    await show();
    go("History");
    const search = screen.getByRole("searchbox", { name: "Search roasts" });
    fireEvent.change(search, { target: { value: "guji" } });
    go("Settings");
    go("History");
    expect(screen.getByRole("searchbox", { name: "Search roasts" })).toBe(search);
    expect(search).toHaveProperty("value", "guji");
  });

  it("switches with Ctrl or ⌘ and 1 to 4, even from a field, and lets go of it", async () => {
    const view = await show();
    press({ key: "3", metaKey: true });
    expect(shown(view.container)).toBe("History");
    const search = screen.getByRole("searchbox", { name: "Search roasts" });
    search.focus();
    press({ key: "4", ctrlKey: true }, search);
    expect(shown(view.container)).toBe("Settings");
    expect(document.activeElement).not.toBe(search);
    press({ key: "2", ctrlKey: true });
    expect(shown(view.container)).toBe("Automations");
    press({ key: "1", metaKey: true });
    expect(shown(view.container)).toBe("Roast");
  });

  it("takes Space and D on the Roast tab only", async () => {
    await show(roasting);
    press({ code: "Space", key: " " });
    expect(intents()).toEqual([{ type: "next_stage" }]);
    for (const name of ["Automations", "History", "Settings"]) {
      go(name);
      press({ code: "Space", key: " " });
      press({ key: "d" });
    }
    expect(intents()).toHaveLength(1);
  });

  it("dots the Roast tab while the roaster is busy", async () => {
    const view = await show(roasting);
    expect(view.container.querySelector(".live-dot")).toBeTruthy();
    act(() => useStore.setState({ state: appState() }));
    expect(view.container.querySelector(".live-dot")).toBeNull();
  });
});

describe("Live-roast pill", () => {
  it("shows the roast on other tabs, marks the next stage and leads back", async () => {
    const view = await show(roasting);
    expect(pill()).toBeNull();
    go("History");
    expect(pill()!.textContent).toContain("1:39");
    expect(pill()!.textContent).toContain("Drying · 97.0°");
    fireEvent.click(screen.getByRole("button", { name: "Dry end" }));
    expect(intents()).toEqual([{ type: "next_stage" }]);
    fireEvent.click(screen.getByRole("button", { name: /Drying/ }));
    expect(shown(view.container)).toBe("Roast");
    expect(pill()).toBeNull();
  });

  it("is not pressed by Space, even with the focus on its button", async () => {
    await show(roasting);
    go("Settings");
    const next = screen.getByRole("button", { name: "Dry end" });
    // A prevented key or mouse press is how the browser is told not to act on it.
    expect(fireEvent.keyDown(next, { key: " " })).toBe(false);
    expect(fireEvent.keyUp(next, { key: " " })).toBe(false);
    expect(fireEvent.mouseDown(next)).toBe(false);
    expect(fireEvent.keyDown(next, { key: "Enter" })).toBe(true);
    expect(intents()).toEqual([]);
  });

  it("offers Charge while preheating and nothing while cooling", async () => {
    await show(appState({ phase: "preheating", bt: 182 }));
    go("Settings");
    const target = Math.round(library.settings.preheat.target);
    expect(pill()!.textContent).toContain(`182° → ${target}°`);
    fireEvent.click(screen.getByRole("button", { name: "Charge" }));
    expect(intents()).toEqual([{ type: "charge" }]);

    act(() => useStore.setState({ state: appState({ phase: "cooling", coolingS: 70 }) }));
    expect(pill()!.textContent).toContain("1:10 · not saved yet");
    expect(pill()!.querySelectorAll("button")).toHaveLength(1);
  });

  it("is not there when the roaster is idle", async () => {
    await show();
    go("History");
    expect(pill()).toBeNull();
  });

  it("leaves no dialog from a hidden tab in the way", async () => {
    await show(appState({ phase: "cooling" }));
    fireEvent.click(screen.getByRole("button", { name: "Discard roast" }));
    expect(document.querySelector("dialog")).toBeTruthy();
    press({ key: "3", ctrlKey: true });
    expect(document.querySelector("dialog")).toBeNull();
    press({ key: "1", ctrlKey: true });
    expect(document.querySelector("dialog")).toBeTruthy();
  });
});
