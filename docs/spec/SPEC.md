# CalderaOS MVP specification

Version 0.1 · 20 December 2026 · Status: ready for development, with open questions at the end.

Read `README.md` first for scope and naming. Each section below says what a part must do and ends with **acceptance criteria**. These are the checks that decide whether it is done.

---

## 1. Principles

1. **One screen to roast.** Everything needed during a roast is on the Roast screen. Nothing important hides behind a menu while beans are in the drum.
2. **Only the next step.** The large button always shows the one stage you are most likely to mark next (as in HiBeam).
3. **Nothing is required before roasting.** You can press Charge with no profile, no coffee name and no preheat.
4. **Nothing heats on its own.** Preheat, and any heater change, happens only when the user presses a button, or because of an automation rule the user turned on.
5. **Offline by default.** No network requests, ever, in the MVP. Fonts and assets are bundled.
6. **The user's data is plain files.** Roasts are saved as readable JSON and CSV in a folder the user can open.

## 2. Platforms and layout

- **Targets:** desktop (macOS, Windows, Linux) and tablet (iPad, Android), both landscape. Phone is out of scope, but layouts must not break below 760 px wide.
- **Stack:** not decided (see Open questions). It needs USB serial and Bluetooth LE on all targets. Options to evaluate: Tauri (Rust `serialport` + `btleplug`) or Electron (`serialport` + `noble`), with a separate tablet build.
- **Breakpoints:**
  - **≥ 1024 px:** two columns. The graph is on the left and flexible. The right column is 280–320 px.
  - **760–1023 px:** same layout, graph narrower. Quick buttons wrap.
  - **< 760 px:** the right column drops below the graph.
- **Themes:** dark (default) and light, plus "System", which follows the OS. All colours come from `assets/tokens.css`. Do not hard-code colours.
- **Type:** Inter, numbers set with tabular figures. Sizes: display 52, h1 44, metric 30, body 14–15, small 12–13.
- **Touch:** every control is at least 44 × 44 px.

## 3. Machine integration: Kaleido M2 Lite

| Direction | Channels | Notes |
|---|---|---|
| Read | Bean temp (BT), Air temp (ET), and the current Heat, Air, Drum and Target values | Aim for 2 readings per second |
| Write | Heat %, Air %, Drum %, Target ° | Write when the user or an automation changes a value. Read the value back to confirm it |

- **Connections:** USB serial and Bluetooth LE. The exact protocol (commands, framing, baud rate, BLE services) must be confirmed from Kaleido's documentation or from an existing open-source implementation. Artisan's Kaleido support is the obvious reference. **Do not guess protocol details.**
- **Connection states:** `searching`, `connected`, `reconnecting`, `disconnected`. The machine pill in the header shows a dot coloured by state (green, amber, amber, red) with the machine name.
- **Losing the connection during a roast:**
  - The roast keeps running on screen.
  - The timer continues and the graph shows a gap.
  - A banner says "Roaster disconnected, reconnecting…".
  - The app retries every 2 s.
  - Events can still be marked.
  - Data resumes when the connection returns.
  - The app cannot control the machine while disconnected, and must say so.
- **Units:** everything is stored in °C. °F is display only.

**Acceptance criteria**
- Readings update at least once a second while connected, on both USB and Bluetooth.
- A control change is visible on the machine within 1 s. A failed write shows an error toast and puts the control back to its confirmed value.
- Pulling the USB cable mid-roast does not crash the app or lose recorded data. Plugging it back in resumes readings with no user action.

## 4. Roast states and events

```
 IDLE ──Preheat──▶ PREHEATING ──Stop preheat / timeout──▶ IDLE
  │                    │
  └──────Charge────────┴──▶ ROASTING ──Drop──▶ COOLING ──Save / Discard──▶ IDLE
```

