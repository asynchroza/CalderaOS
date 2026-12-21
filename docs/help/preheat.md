# Preheating and batches

## What preheat does

**Preheat** sets Heat, Air, Drum and Target to your preheat values. It never starts by itself. Change
the values with the sliders button beside **Preheat**, or under **Settings → Preheat**.

When you follow a profile, the preheat temperature comes from the profile.

## Ready to charge

The bean temperature settles long before the drum is hot right through. CalderaOS also watches the
air temperature and says **Ready to charge** when:

- the bean temperature has settled;
- the air temperature has held still for a minute;
- with a profile made from a roast, the air is close to what it was when that roast was charged.

You can charge earlier. CalderaOS says so and records it.

## Why the second batch runs faster

The drum keeps heat from the roast before, so the same settings roast faster. You can preheat a
little lower for later batches under **Settings → Batch to batch**. It is off until you set it.

A batch counts as a later one if it starts within an hour of the last drop, unless you cooled the
machine down.

If it never says ready because the air stays too warm, your reference roast was probably charged on a
colder drum. Set a lower preheat for later batches, or pick another reference.

## The reference roast

A profile's **reference roast** is the one it is compared with. Choose it under **Automations →
Change reference**.

## Ahead or behind

While following a profile, CalderaOS compares the roast with the reference as it goes. It warns you
if you are some seconds ahead or behind, or noticeably hotter or colder. Set how much it takes under
**Settings → Batch to batch**.
