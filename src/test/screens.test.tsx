import { fireEvent, render, screen, waitFor, act } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { Toasts } from "../components/ui";
import { Automations } from "../screens/Automations";
import { History } from "../screens/History";
import { Onboarding } from "../screens/Onboarding";
import { Roast } from "../screens/Roast";
import { Settings } from "../screens/Settings";
import { useStore } from "../store";
import { appState, arrange, calls, intents, library, noPhases, settings } from "./fixtures";

const show = (screenElement: React.ReactNode) => render(<MemoryRouter>{screenElement}</MemoryRouter>);
const click = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));

const summary = (id: string, batch: number, coffee: string) => ({
  id, batch, coffee, startedAt: "2026-12-01T10:00:00+00:00", profileId: null, profileRevision: null,
  greenWeightG: 150, roastedWeightG: 128, lossPct: 14.7, totalS: 600, dtr: 0.18, notes: "", chargeEt: null, soakS: null, batchInSession: null,
});
const withRoasts = { ...library, roasts: [summary("b", 2, "Huila"), summary("a", 1, "Guji")] };
const detail = {
  roast: {
    id: "b", batch: 2, coffee: "Huila", startedAt: "2026-12-01T10:00:00+00:00", machine: { name: "Kaleido M2 Lite" },
    greenWeightG: 150, roastedWeightG: 128, notes: "", samples: [], automationsRun: [], undone: [],
    events: [{ type: "tp", t: 68, bt: 91, auto: true }],
  },
  ror: [],
  phases: { ...noPhases, total: 600 },
};

describe("toasts and samples", () => {
  it("keeps safety alerts and shows a repeated one once", () => {
    vi.useFakeTimers();
    arrange();
    render(<Toasts />);
    act(() => {
      const { apply } = useStore.getState();
      apply({ type: "notice", data: { kind: "alert", message: "Air at limit", level: "danger" } });
      apply({ type: "notice", data: { kind: "alert", message: "Air at limit", level: "danger" } });
      apply({ type: "notice", data: { kind: "saved", batch: 3 } });
    });
    act(() => vi.advanceTimersByTime(60_000));
    expect(useStore.getState().toasts.map((t) => t.text)).toEqual(["Air at limit"]);
    vi.useRealTimers();
  });

  it("appends new samples and drops ones it already has", () => {
    arrange();
    const sample = (t: number) => ({ t, bt: 100, et: 120, heat: 0, air: 0, drum: 0, target: 200 });
    const { apply } = useStore.getState();
    apply({ type: "samples", data: { reset: true, samples: [sample(0), sample(1)] } });
    apply({ type: "samples", data: { reset: false, samples: [sample(1), sample(2)] } });
    expect(useStore.getState().samples.map((s) => s.t)).toEqual([0, 1, 2]);
  });
});

describe("Onboarding", () => {
  const fresh = { ...library, settings: { ...settings, machine: null } };

  it("offers every registered machine and connects the chosen one", () => {
    const other = { ...library.machines[0], id: "other", name: "Other Roaster" };
    arrange(appState(), { ...fresh, machines: [...library.machines, other] });
    show(<Onboarding />);
    click(/Other Roaster/);
    click("Continue");
    expect(intents()).toEqual([{ type: "connect", machine: { id: "other", link: "usb", port: null } }]);
  });

  it("waits for a first reading, then saves the choices", () => {
    arrange(appState({ bt: null, et: null }, { connection: "searching" }), fresh);
    show(<Onboarding />);
    click("Continue");
    expect(intents()).toEqual([{ type: "connect", machine: { id: "kaleido-m2-lite", link: "usb", port: null } }]);
    const next = () => screen.getByRole("button", { name: "Continue" }) as HTMLButtonElement;
    expect(next().disabled).toBe(true);

    act(() => useStore.setState({ state: appState() }));
    expect(next().disabled).toBe(false);
    click("Continue");
    click("°F");
    click("Continue");
    click("Start using CalderaOS");
    expect(calls("save_settings")[0].settings).toMatchObject({ unit: "F", batchG: 150, machine: { link: "usb" } });
  });
});

describe("Settings", () => {
  it("saves a change at once", () => {
    arrange();
    show(<Settings />);
    click("°F");
    expect(calls("save_settings")[0].settings.unit).toBe("F");
  });

  it("does not save a quick button whose command does nothing", async () => {
    arrange(appState(), library);
    const { invoke } = await import("@tauri-apps/api/core");
    vi.mocked(invoke).mockImplementation(async (command, args: any) =>
      command === "parse_quick" && args.command.startsWith("H") ? [{ channel: "heat", value: 60 }] : [],
    );
    show(<Settings />);
    fireEvent.change(screen.getByLabelText("Command"), { target: { value: "xx" } });
    await waitFor(() => expect(calls("save_settings").length).toBe(1));
    expect(calls("save_settings")[0].settings.quickButtons).toEqual([]);
    expect(screen.getByText(/No valid codes yet/)).toBeTruthy();
  });
});