| State | What the screen shows | How you leave it |
|---|---|---|
| `IDLE` | Title "Idle". Live BT and ET. Empty graph with the reference curve if a profile is chosen. Preheat button, Charge button, setup card, controls | Preheat → `PREHEATING`. Charge → `ROASTING` |
| `PREHEATING` | Title "Preheating". Status "Heating to 200° · about 3 min" in amber. The Preheat button becomes "Stop preheat" with a progress fill | Stop preheat → `IDLE` (Heat, Air and Drum set to 0). Charge → `ROASTING`. Timeout (Settings) → `IDLE` |
| `ROASTING` | Timer as the title. BT, ET and RoR. Live graph, phase bar, next-stage button, Drop and Undo, controls, Cool down, quick buttons | Drop → `COOLING` |
| `COOLING` | Title "Cooling", with the drop time and cooling time. Save roast, roasted weight, notes, controls, Discard | Save → write the roast file → `IDLE`. Discard (with confirmation) → `IDLE` |

### Events

| Event | `type` | Marked by | Notes |
|---|---|---|---|
| Charge | `charge` | User | Starts the timer at 0:00 and starts recording |
| Turning point | `tp` | **Automatically** (see §5) | Can be turned off in Settings. Can be moved after the roast |
| Dry end | `dry_end` | User | |
| First crack | `fc_start` | User | |
| Second crack | `sc_start` | User | Optional. Many roasts drop before it |
| Drop | `drop` | User | Ends recording |

Each event stores `{ type, t, bt, auto }`, where `t` is seconds since charge and `bt` is the bean temperature at that moment.

### The next-stage button

The button shows the stage after the last one the user marked: Charge → Dry end → First crack → Second crack → Drop. After First crack it shows **Second crack**, and **Drop** stays one tap away beside it. After Second crack the button itself becomes **Drop**. The automatic turning point never changes what the button shows.

### Keyboard

| Key | Action |
|---|---|
| `Space` | Charge, or mark the next stage |
| `D` | Drop |
| `Ctrl+Z` / `⌘Z` | Undo the last manual mark |

Shortcuts are ignored while typing in a field.

### Undo

Removes the most recent event the user marked, except Charge. It never removes the automatic TP. Undo after Drop is not possible. Use Discard in Cooling instead.

**Acceptance criteria**
- Opening the app with a machine connected lands in `IDLE`. Heat, Air and Drum stay at whatever the machine reports, and **the app never sends a heat command by itself**.
- Charge works from both `IDLE` and `PREHEATING`.
- The next-stage button follows the sequence above. Space and the button do the same thing.
- Undo restores the previous button label and removes the marker from the graph.

## 5. Roast maths

All of this is implemented in `assets/chart.js`. Match its behaviour.

- **Sampling:** store every reading as `{ t, bt, et, heat, air, drum, target }`. `t` is seconds since charge, with decimals allowed. Readings before Charge are not stored in the roast, but are shown live.
- **Rate of rise (RoR):**
  - `ror(t) = (BT(t) − BT(t − w)) × 60 / w`, in °/min, where the window `w` is 30 s by default. Settings offers 15, 30 or 60 s.
  - Then take a centred moving average over 5 points.
  - Not shown, and not drawn, before TP + `w`.
  - The top readout shows the latest value to one decimal place.
- **Turning point:** the lowest BT after Charge.
  - It is confirmed once BT has stayed at least 1.0 °C above that minimum for 10 s.
  - On confirmation, the app marks `tp` at the minimum's time and temperature, with `auto: true`, and shows a toast: "Turning point marked · 1:08 · 91.0°".
- **Phases:**
  - Drying = Charge → Dry end.
  - Maillard = Dry end → First crack.
  - Development = First crack → Drop (or now, during the roast).
  - **DTR** = development ÷ total time.
  - The phase bar above the graph fills live, using `--p1`, `--p2` and `--p3`.
- **Weight loss** = (green − roasted) ÷ green × 100, to one decimal place.

**Acceptance criteria**
- Given `mock-data.js`, the app produces the same TP (1:08, 91.0°) and the same RoR values as `chart.js`, to within ±0.1.
- The phase times and DTR shown during and after the roast agree with each other.

## 6. Screens

### 01 Onboarding (`01-onboarding.html`)

Shown only when no machine is configured. There are four steps, with step dots at the top right.

1. **Which roaster.**
   - The only selectable card is **Kaleido M2 Lite**, labelled "Supported".
   - A second card, "Your roaster next?", links to the contributor guide. It is not selectable.
