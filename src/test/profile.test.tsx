import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { describe, expect, it } from "vitest";
import type { Drift } from "../ipc/bindings/Drift";
import type { EventType } from "../ipc/bindings/EventType";
import type { FollowMode } from "../ipc/bindings/FollowMode";
import type { Profile } from "../ipc/bindings/Profile";
import type { ProfilePreview } from "../ipc/bindings/ProfilePreview";
import { noticeText } from "../lib/notices";
import { compareVersions } from "../lib/versions";
import { insertPoint, movePoint, newProfile, nextStep, ordered } from "../lib/profile";
import { Automations } from "../screens/Automations";
import { History } from "../screens/History";
import { Roast } from "../screens/Roast";
import { useStore } from "../store";
import { appState, arrange, calls, intents, library } from "./fixtures";

const show = (screenElement: React.ReactNode) => render(<MemoryRouter>{screenElement}</MemoryRouter>);
const click = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));

const profile: Profile = { ...newProfile("kaleido-m2-lite"), id: "p_1", name: "Ethiopia light" };
const preview: ProfilePreview = {
  curve: [{ t: 0, bt: 200 }, { t: 70, bt: 92 }, { t: 585, bt: 208 }],
  ror: [{ t: 100, v: 12 }],
  tpT: 70, dryT: 270, fcT: 480, fcBt: 196, dropT: 585, dropBt: 208, dtr: 0.18,
  lanes: {
    heat: [{ from: 0, to: 120, start: 100, end: 100 }, { from: 120, to: 585, start: null, end: null }],
    air: [{ from: 0, to: 585, start: 30, end: 30 }],
    drum: [{ from: 0, to: 585, start: 70, end: 70 }],
  },
};
const withProfile = { ...library, profiles: [profile] };
const answers = { profile_preview: preview };

const follow = {
  mode: "following" as FollowMode,
  profileId: "p_1",
  name: "Ethiopia light",
  toleranceC: 3,
  deviation: -0.9,
  controls: [
    { channel: "heat" as const, mode: "auto" as const },
    { channel: "air" as const, mode: "paused" as const },
    { channel: "drum" as const, mode: "plan" as const },
  ],
  drop: { due: null, remainingS: 225, progress: 0.6, t: 585, bt: 208 },
  dryT: 270,
  dryBt: 150,
  fcT: 480,
  fcBt: 196,
  waiting: [] as EventType[],
  drift: null as Drift | null,
};
const roasting = (extra: Partial<typeof follow> = {}, events: any[] = []) =>
  appState({
    phase: "roasting",
    t: 360,
    bt: 171,
    events,
    nextStage: "fc_start",
    controls: { heat: 82, air: 48, drum: 55, target: 230, cooling: 0 },
    setup: { profileId: "p_1", referenceRoastId: null, coffee: "", greenWeightG: 150, follow: true },
    follow: { ...follow, ...extra },
  });

describe("editing rules", () => {
  const points = profile.curve!.points;

  it("keeps points in order, apart and in range", () => {
    expect(movePoint(points, 2, 0, 999)[2]).toMatchObject({ t: 85, bt: 260 });
    expect(movePoint(points, 2, 2000, 0)[2]).toMatchObject({ t: 465, bt: 60 });
    expect(movePoint(points, 0, 50, 205)[0]).toMatchObject({ t: 0, bt: 205 });
    expect(movePoint(points, 4, 2000, 208)[4].t).toBe(900);
  });

  it("adds a point only where there is room", () => {
    expect(insertPoint(points, 530, 201)?.index).toBe(4);
    expect(insertPoint(points, 485, 197)).toBeNull();
    expect(insertPoint(points, 700, 210)).toBeNull();
  });

  it("orders steps by when they happen, and adds one that changes nothing", () => {
    const steps = [...profile.plan!.air].reverse();
    expect(ordered(steps, points).map((s) => s.t)).toEqual([0, 270, 480, 540]);
    expect(nextStep(profile.plan!.air, points)).toEqual({ at: { type: "time", t: 570 }, value: 75, transition: "hold" });
  });
});

