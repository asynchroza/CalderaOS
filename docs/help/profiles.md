# Making a profile

A **profile** is a recipe for a roast. It has two parts:

- a **curve**: how hot the beans should be at each moment;
- a **plan**: what to set **Heat**, **Air** and **Drum** to, and when.

CalderaOS can follow a profile and run the roaster for you. See **Roasting with a profile**.

## Make one from a roast you liked

1. Open **History** and pick the roast.
2. Press **Save as profile**.
3. Check the curve and the steps, give it a name and press **Save profile**.

The plan repeats what you did during that roast, with small wobbles left out.

## Create your own profile

1. Open **Automations** and press **+ New profile**.
2. Under **Start from**, pick **Blank**, **Light filter**, **Omni** or **Espresso**.
3. Change the curve and the steps.
4. Give it a name and press **Save profile**.

The starting heat values are only a guess. Adjust them for your roaster and how much you roast.

## Shape the curve

The curve runs through points: **Charge**, **Turning point**, **Dry end**, **First crack** and
**Drop**.

- Drag a point on the graph, or use **−** and **+** beside it to change its time or temperature.
- Click the curve, or press **+ Point**, to add your own point. Press **×** beside it to remove it.
- **Copy a past roast** takes the curve from a roast and keeps your plan.

Points must be at least 15 seconds apart, between 60 and 260 °C, and Drop can be no later than 15:00.

The **Charge** point also sets the preheat temperature.

## Add steps to the plan

Heat, Air and Drum each have a list of steps. Press **+ Step** to add one and **×** to remove it.

Each step says **when** and **how much**:

- **TIME** is a time after charge, such as 4:00.
- **STAGE** is a moment in the roast, such as First crack. The step happens when that moment really
  happens, even if it is early or late.

Press **TIME** or **STAGE** to switch between the two. Use **−** and **+** to change the value.

## HOLD and RAMP

Each step is either **HOLD** or **RAMP**. Press the word to switch.

- **HOLD** keeps the value until the next step, then jumps to the new one.
- **RAMP** slides gradually from this value to the next one.

For example, Heat 90 % at 0:00 and Heat 60 % at 6:00:

| Set to | At 3:00 the heat is |
|---|---|
| HOLD | still 90 % |
| RAMP | 75 %, half way down |

If a ramp leads to a stage that comes early, the value jumps. If the stage comes late, the ramp
waits at its end value.

## How Auto works

A **Heat** step can be **Auto** instead of a number. Tap the value to switch. Air and Drum cannot be
Auto.

With Auto, CalderaOS chooses the heat itself to keep the beans on your curve. It looks a little way
ahead, because the temperature probe is slow to react. It raises the heat if the beans are going to
fall below the curve and lowers it if they are going to rise above it, a little at a time. It starts
after the turning point.

Without Auto, the heat follows your numbers even if the beans drift away from the curve.

**Auto has never run on a real roaster.** Watch it closely and be ready to take over.

## The other settings

- **Stay within:** how wide the shaded band around the curve is on the graph. It does not change how
  hard Auto works.
- **Start when beans go in:** the roast starts by itself when you add the beans during preheat.

## Changing a profile later

Pick it under **Automations** and press **Edit profile**.

Profiles are numbered in versions. Once you have roasted with a version, it is kept as it was, and
your next change makes a new one. History shows the version each roast used. Press **Versions** to
see what changed between any two.