2. **Connect.**
   - USB or Bluetooth, with USB selected by default.
   - A device card goes from "Searching" to "Connected" and shows the port or the Bluetooth signal.
   - Live Bean and Air readings prove the probes work.
   - **Continue stays disabled until there is a first reading.**
   - A "Troubleshooting tips" link sits below.
3. **Make it yours.**
   - Temperature unit (°C / °F).
   - Theme (Dark / Light / System). It applies immediately.
   - **Usual batch size:** a free number in grams, 10–1000. The user can type it, and − / + changes it in steps of 10. Default 150 g; confirm the machine's real capacity (see Open questions).
   - Mark turning point automatically (on by default).
4. **Ready.**
   - A summary of the choices.
   - **Import from Artisan** and **Try a demo roast** appear as disabled cards with a "Coming soon" badge.
   - **Start using CalderaOS** saves the settings and opens the Roast screen in `IDLE`.

**Acceptance criteria**
- No account, email or network step.
- Back keeps choices already made.
- The batch field rejects non-numbers and keeps the value between 10 and 1000.
- The Coming-soon cards cannot be activated by mouse, keyboard or screen reader.

### 02 Roast (`02-roast.html`). This is the home screen

**Header:**
- CalderaOS wordmark.
- Machine pill with a status dot.
- Batch line: coffee · green weight · next batch number.
- **Automations** button with an "on / total" count.
- History and Settings buttons.
- No layout or customise controls in the MVP.

**Top row:**
- A status line: small, coloured by state.
- A large title: Idle, Preheating, the roast timer `m:ss`, or Cooling.
- Bean and Air readings. RoR is shown only while roasting.

**Graph card (left):**
- **Phase row:** Drying, Maillard and Development times plus DTR, on the left. Series toggles (Bean, Air, RoR, Reference) on the right. A toggle only hides or shows its line.
- **Phase bar:** a thin bar under the phase row, shown while roasting and cooling.
- **Graph:**
  - Temperature on the left axis, 60–270 °C. RoR on the right axis, 0–30 °/min. Time along the bottom, at least 12 min, extending as needed.
  - Bean is drawn thick, Air medium and RoR thin. The reference profile is dashed and grey.
  - Event markers sit on the bean curve with labels. A dotted "now" line has dots on the current values.
- **Before Charge:** the graph is empty apart from the reference curve, with the message "The graph starts when you press Charge".

**Below the graph:**
- **Before Charge:** "Roast again" chips for the last three roasts. Tapping one selects that roast's profile and coffee.
- **While roasting:** the user's **quick buttons** (§8).
- **The whole row is hidden when there is nothing to show** (for example, no quick buttons defined).

**Right column, IDLE and PREHEATING:**
- **Preheat** button, with a settings button beside it that opens the preheat popover (the same values as Settings → Preheat).
  - Pressing Preheat sends the preheat Heat, Air, Drum and Target values.
  - While preheating, the button reads "Stop preheat" with a progress fill.
  - When BT has been steady for 1 min, a toast says "Preheat ready · 200°" (this can be turned off).
- **Charge** button with a `Space` hint. Under it: "You can charge at any time, preheated or not."
- **Setup card:**
  - **Profile:** opens a picker with "No profile" plus the saved profiles. The choice sets the reference curve and which automation rules are active.
  - **Coffee:** free text, optional, pre-filled from the last roast.
  - **Green weight (g):** a typed number, with − / + in steps of 10. Pre-filled from Usual batch size.
- **Controls:** Heat, Air, Drum and Target rows. Heat, Air and Drum go from 0–100 in steps of 5. Target goes from 100–250 ° in steps of 5. Values sit in a right-aligned column so the digits line up.

**Right column, ROASTING:**
- **Next-stage button** (§4).
- **Drop** (`D`) and **Undo**.
- **Controls** (same rows as above).
- **Cool down:** sets Heat 0, Air 100, Drum 100.

**Right column, COOLING:**
- **Save roast.**
- **Roasted weight (g)**, with the weight loss computed live.
- **Notes.**
- Controls, which stay usable, with a line noting the cooling values.
- **Discard roast**, which asks for confirmation.

