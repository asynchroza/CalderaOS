import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { describe, expect, it } from "vitest";
import { Roast } from "../screens/Roast";
import { appState, arrange, intents, library, settings } from "./fixtures";

const show = () => render(<MemoryRouter><Roast /></MemoryRouter>);
const click = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));
const key = (init: KeyboardEventInit, target: Element = document.body) => fireEvent.keyDown(target, init);

const roasting = appState({
  phase: "roasting",
  t: 90,
  nextStage: "dry_end",
  canUndo: true,
  controls: { heat: 98, air: 30, drum: 60, target: 200, cooling: 0 },
});

describe("Roast screen", () => {
  it("sends preheat and charge before a roast", () => {
    arrange();
    show();
    click("Preheat");
    click(/^Charge/);
    expect(intents()).toEqual([{ type: "toggle_preheat" }, { type: "charge" }]);
  });

  it("maps Space, D and Ctrl+Z, and ignores them while typing", () => {
    arrange(roasting);
    show();
    key({ code: "Space", key: " " });
    key({ key: "d" });
    key({ key: "z", ctrlKey: true });
    key({ code: "Space", key: " ", repeat: true });
    expect(intents().map((i) => i.type)).toEqual(["next_stage", "drop", "undo"]);
  });

  it("does not treat typing in a field as a shortcut", () => {
    arrange();
    show();
    key({ key: "d" }, screen.getByPlaceholderText("Optional"));
    expect(intents()).toEqual([]);
  });

  it("keeps controls inside the machine's range", () => {
    arrange(roasting);
    show();
    click("Raise Heat");
    click("Lower Air");
    expect(intents()).toEqual([
      { type: "set_control", channel: "heat", value: 100 },
      { type: "set_control", channel: "air", value: 25 },
    ]);
  });

  it("shows one Drop button once the next stage is Drop", () => {
    arrange(appState({ phase: "roasting", nextStage: "drop" }));
    show();
    expect(screen.getAllByRole("button", { name: /^Drop/ })).toHaveLength(1);
  });

  it("keeps the cooling fan beside Drop, and offers to stop it while it runs", () => {
    arrange(appState({ phase: "roasting", nextStage: "drop", controls: { heat: 40, air: 30, drum: 60, target: 250, cooling: 1 } }));
    show();
    const buttons = screen.getAllByRole("button");
    const fan = screen.getByRole("button", { name: "Stop cooling tray fan" });
    expect(buttons.indexOf(fan)).toBe(buttons.indexOf(screen.getByRole("button", { name: /^Drop/ })) + 1);
    expect(fan.getAttribute("aria-pressed")).toBe("true");
    fireEvent.click(fan);
    expect(intents()).toEqual([{ type: "set_control", channel: "cooling", value: 0 }]);
  });

  it("offers quick buttons while roasting", () => {
    arrange(roasting);
    show();
    click("Heat 60");
    expect(intents()).toEqual([{ type: "quick", command: "H60" }]);
  });

  it("warns when the roaster drops out mid-roast", () => {
    arrange(appState({ phase: "roasting", connected: false, nextStage: "dry_end" }, { connection: "reconnecting" }));
    show();
    expect(screen.getByText(/Roaster disconnected, reconnecting/)).toBeTruthy();
  });

  it("converts temperatures to Fahrenheit for display", () => {
    arrange(appState(), { ...library, settings: { ...settings, unit: "F" } });
    show();
    expect(screen.getByText("75.2°")).toBeTruthy();
  });

  it("keeps what is typed in Coffee before Rust answers, and sends it once", () => {
    arrange();
    show();
    const field = screen.getByPlaceholderText("Optional") as HTMLInputElement;
    fireEvent.change(field, { target: { value: "Guji" } });
    expect(field.value).toBe("Guji");
    fireEvent.blur(field);
    expect(intents()).toEqual([
      { type: "set_setup", setup: { profileId: null, referenceRoastId: null, coffee: "Guji", greenWeightG: 150, follow: true } },
    ]);
  });
});
