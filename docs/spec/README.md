# CalderaOS MVP: design handoff

CalderaOS is open-source, cross-platform software for roasting coffee at home. It connects to your roaster over USB or Bluetooth, shows live bean temperature, air temperature and rate of rise, and helps you mark roast stages and run small automations. It works fully offline. There is no login.

This folder holds **clickable HTML prototypes** of every MVP screen and the **specification** that describes how each part must behave.

- `SPEC.md` is the source of truth. If a prototype and the spec disagree, the spec wins.
- The prototypes show layout, styling and behaviour. They are not production code. The roast maths in `assets/chart.js` and the automation engine in `02-roast.html` are reference implementations whose **behaviour** the app must match.

## How to open

Open `index.html` in any browser. No server or internet connection is needed. Each screen has a yellow **Prototype** bar in the bottom-right corner (theme switch, simulation speed and similar). It is not part of the product.

## Files

| File | What it is |
|---|---|
| `index.html` | List of screens |
| `01-onboarding.html` | First launch: pick machine, connect, defaults, done |
| `02-roast.html` | The home screen. Idle → Preheating → Roasting → Cooling, with a working simulation of a roast, auto turning point and automations |
| `03-automations.html` | Profiles & automations: rule sets, rule editor, preview of where rules fire on the reference roast |
| `04-history.html` | Past roasts, roast detail, PDF / JSON / log export. The JSON and log buttons download real files in the spec's formats |
| `05-settings.html` | Machine, preheat, roasting defaults, quick buttons, theme, data |
| `assets/tokens.css` | Design tokens (both themes) and shared components |
| `assets/chart.js` | Reference implementation: chart drawing, RoR, turning-point detection, phases |
| `assets/mock-data.js` | Mock roast in the spec's data format |
| `assets/rules.js` | Default automation rules in the spec's rule format |
| `assets/app.js` | Prototype helpers (theme, switches, steppers) |

## MVP scope

**In:**
- Kaleido M2 Lite only, over USB and Bluetooth
- Onboarding without an account
- One roast screen covering idle, preheat, roast and cooling
- Next-stage button: Charge → Dry end → First crack → Second crack → Drop
- Turning point marked automatically
- Live BT, ET and RoR
- Manual controls: Heat, Air, Drum, Target temp
- Preheat button with configurable values (preheat never starts by itself)
- Quick buttons defined in Settings (`H40 T210`)
- Profiles with a reference curve
- Automations: per profile, every roast, and safety
- History with PDF, JSON and log export
- Light and dark themes
- °C / °F

**Out (shown as "Coming soon" or not shown):**
- Moving or arranging UI elements (layout editor)
- Custom themes
- Import from Artisan
- Demo roast without a machine
- AI roast feedback with your own API key
- Other roasters
- Comparing roasts
- Full automation (following a profile on its own)
- Phone layout

## Names used everywhere

| CalderaOS name | Meaning | Kaleido label | Quick-button code |
|---|---|---|---|
| Bean (BT) | Bean temperature probe | BT | – |
| Air (ET) | Environment / air temperature probe | ET | – |
| RoR | Rate of rise of bean temperature, °/min | – | – |
| Heat | Heater power, % | HP | `H` (also `B`) |
| Air (control) | Fan / airflow, % | FC | `A` |
| Drum | Drum speed, % | RC | `D` |
| Target | Temperature setpoint, ° | SV | `T` |

"Air" means both the air temperature reading and the airflow control. The UI always makes clear which one: a reading in the top row, a control in the right column.
