# Profiles and following

A **profile** is a target bean curve plus a plan for Heat, Air and Drum. CalderaOS can **follow**
it: it starts the roast when the beans go in and works the controls until you drop.

> **Status:** run on the simulator and in tests only. The Auto heat controller has never been
> tuned. See [Not yet verified](#not-yet-verified) before using it with beans.

This guide is also in the app, under **Help**, where you can search it.

## Using it

**Make a profile** in one of two ways:

- **From a roast you liked:** History → pick the roast → **Save as profile**.
- **From scratch:** Automations → **+ New profile**. Start from Blank, Light filter, Omni or
  Espresso, then drag the curve points and edit the plans.

A new profile starts with Heat coming down through the roast: 90 % at Charge, 75 % at Dry end,
55 % at First crack and 40 % at Drop, ramping between them. **These are a starting guess:**
adjust them to your roaster and batch size. Nothing is on **Auto** unless you choose it, and
without it Heat follows the plan even if the beans drift from the curve.

**Roast with it:** on the Roast screen pick the profile, press **Preheat**, and add the beans when
it is ready. **Charge now** does the same by hand. **Roast without following** shows the curve and
leaves the controls to you.

**During the roast:**

| You do | What happens |
|---|---|
| Change Heat, Air or Drum | Only that control pauses. **Follow again** on its row hands it back |
| **Take over** | The plan stops: all three controls keep their values |
| **Follow profile again** | The plan resumes from now. Missed steps are not replayed |
| **Cool down machine**, in the machine panel | Takes over, turns the heat off, then eases Air and Drum down |
| Tap **First crack** | Records the real time, replacing any estimate |
| **Undo** | Removes the last stage marked, by you or by the profile. Dry end and First crack then wait for your tap: Air and Drum go back to what they were just before the mark and stay there until you mark it |
| **Drop now** | Ends the roast. CalderaOS never drops for you |

## Versions

A profile is numbered in versions, so that roasts run on different versions can be told apart.
History shows the version each roast used. **Versions** on the profile (Automations), or
**Compare versions** on a roast, lists what differs between any two: curve points, Heat, Air and
Drum steps, the profile's own automations and its settings.

A version that has been roasted never changes: your next edit makes a new one. Until then, edits
change the version in place, and taking them all back returns to the one before. A new name alone
is not a new version. The Safety and Every roast rules belong to no profile and are not versioned.

Roasts saved before versions show no version. For a profile they used, version 1 is the profile as
it was when you updated. Versions are kept in `profiles/versions/<id>/` in the data folder.

## Batch to batch

The drum keeps heat from the roast before, so the same profile runs faster on a warm machine. The
bean probe settles long before the drum does; the **air** temperature is the closest a machine
without a drum probe comes to it.

- **Ready to charge** shows while preheating. It needs the bean temperature settled, the air
  temperature holding still for 60 s and, with a profile made from a roast, the air within ± 2° of
  where that roast was charged. Charging early is allowed; CalderaOS says so and records it.
- **A later batch** (one within an hour of the last drop, unless you cooled the machine down) can
  preheat lower. Set how much under Settings → Batch to batch; it is off until you do.
- **Drift warnings.** While following, the roast is compared with the reference roast at the turning
  point and at 120, 150, 170 and 190 °C: how many seconds ahead or behind, and how much hotter the
  air is. Without a reference roast, only the times are compared, against the curve.
- **In History**, each roast shows the air temperature at charge, how long it soaked, which batch of
  the session it was and whether it was ready. The roast file also keeps the last 3 minutes of
  readings before charge (`preCharge`).

If it never shows ready because the air sits above the reference's, the reference was probably
charged on a colder drum than you have now. Set a lower preheat for later batches, or make the
profile from a roast that had soaked longer.

## Plans

Each plan is a list of steps. A step has:

- **When:** a time after charge, or a stage (Charge, Turning point, Dry end, First crack, Drop).
- **Value:** 0–100 %. Heat can also be **Auto**, which keeps the beans on the curve.
- **HOLD** keeps the value until the next step. **RAMP** moves in a straight line to the next
  step's value.

A stage step runs when the stage actually happens. A ramp towards a stage aims for its planned
time: if the stage is early the value jumps, and if it is late the ramp holds its end value.

## Decisions

Those marked **spec** came from the design and **yours** from trying it. Those marked **build**
were made while implementing it, and are the ones to revisit first if something feels wrong.

### Where the logic lives

| Decision | Why | From |
|---|---|---|
| Following runs in the Rust roast engine, not the screen | It must keep going when the Roast view is hidden, and Rust owns the roast | spec, CLAUDE.md |
| The curve and plan maths exist once, in Rust. The screens ask for a preview | The editor graph and the roaster cannot disagree | build |
| Auto heat sits behind an interface (`AutoHeat`) | It can later drive the machine's Target instead of Heat % without touching the rest | spec |
| A roast keeps the profile as it was at charge | Editing the file cannot change a roast that is running | build |

### Charge detection

The rule is a bean temperature fall of 10 °C within 5 s. The roast's 0:00 is the last reading
before the fall began, not the moment the fall was noticed.

| Decision | Why | From |
|---|---|---|
| Only looks while preheating, and only if the bean probe read no more than 20 °C below the charge temperature before the fall | A cooling or idle drum must not switch the heater on | build |
| Cancelled if the temperature comes back to within 3 °C in 20 s | An opened lid is not a charge | spec |
| A cancelled charge restores the preheat settings and discards the roast | You are back where you were | build |

**Charge now** is never cancelled.

### Heat and safety

| Decision | Why | From |
|---|---|---|
| Safety rules override the profile | A plan must not defeat a safety limit | spec |
| Other rules cannot set a control the plan is driving. The roast file records them as skipped | Two things must not fight over one control | spec |
| If Target is below the drop temperature + 10 °C, it is raised to drop + 20 °C | Some roasters, including the Kaleido, stop heating at Target | build |
| Cool down machine takes over from the profile | Otherwise the plan would turn the heat back on | build |
| A roast recovered after a restart does not resume following | The app should not start heating by itself | build |
| If Bluetooth or USB disconnects during a roast, the profile stops. Nothing is sent after reconnecting until you press **Follow profile again** | Connecting never heats or changes a control | build |
| `maxHeat` in the profile file caps planned Heat as well as Auto (the editor has no field for it) | One limit for both | spec for Auto, build for planned |

### Auto heat

It estimates a heat level from the rise the curve needs over the next 30 s, then corrects it
using where the bean temperature will be in 20 s, because the probe lags. It changes Heat by at
most 10 % a second, and waits for the turning point (or a minute after the planned one) before
it starts.

**Its gains are first guesses** (`HeatPercent` in `follow.rs`). They were deliberately not tuned
against the simulator, which does not respond to Heat.

### Stages

| Stage | How it is marked |
|---|---|
| Dry end | Automatically, at the profile's Dry end temperature, or by your tap on the **Dry end** card. Undo removes it, and it is not marked again until you tap |
| First crack | Your tap. Otherwise estimated at the profile's temperature and shown as "FC (est.)". Undo removes either, and it waits for your tap |
| Second crack | Not offered while following: the big button goes from First crack to Drop |
| Drop | Due at the drop temperature or drop time, whichever is first. The alert repeats every 60 s |

An undone stage holds Air and Drum as they were just before it. Heat stays on Auto if it was.
Nothing later is marked by the profile while it waits, so no first crack is estimated while Dry end
does. When you mark it, the plan's steps for that stage start at once.

| Decision | Why | From |
|---|---|---|
| An undone stage waits for your tap and holds the controls as they were just before it | "It is not dry end for real": go back, and move on only when it is | yours |
| The stages after it are not marked by the profile meanwhile | The plan stays on the earlier stage's settings until you say so | yours |
| Only Dry end and First crack wait. Turning point and Charge cannot be undone when detected | The rate of rise is measured from the turning point | build |
| Undo does not revert what automations already set, and says so in a toast | They are not part of the plan, and reverting them could undo what you set by hand | yours |
| Every Undo is saved in the roast (`undone`), with what was held and when it ended | The final marks hide what you decided on the way | yours |

#### Undo and automations

Undo puts back the plan's Heat, Air and Drum, and only those. An **automation** (a rule from the
Automations screen, such as "at Dry end, set Heat 60") that already ran for the stage has sent its
values, and Undo does not take them back: the controls it set stay as they are. A toast names
those automations, for example "Dry end undone · not reverted, as they had already run: Heat down".
They run again when you mark the stage for real. Set the controls by hand if they should be
different in the meantime.