describe("profile versions", () => {
  const version = (revision: number, change: Partial<Profile> = {}) => ({ savedAt: "2026-12-01T10:00:00+00:00", profile: { ...profile, revision, ...change }, rules: [] });
  const points = profile.curve!.points;
  const plan = profile.plan!;
  const changed = version(2, {
    curve: { interpolation: "monotone-cubic", points: points.map((p) => (p.role === "drop" ? { ...p, bt: 212 } : p)) },
    plan: {
      // One step moved a little, one changed where it is, one gone.
      heat: plan.heat.slice(0, 3),
      air: plan.air.map((s) => (s.at.type === "time" && s.at.t === 540 ? { ...s, at: { type: "time", t: 550 } } : s)),
      drum: plan.drum.map((s, i) => (i === 1 ? { ...s, value: 60 } : s)),
    },
    follow: { toleranceC: 5, maxHeat: 100 },
  });

  it("lists only what differs", () => {
    const sections = compareVersions(version(1), changed, "C", String, String);
    expect(Object.fromEntries(sections.map((s) => [s.title, s.changes]))).toEqual({
      "Curve points": [{ label: "Drop, 9:45", before: "208°", after: "212°" }],
      Heat: [{ label: "Step", before: "at Drop · 40% hold", after: null }],
      Air: [{ label: "Step", before: "9:00 · 75% hold", after: "9:10 · 75% hold" }],
      Drum: [{ label: "Step, at Dry end", before: "55% hold", after: "60% hold" }],
      Settings: [{ label: "Stay within", before: "± 3°", after: "± 5°" }],
    });
    expect(compareVersions(version(1), version(2), "C", String, String)).toEqual([]);
  });

  it("shows a roast's version in History and compares it with the latest", async () => {
    const roast = {
      id: "a", batch: 1, coffee: "Guji", startedAt: "2026-12-01T10:00:00+00:00", profileId: "p_1", profileRevision: 1,
      greenWeightG: 150, roastedWeightG: null, lossPct: null, totalS: 600, dtr: null, notes: "", chargeEt: null, soakS: null, batchInSession: null,
    };
    arrange(appState(), { ...library, profiles: [{ ...profile, revision: 2 }], roasts: [roast] }, {
      roast_detail: { roast: { ...roast, machine: { name: "M2" }, samples: [], events: [], automationsRun: [], undone: [] }, ror: [], phases: appState().session.phases },
      profile_versions: [version(1), changed],
    });
    show(<History />);
    expect(screen.getByRole("table").textContent).toContain("Ethiopia light v1");
    fireEvent.click(await screen.findByRole("button", { name: "Compare versions" }));
    const drum = await screen.findByRole("table", { name: "Drum", hidden: true });
    expect(drum.textContent).toContain("55% hold60% hold");
    expect(screen.getByText("Roasted as #001")).toBeTruthy();
    expect(screen.getByText("Not roasted")).toBeTruthy();
  });
});