**Automations popover:**
- Lists the rules active for this roast: Safety, then Every roast, then the selected profile.
- Each rule shows its sentence, its status ("Armed", "Ran 6:31", "Off", "Always on") and an on/off switch. Safety rules have no switch.
- "Edit rules" opens screen 03.
- Switching a rule here affects this roast and is saved to the rule.

**Toasts:**
- Shown top centre for about 3.5 s, stacked.
- Used for the automatic TP, automation actions, preheat ready and saved roast.
- Safety alerts use the danger colour and stay until dismissed.

**Acceptance criteria**
- The full flow works with the mouse alone, and with the keyboard alone: Idle → Preheat → Stop preheat → Preheat → Charge → Dry end → First crack → Drop → Save → Idle.
- Readouts and graph update at least once a second with no visible jank. Drawing the graph takes under 16 ms per update on a mid-range tablet.
- Changing a control sends it to the machine and updates the value straight away. If an automation changes a value, the row updates and a toast says why.
- With no quick buttons, no empty row is left under the graph.
- Charging without a profile works. The reference curve and profile rules are then simply absent.

### 03 Profiles & automations (`03-automations.html`)

This is the most important setup screen. It has three columns.

**Left: rule sets.**
- **Safety:** always on and locked.
- **Every roast:** runs with or without a profile.
- One entry per **profile**, showing its reference roast and rule count.
- "+ New profile from a past roast", which picks a roast from History as the reference.

**Middle: the selected set.**
- Name and description. Profiles also get "Change reference".
- **Preview:** the reference roast's curve, with a numbered marker at the moment each rule *would* fire, computed with the same engine as the live roast. A legend shows "1 0:00, 2 4:30 …", or "would not run" or "off".
- The **rule list**, in evaluation order: number, sentence ("Bean ≥ 185°" / "Heat 45%"), name and on/off switch. Safety rules show "Always on".
- "+ Add rule" adds a rule to this set.

**Right: rule editor** for the selected rule. Changes apply straight away and update the preview.
- **Name.**
- **When:** Stage / Temperature / Time / RoR.
  - Stage: one of the six events.
  - Temperature: Bean or Air, ≥ or ≤, then a value.
  - Time: m:ss after an event.
  - RoR: ≥ or ≤ a value, after an event.
- **Then:** one or more actions.
  - "Set Heat / Air / Drum / Target to value", with − / + buttons.
  - "Alert" with a message.
  - Actions can be added and removed.
- **Options:** "Once per roast" or "Every time it's true", plus an on/off switch. Safety rules instead show their re-arm rule (hysteresis).
- **Duplicate** and **Delete rule.** Delete asks for confirmation, and Safety rules cannot be deleted.

**Acceptance criteria**
- Every rule built in the editor behaves the same in the live roast as in the preview, given the same data.
- A profile with no rules shows an empty state with an example.
- Rules persist after restarting the app.
- Safety rules can have their limit changed, but cannot be turned off or deleted.

### 04 History (`04-history.html`)

- **Table:** batch, date, coffee, profile, in → out weight, loss, total time, DTR. Newest first. Search by coffee, profile or notes. Clicking a row selects it.
- **Detail panel:**
  - The curve (Bean, Air, RoR).
  - Stats: total time, drop bean temperature, weight loss, the three phases with DTR.
  - The events list.
  - Notes, editable.
- **Exports:**
  - **PDF:** a one-page report with the curve, stats, events and notes.
  - **JSON:** the full roast file (§9).
  - **Log file:** CSV (§9).
- **Save as profile:** creates a profile whose reference is this roast.
- **Roast again:** opens Roast with this profile and coffee selected.
- A note that AI roast feedback is coming later, not a button.

**Acceptance criteria**
- The JSON export re-imports without loss. That is a round-trip test, even though import is not exposed in the UI yet.
- The log file opens cleanly in a spreadsheet.
- The PDF fits on one A4 or Letter page in both themes. It always prints on white.

### 05 Settings (`05-settings.html`)

