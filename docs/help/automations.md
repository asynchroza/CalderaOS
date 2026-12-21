# Automations

An **automation** is a rule: **when** something happens, **then** do something. For example, "At
First crack, set Heat to 40 %".

## Where rules run

Open **Automations**. Rules are kept in groups:

- **Safety:** always on, for every roast.
- **Every roast:** run whatever profile you use.
- **A profile's own rules:** run only when that profile is selected.

## Add a rule

1. Pick a group on the left.
2. Press **+ Add rule**.
3. Choose **When** and **Then** on the right.

Changes are saved straight away.

## When

- **Stage:** the roast reaches a stage, such as Dry end or Drop.
- **Temperature:** the bean or air temperature goes above or below a number.
- **Time:** some time after a stage, such as 1:00 after First crack.
- **RoR:** the rate of rise goes above or below a number, after a stage.

Bean temperature rules wait until after the turning point, because the probe reads high when the
beans first go in.

## Then

- **+ Set a control:** change Heat, Air, Drum, Target or the cooling tray fan.
- **+ Alert:** show a message.

One rule can do several things.

## Once or every time

Temperature and RoR rules can run **Once per roast** or **Every time it's true**.

## Check a rule before you roast

The graph at the top shows where each rule would have run on a past roast.

## Turn rules on and off

Use the switch beside a rule. On the **Roast** screen, the **Automations** button shows the rules for
this roast and whether each one has run.

## Rules that come with the app

| Rule | What it does |
|---|---|
| Target at charge | Sets Target to 230 °C when you charge |
| Cool down after drop | Heat off, Air and Drum to 100 %, cooling tray fan on |
| Air temperature limit | Turns the heat off at 270 °C air temperature |

You can change or delete the first two. The air temperature limit cannot be turned off.

## Rules while following a profile

The plan is in charge of Heat, Air and Drum, so your rules cannot change them while the plan is
running them. Alerts still show. Safety rules always win.