describe("Profile editor", () => {
  const open = async () => {
    arrange(appState(), withProfile, { ...answers, save_profile: profile });
    useStore.setState({ editing: { profileId: "p_1" } });
    show(<Automations />);
    await waitFor(() => expect(screen.getByRole("img", { name: /Target bean curve/ })).toBeTruthy());
  };
  const saved = () => calls("save_profile")[0].profile as Profile;

  it("shows the summary and saves edits to the plan and the curve", async () => {
    await open();
    expect(document.querySelector(".pe-summary")!.textContent).toBe("Total 9:45DTR 18%Drop 208°");
    click("Raise First crack time");
    click("Lower Air step 1 value");
    click("Heat step 2 ramp");
    click("± 5°");
    click("Save profile");
    expect(saved().curve!.points[3].t).toBe(485);
    expect(saved().plan!.air[0].value).toBe(25);
    expect(saved().plan!.heat[1].transition).toBe("hold");
    expect(saved().follow.toleranceC).toBe(5);
    await waitFor(() => expect(useStore.getState().editing).toBeNull());
  });

  it("starts a new profile with heat that only comes down, and nothing on Auto", () => {
    const heat = newProfile(null).plan!.heat.map((s) => s.value as number);
    expect(heat).toEqual([...heat].sort((a, b) => b - a));
    expect(heat.every((v) => typeof v === "number")).toBe(true);
  });

  it("switches Heat to Auto and back, and keeps one step in every plan", async () => {
    await open();
    const heat = within(screen.getByRole("region", { name: "Heat plan" }));
    fireEvent.click(heat.getByRole("button", { name: "90%" }));
    fireEvent.click(heat.getByRole("button", { name: "Auto" }));
    for (const n of [4, 3, 2]) click(`Remove Heat step ${n}`);
    expect((screen.getByRole("button", { name: "Remove Heat step 1" }) as HTMLButtonElement).disabled).toBe(true);
    click("Save profile");
    expect(saved().plan!.heat).toEqual([{ at: { type: "time", t: 0 }, value: 60, transition: "hold" }]);
  });

  it("keeps the plans when a template replaces the curve", async () => {
    await open();
    click("Espresso");
    click("Save profile");
    expect(saved().curve!.points[4]).toEqual({ role: "drop", t: 690, bt: 218 });
    expect(saved().plan).toEqual(profile.plan);
  });

  it("asks before throwing changes away", async () => {
    await open();
    click("Raise Charge temperature");
    click("Cancel");
    expect(screen.getByText("Discard your changes?")).toBeTruthy();
    expect(useStore.getState().editing).not.toBeNull();
  });
});