#### What the roast keeps

Every Undo is saved in the roast file, under `undone`, so that a later look (or a program
analysing your roasts) can see what was marked, what you decided and what the machine did about it:

| Field | Meaning |
|---|---|
| `event` | The mark as it stood: stage, time, bean temperature, and whether it was automatic or an estimate |
| `undoneAt` | Seconds since charge when you undid it |
| `held` | Following only: the Heat, Air and Drum the controls were held at, as they were just before the mark. Heat is left out if it was on Auto |
| `releasedAt` | When you marked the stage again and the hold ended. Missing if you never did |
| `notReverted` | The automations that had already run for the stage, whose values stayed |

The marks themselves (`events`) show only what you ended up with.

### Saving a past roast

| Decision | Why | From |
|---|---|---|
| **Save as profile** copies the controls as you ran them, with no Auto | It replays the roast you liked without relying on an untuned controller | build |
| Controls are rounded to 5 %. Small wobbles are ignored, and a run of small changes becomes one RAMP | A raw copy produced dozens of tiny steps | build |
| The curve takes your marked stages, plus up to four points where it bends most | Keeps it editable | build |
| **Copy a past roast** inside the editor replaces the curve only | The plans you already wrote are kept | spec |
| New profiles and templates lower Heat by stage, with no Auto | It behaves like a normal roast. Auto is there to support, not to be the default while untuned | yours |