| Section | Settings |
|---|---|
| Machine | Name and connection status, Reconnect, USB / Bluetooth, Forget machine (keeps roasts and reruns onboarding) |
| Preheat | Heat, Air, Drum and Target values (defaults 100 %, 30 %, 60 %, 200 °; see Open questions) · "Tell me when it's ready" · "Stop preheat if nobody charges": Never, 10, 20 or 30 min, default 20 |
| Roasting | Usual batch size (typed grams, 10–1000) · °C / °F · Auto turning point · RoR window 15, 30 or 60 s · Keyboard shortcut list |
| Quick buttons | List of label + command, with a live preview of what the command does (§8). Add and remove |
| Appearance | Dark / Light / System |
| Data | Roast folder (open, change) · Export everything as .zip · Import from Artisan, marked "Coming soon" |
| AI roast feedback | API key field, marked "Coming later" and disabled |
| About | Version, source code link |

**Acceptance criteria**
- Every setting is saved immediately and survives a restart.
- Changing the unit converts every displayed temperature, including the axes, rule editor and exports' display fields. Stored data stays in °C.

## 7. Automation engine

The live engine is in `02-roast.html` (`evalRules`) and the preview in `03-automations.html` (`preview`). Both must follow these rules.

### Rule format

```json
{
  "id": "p1_185",
  "set": "p_guji_light",
  "name": "Slow down before crack",
  "enabled": true,
  "locked": false,
  "trigger": { "type": "temp", "probe": "bt", "op": ">=", "value": 185 },
  "actions": [ { "type": "set", "channel": "heat", "value": 45 } ],
  "repeat": "once",
  "hysteresis": 5
}
```

**`set`** is one of:
- `"safety"`
- `"always"`
- a profile id

**`trigger`** is one of:
- `{ "type": "event", "event": "charge" | "tp" | "dry_end" | "fc_start" | "sc_start" | "drop" }`
- `{ "type": "temp", "probe": "bt" | "et", "op": ">=" | "<=", "value": number }`
- `{ "type": "time", "after": <event>, "seconds": number }`
- `{ "type": "ror", "op": ">=" | "<=", "value": number, "after": <event> }`

**`actions`** items are one of:
- `{ "type": "set", "channel": "heat" | "air" | "drum" | "target", "value": number }`
- `{ "type": "alert", "message": string, "level": "info" | "danger" }`

**`repeat`** is one of:
- `"once"`: once per roast
- `"while"`: fires each time the condition becomes true, and re-arms after it drops `hysteresis` below the value

### How the engine evaluates

1. **Active rules:** Safety, plus Every roast, plus the selected profile's set, filtered to `enabled`.
2. **When it runs:** evaluate on every new reading and immediately on every marked event. Rules are checked in list order. Within one evaluation, later actions win if two rules set the same control.
3. **Phases:**
   - Safety rules run in every state, including idle and preheat.
   - All other rules run only in `ROASTING`, plus `drop` event rules, which fire as the roast enters `COOLING`.
4. **Bean-temperature triggers arm only after the turning point.** At Charge the probe still reads the hot drum (around 200°), so "Bean ≥ 185°" would otherwise fire instantly. Air-temperature triggers have no such delay.
5. **Time and RoR triggers** start counting from their `after` event. If that event never happens, the rule never fires.
6. **The user always wins.**
   - A manual change after an automation is kept. "Once" rules never fire again in that roast.
   - Quick buttons count as manual changes.
7. **Feedback:** every firing shows a toast and is recorded in the roast file as `automationsRun: [{ ruleId, t, actions }]`.
8. **Default safety rule:** Air temperature ≥ 270 ° → Heat 0 % and a danger alert, re-arming 5 ° below. The limit is editable. Confirm a sensible value for the Kaleido (see Open questions).

**Acceptance criteria**
- Unit tests cover each trigger type, `once` vs `while`, hysteresis, arming after TP, and "user wins".
- On the mock roast, the Guji profile rules fire at 0:00, 4:30, 7:05 (Bean 185° after TP), 8:00 and 9:15. These are the same times the preview shows.
- Turning a rule off mid-roast stops it from firing for the rest of that roast.

## 8. Quick buttons

- Defined in **Settings → Quick buttons** as a label plus a command.
- They appear under the graph while roasting, and the row is hidden when there are none.
- **Grammar** (case-insensitive, spaces optional): a sequence of `<code><number>`.
  - `H` = Heat %, also written `B`.
  - `A` = Air %.
  - `D` = Drum %.
  - `T` = Target °.
  - Examples: `H40 T210`, `A70`, `B40T30`.