describe("Roasting with a profile", () => {
  it("waits for charge and can drop back to an ordinary roast", () => {
    const state = appState({
      phase: "preheating",
      bt: 199.7,
      preheat: { ready: true, readiness: { state: "ready" as const }, airTarget: null, offsetC: 0, batchInSession: 1, etaS: null, progress: 1, target: 200 },
      setup: { profileId: "p_1", referenceRoastId: null, coffee: "", greenWeightG: 150, follow: true },
      armed: { profileId: "p_1", name: "Ethiopia light", chargeBt: 200, toleranceC: 3, detect: true, autoDetect: true },
    });
    arrange(state, withProfile, answers);
    show(<Roast />);
    expect(screen.getByText("Waiting for charge")).toBeTruthy();
    expect(screen.getByText("Detected automatically")).toBeTruthy();
    click(/^Charge now/);
    click("Roast without following");
    expect(intents()).toEqual([{ type: "charge" }, { type: "set_setup", setup: { ...state.session.setup, follow: false } }]);
  });

  it("says why the roaster is not ready for beans", () => {
    const preheat = { ready: false, readiness: { state: "air_off" as const, by_c: 5.2 }, airTarget: 166.6, offsetC: 3, batchInSession: 2, etaS: null, progress: 1, target: 197 };
    arrange(appState({ phase: "preheating", preheat }), withProfile, answers);
    show(<Roast />);
    const card = screen.getByRole("region", { name: "Ready to charge" });
    expect(card.textContent).toContain("Not ready to charge");
    expect(card.textContent).toContain("Air is 5.2° above the reference roast's 166.6°");
    expect(card.textContent).toContain("2nd batch this session · preheating 3° lower");
  });

  it("keeps the latest drift from the reference on screen", () => {
    arrange(roasting({ drift: { checkpointC: 150, reached: true, lateS: -23.6, btC: null, etC: 10.8 } }), withProfile, answers);
    show(<Roast />);
    expect(screen.getByText("150°: 24 s ahead · air 10.8° hotter")).toBeTruthy();
  });

  it("shows what the plan is doing and lets each control be taken or given back", () => {
    arrange(roasting(), withProfile, answers);
    show(<Roast />);
    expect(screen.getByText(/Following Ethiopia light/)).toBeTruthy();
    expect(screen.getByText("−0.9°")).toBeTruthy();
    expect(screen.getByText("Drop in 3:45")).toBeTruthy();
    expect(within(screen.getByRole("group", { name: "Heat" })).getByText("Auto")).toBeTruthy();
    click("Raise Heat");
    click("Follow again: Air");
    click(/^First crack/);
    click("Take over");
    expect(intents()).toEqual([
      { type: "set_control", channel: "heat", value: 85 },
      { type: "resume_control", channel: "air" },
      { type: "first_crack" },
      { type: "take_over" },
    ]);
  });

  it("hands back after Take over, and turns the drop card over when it is due", () => {
    const events = [{ type: "fc_start", t: 471, bt: 196, auto: true, estimated: true }];
    arrange(roasting({ mode: "manual", drop: { ...follow.drop, due: "bean" as never } }, events), withProfile, answers);
    show(<Roast />);
    expect(screen.getByText("First crack · estimated 7:51")).toBeTruthy();
    expect(screen.getByText("Bean reached the drop temperature")).toBeTruthy();
    click("Follow profile again");
    expect(intents()).toEqual([{ type: "follow_again" }]);
  });

  it("offers Dry end until it is marked, and says when it waits for a tap", () => {
    const before = (extra: Partial<typeof follow> = {}, events: any[] = []) => {
      const state = roasting(extra, events);
      return { ...state, session: { ...state.session, nextStage: "dry_end" as const } };
    };
    arrange(before(), withProfile, answers);
    const view = show(<Roast />);
    expect(screen.getByText("expected ~4:30 · 150°")).toBeTruthy();
    expect(screen.getByText("Optional. It is marked by itself at the profile's temperature.")).toBeTruthy();
    click(/^Dry end/);
    expect(intents()).toEqual([{ type: "next_stage" }]);
    view.unmount();

    arrange(before({ waiting: ["dry_end"] }), withProfile, answers);
    const waiting = show(<Roast />);
    expect(screen.getByText("Waiting for you. Air and Drum stay as they were until you tap.")).toBeTruthy();
    waiting.unmount();

    arrange(roasting({}, [{ type: "dry_end", t: 270, bt: 150, auto: true }]), withProfile, answers);
    show(<Roast />);
    expect(screen.queryByRole("region", { name: "Dry end" })).toBeNull();
  });

  it("says on the First crack card when it waits for a tap", () => {
    arrange(roasting({ waiting: ["fc_start"] }), withProfile, answers);
    show(<Roast />);
    expect(screen.getByText("Waiting for you. Air and Drum stay as they were until you tap.")).toBeTruthy();
  });

  it("drops the First crack card once it has been tapped", () => {
    arrange(roasting({}, [{ type: "fc_start", t: 471, bt: 196 }]), withProfile, answers);
    show(<Roast />);
    expect(screen.queryByRole("region", { name: "First crack" })).toBeNull();
  });

  it("draws the profile under the live curves", async () => {
    arrange(roasting(), withProfile, answers);
    const view = show(<Roast />);
    await act(async () => {});
    expect(view.container.querySelector("[data-profile] [data-series=band]")).toBeTruthy();
  });

  it("words the new notices", () => {
    expect(noticeText({ kind: "follow_started", profile: "Guji", detected: true }, "C")?.text).toBe("Charge detected · following Guji");
    expect(noticeText({ kind: "control_paused", channel: "air" }, "C")?.text).toBe("Air paused · the rest keeps following");
    expect(noticeText({ kind: "undone_kept_rules", event: "dry_end", rules: ["Heat down", "Air up"] }, "C")?.text).toBe(
      "Dry end undone · not reverted, as they had already run: Heat down, Air up",
    );
    expect(noticeText({ kind: "drop_due", t: 590, bt: 208.1, reason: "bean" }, "C")?.text).toBe("Drop now · bean at 208.1°");
  });
});