The trade-off: a replayed plan does not correct for a batch that runs hotter or colder. Change a
heat value to **Auto** for that, once Auto is tuned.

The spec's open questions were settled like this: Auto drives Heat % for now; Take over pauses all
three controls and touching one pauses only that one; the live graph has no plan lanes; second
crack is hidden while following.

## Not yet verified

- **Auto heat** has never run on a real roaster. The goal of staying within ± 3 °C is untested.
- **Charge detection** has not seen real beans or a real probe's lag.
- **No roast with beans** has been run on the Kaleido M2 Lite, over Bluetooth or USB.
- **The drop sound** has not been listened to.

**If the connection drops, the heater keeps its last setting** and CalderaOS cannot reach it.
The profile stops; after Bluetooth or USB reconnects, press **Follow profile again** to resume. Automation
rules still run, as after any **Take over**.

### First test on a real roaster

Stay beside it, and quit HiBean first.

1. Leave the roaster empty. Use a copy of a profile with no Auto steps and lower the heat values.
2. Preheat, then press **Charge now**. Check that each step reaches the machine at its time.
3. Try pausing one control, **Take over**, **Follow profile again** and **Cool down machine**.
4. Switch Bluetooth off during the roast, then on. The profile should stay stopped until you
   press **Follow profile again**.
5. Open the lid while preheating. No roast should start, or it should cancel within 20 s.

Only then try beans. If you want Auto, tune it from those saved roasts first.

## Where the code is

| File | Holds |
|---|---|
| `crates/caldera-core/src/profile.rs` | The file format, curve, plan values, copying a past roast |
| `crates/caldera-core/src/follow.rs` | Charge detection, Auto heat, the record of a followed roast |
| `crates/caldera-core/src/session.rs` | When the plan runs, stage marks, pause and take over |
| `crates/caldera-core/tests/follow.rs` | Tests for all of the above |
| `src/screens/profile/` | The editor |
| `src/screens/roast/RightColumn.tsx` | The cards and control rows while following |

Profiles are stored as `profiles/<id>.json` in the data folder, in °C and seconds since charge.
Roast files record how charge was marked (`chargeDetected`) and when the roast was following or
paused (`follow`).

To try it without a roaster:

    CALDERA_SIM=1 CALDERA_SIM_SPEED=5 CALDERA_DATA_DIR=/tmp/caldera-try pnpm tauri dev

While preheating, **Beans in (simulator)** drops the temperature as a charge would.