describe("Automations", () => {
  it("shows safety rules as always on, with no way to delete them", () => {
    arrange();
    show(<Automations />);
    click(/^Safety/);
    expect(screen.getByText("Always on")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Delete rule" })).toBeNull();
    expect(screen.queryByRole("button", { name: "+ Add rule" })).toBeNull();
  });

  it("saves a new rule into the open set", () => {
    arrange();
    show(<Automations />);
    click("+ Add rule");
    const [{ set, rules }] = calls("save_rules");
    expect(set).toBe("always");
    expect(rules).toHaveLength(2);
  });

  it("lists where each rule fires on the latest roast", async () => {
    arrange(appState(), withRoasts, { preview_rules: [{ state: "at", t: 600, bt: 210 }], roast_detail: detail });
    show(<Automations />);
    await waitFor(() => expect(screen.getByTestId("preview-legend").textContent).toContain("10:00"));
  });

  it("switches the cooling fan on or off in a rule, rather than stepping it", () => {
    const fan = { ...library.rules[1], actions: [{ type: "set" as const, channel: "cooling" as const, value: 1 }] };
    arrange(appState(), { ...library, rules: [library.rules[0], fan] });
    show(<Automations />);
    expect(screen.queryByRole("button", { name: "Raise Cooling tray fan" })).toBeNull();
    click("Off");
    expect(calls("save_rules")[0].rules[0].actions).toEqual([{ type: "set", channel: "cooling", value: 0 }]);
  });

  it("switches a rule off from the Roast screen", () => {
    const rule = library.rules[1];
    arrange(appState({ rules: [{ rule, status: { state: "armed" } }] }));
    show(<Roast />);
    click(/^Automations/);
    fireEvent.click(screen.getByRole("switch", { name: `Rule: ${rule.name}` }));
    expect(intents()).toEqual([{ type: "toggle_rule", id: "drop", enabled: false }]);
  });
});

describe("Cooling fan", () => {
  it("is a button on the Roast screen and is left out of the preheat values", () => {
    arrange();
    show(<Roast />);
    click("Start cooling tray fan");
    expect(intents()).toEqual([{ type: "set_control", channel: "cooling", value: 1 }]);
    click("Preheat settings");
    expect(screen.queryByRole("group", { name: "Cooling tray fan" })).toBeNull();
  });
});

describe("History", () => {
  it("searches by coffee", () => {
    arrange(appState(), withRoasts, { roast_detail: detail });
    show(<History />);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "guji" } });
    expect(screen.getByRole("table").textContent).toContain("Guji");
    expect(screen.getByRole("table").textContent).not.toContain("Huila");
  });

  it("changes the coffee of a saved roast, and the table, search and graph follow", async () => {
    arrange(appState(), withRoasts, { roast_detail: detail });
    show(<History />);
    const field = await screen.findByRole("textbox", { name: "Coffee" });
    fireEvent.change(field, { target: { value: "Sidama" } });
    fireEvent.blur(field);
    expect(calls("update_roast")[0]).toEqual({ id: "b", coffee: "Sidama", notes: null, tp_t: null });

    // What Rust sends back after saving.
    arrange(appState(), withRoasts, { roast_detail: { ...detail, roast: { ...detail.roast, coffee: "Sidama" } } });
    act(() => useStore.setState({ library: { ...withRoasts, roasts: [summary("b", 2, "Sidama"), summary("a", 1, "Guji")] } }));
    expect(await screen.findByRole("heading", { name: "Sidama" })).toBeTruthy();
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "sidama" } });
    expect(screen.getByRole("table").textContent).toContain("Sidama");
    expect(screen.getByRole("table").textContent).not.toContain("Guji");
    click(/Opens? the (full|roast) graph/);
    expect(screen.getByRole("dialog", { hidden: true }).textContent).toContain("Sidama");
  });

  it("moves the turning point by a second", async () => {
    arrange(appState(), withRoasts, { roast_detail: detail });
    show(<History />);
    fireEvent.click(await screen.findByRole("button", { name: /1 second later/ }));
    expect(calls("update_roast")[0]).toMatchObject({ id: "b", tp_t: 69 });
  });
});

describe("Roasters added from files", () => {
  const usbOnly = { ...library.machines[0], id: "plain", name: "Plain roaster", links: ["usb" as const] };

  it("offers only the links a roaster has", () => {
    arrange(appState(), { ...library, machines: [usbOnly] });
    show(<Onboarding />);
    click("Continue");
    expect(screen.getByText("USB cable")).toBeTruthy();
    expect(screen.queryByText("Bluetooth")).toBeNull();
  });

  it("says why a file was not loaded", () => {
    arrange(appState(), { ...library, machineProblems: ["mine.json: give usb, bluetooth or both"] });
    show(<Settings />);
    expect(screen.getByRole("alert").textContent).toContain("mine.json: give usb, bluetooth or both");
  });
});