- Values are clamped to each control's range. If nothing valid can be parsed, Settings shows "No valid codes yet" and the button cannot be saved.
- Pressing a quick button applies all its values at once and shows a toast, e.g. "H40 T210 applied".

**Open point:** in `B40T30` the user wrote "temperature 30 %". The MVP treats `T` as a target **in degrees**. Decide whether a percentage form is needed.

## 9. Data and storage

Default folder: `~/Documents/CalderaOS/`, changeable in Settings.

```
CalderaOS/
  settings.json
  machines/kaleido-m2-lite.json      # connection, preheat values
  profiles/<profileId>.json          # { id, name, referenceRoastId, createdAt }
  rules/<setId>.json                 # array of rules (§7)
  roasts/2026/2026-12-20_048.json    # one file per roast
  roasts/2026/2026-12-20_048.log.csv
```

### Roast JSON (`format: "calderaos.roast"`, `version: 1`)

Download one from `04-history.html` to see a full example.

```json
{
  "format": "calderaos.roast", "version": 1,
  "id": "r_048", "batch": 48, "startedAt": "2026-12-20T10:42:00+02:00",
  "machine": { "id": "kaleido-m2-lite", "name": "Kaleido M2 Lite", "connection": "usb" },
  "coffee": "Ethiopia Guji natural", "greenWeightG": 150, "roastedWeightG": 130,
  "profileId": "p_guji_light", "referenceRoastId": "r_041",
  "units": { "temperature": "C", "time": "s" },
  "events": [ { "type": "charge", "t": 0, "bt": 200.0 }, { "type": "tp", "t": 68, "bt": 91.0, "auto": true } ],
  "automationsRun": [ { "ruleId": "p1_185", "t": 425, "actions": [ { "type": "set", "channel": "heat", "value": 45 } ] } ],
  "samples": [ { "t": 0, "bt": 200.0, "et": 228.0, "heat": 70, "air": 30, "drum": 60, "target": 250 } ],
  "notes": ""
}
```

### Log file (CSV)

Two comment lines, then a header row, then one row per sample:

```
# CalderaOS roast log v1
# roast=r_048 machine=kaleido-m2-lite started=2026-12-20T10:42:00+02:00
t_s,bt_c,et_c,ror_c_per_min,heat_pct,air_pct,drum_pct,target_c,event
0,200,228,,70,30,60,200,charge
```

### Saving while roasting

The roast is written to a temporary file at least every 5 s. If the app crashes or the computer sleeps, reopening offers "Recover unsaved roast from 10:42?".

### PDF report

Contents:
- Title (coffee, batch, date, machine).
- The curve.
- Stats: times, phases, DTR, drop temperature, weights, loss.
- Events table.
- Notes.
- The names of the automation rules that ran.

## 10. Quality bar

- **Offline:** the app makes zero network requests. Verify with a firewall or proxy during QA.
- **Accessibility:**
  - Text contrast at least 4.5:1 in both themes.
  - Full keyboard operation with visible focus.
  - Switches use `role="switch"`.
  - Icon buttons have labels.
  - Toasts are announced politely. Safety alerts are announced assertively.
- **Reliability:**
  - A 30-minute session with continuous readings shows no memory growth beyond 50 MB.
  - No lost samples when the app is in the background on desktop.
- **Motion:** respect "reduce motion". The progress fill and toasts must not animate when it is on.

## 11. Open questions

1. **Stack:** Tauri or Electron, plus the tablet build approach. Decide before starting machine integration.
2. **Kaleido protocol:** confirm the commands, rates and channel ranges, including whether Target is in °C and its true min/max, and the drum speed range.
3. **Kaleido M2 Lite capacity:** this sets the batch-size limits and a sensible default. 150 g is a placeholder.
4. **Preheat defaults:** 100 % / 30 % / 60 % / 200 ° are placeholders. Ask Kaleido owners.
5. **Safety limit:** the air-temperature cut-off for the M2 Lite. 270 ° is a placeholder.
6. **`T` in quick buttons:** degrees only, or also a percentage form?
7. **After Drop:** the MVP uses a simple Cooling panel. Should there also be a cooling timer goal (e.g. "stop cooling at 40°")?
