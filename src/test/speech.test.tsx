import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { describe, expect, it } from "vitest";
import type { Speech } from "../ipc/bindings/Speech";
import { VARIABLES, fill, spokenConnection, spokenNotice } from "../lib/speech";
import { Settings } from "../screens/Settings";
import { useStore } from "../store";
import { appState, arrange, calls, dropRule, library, settings } from "./fixtures";

const on: Speech = { enabled: true, voice: "", cues: {} };
const withSpeech = (speech: Speech) => ({ ...library, settings: { ...settings, speech } });

describe("announcements", () => {
  const marked = { kind: "marked", event: "fc_start", t: 372, bt: 196.4, auto: false, estimated: false } as const;

  it("says nothing until turned on, and nothing for a cue that is off", () => {
    expect(spokenNotice(marked, { ...on, enabled: false }, "C")).toBeNull();
    expect(spokenNotice(marked, { ...on, cues: { first_crack: { on: false, text: "" } } }, "C")).toBeNull();
  });

  it("speaks in sentences, with temperatures in your unit", () => {
    expect(spokenNotice(marked, on, "C")?.text).toBe("First crack has started at 196 degrees");
    expect(spokenNotice({ kind: "turning_point", t: 68, bt: 91.2 }, on, "F")?.text).toBe("Turning point reached at 196 degrees");
    expect(spokenNotice({ kind: "preheat_ready", target: 200 }, on, "C")?.text).toBe("Preheat is ready at 200 degrees");
    expect(spokenNotice({ kind: "marked", event: "drop", t: 601, bt: 212, auto: false, estimated: false }, on, "C")?.text).toBe("Beans dropped at 212 degrees, after 10 minutes 1 second");
  });

  it("fills every variable into your own words, and leaves anything else as typed", () => {
    const words = "{temp}, {air}, {target}, {time}. {rule}{message}{control} {nope}";
    const got = fill(words, { temp: 100, air: 150, target: 200, time: 60, rule: "R", message: "M", control: "C" }, "C");
    expect(got).toBe("100 degrees, 150 degrees, 200 degrees, 1 minute. RMC {nope}");
    expect(fill("{temp} at {time}", { temp: null }, "C")).toBe("an unknown temperature at an unknown time");
    expect(VARIABLES.map((v) => v.name)).toEqual(["temp", "air", "target", "time", "rule", "message", "control"]);
  });

  it("takes the other figures from the roast as it stands", () => {
    const own = { ...on, cues: { dry_end: { on: true, text: "Dry end, air {air}, target {target}" } } };
    const spoken = spokenNotice({ kind: "marked", event: "dry_end", t: 270, bt: 160, auto: false, estimated: false }, own, "C", { air: 201, target: 240 });
    expect(spoken?.text).toBe("Dry end, air 201 degrees, target 240 degrees");
  });

  it("names the automation, and lets a safety alert interrupt", () => {
    expect(spokenNotice({ kind: "rule_fired", rule: dropRule }, on, "C")).toEqual({ text: "Running your automation, Cool down after drop", urgent: false });
    expect(spokenNotice({ kind: "alert", message: "Too hot", level: "danger" }, on, "C")).toEqual({ text: "Heads up. Too hot", urgent: true });
  });

  it("announces losing the roaster, but not the first connection", () => {
    expect(spokenConnection("searching", "connected", on, "C")).toBeNull();
    expect(spokenConnection("connected", "reconnecting", on, "C")?.text).toBe("I have lost the connection to the roaster");
    expect(spokenConnection("reconnecting", "connected", on, "C")?.text).toBe("The roaster is connected again");
  });

  it("speaks what Rust reports, without a toast for a marked stage", () => {
    arrange(appState(), withSpeech(on));
    useStore.getState().apply({ type: "notice", data: { kind: "marked", event: "dry_end", t: 270, bt: 160, auto: false, estimated: false } });
    useStore.getState().apply({ type: "state", data: appState({}, { connection: "reconnecting" }) });
    expect(calls("speak")).toEqual([
      { text: "Dry end reached at 160 degrees", voice: "", urgent: false },
      { text: "I have lost the connection to the roaster", voice: "", urgent: false },
    ]);
    expect(useStore.getState().toasts).toEqual([]);
  });

  it("explains the variables in a tooltip", async () => {
    arrange(appState(), withSpeech(on), { voices: ["Samantha"] });
    render(<MemoryRouter><Settings /></MemoryRouter>);
    const button = await screen.findByRole("button", { name: "What can be filled in" });
    expect(screen.queryByRole("tooltip")).toBeNull();
    fireEvent.focus(button);
    for (const { name } of VARIABLES) expect(screen.getByRole("tooltip").textContent).toContain(`{${name}}`);
    fireEvent.keyDown(button, { key: "Escape" });
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("is chosen event by event in Settings", async () => {
    arrange(appState(), withSpeech(on), { voices: ["Samantha", "Karen"] });
    render(<MemoryRouter><Settings /></MemoryRouter>);
    fireEvent.click(await screen.findByRole("switch", { name: "Announce First crack" }));
    fireEvent.change(screen.getByRole("combobox", { name: "Voice" }), { target: { value: "Karen" } });
    fireEvent.click(screen.getByRole("button", { name: "Hear Drop" }));
    await waitFor(() => expect(calls("save_settings")).toHaveLength(2));
    const [off, voice] = calls("save_settings").map((c) => c.settings.speech);
    expect(off.cues.first_crack).toEqual({ on: false, text: "" });
    expect(voice.voice).toBe("Karen");
    expect(calls("speak")).toEqual([{ text: "Beans dropped at 212 degrees, after 10 minutes 12 seconds", voice: "", urgent: true }]);
  });
});
