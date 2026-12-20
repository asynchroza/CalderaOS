import type { Notice } from "../ipc/bindings/Notice";
import type { TempUnit } from "../ipc/bindings/TempUnit";
import { describeRule } from "./describe";
import { CHANNELS, EVENTS, batchNumber, clock, temp } from "./format";
import { driftText, waitingText } from "./thermal";

/** The toast for a notice; `null` for those that show some other way. */
export function noticeText(n: Notice, unit: TempUnit): { text: string; danger: boolean } | null {
  const info = (text: string) => ({ text, danger: false });
  const bad = (text: string) => ({ text, danger: true });
  switch (n.kind) {
    case "marked":
      if (n.estimated) return info(`First crack estimated at ${clock(n.t)} · tap if you heard it`);
      // Otherwise the marker on the graph says it.
      return n.auto ? info(`${EVENTS[n.event]} · ${clock(n.t)} · auto`) : null;
    case "follow_started":
      return info(`${n.detected ? "Charge detected" : "Charged"} · following ${n.profile}`);
    case "charge_cancelled":
      return info("That didn't look like a charge");
    case "follow_stopped":
      return bad("Roaster lost, so the profile stopped. Press Follow profile again to resume.");
    case "control_paused":
      return info(`${CHANNELS[n.channel]} paused · the rest keeps following`);
    case "drop_due":
      return info(`Drop now · bean at ${temp(n.bt, unit)}`);
    case "turning_point":
      return info(`Turning point marked · ${clock(n.t)} · ${temp(n.bt, unit)}`);
    case "rule_fired": {
      const d = describeRule(n.rule, unit);
      return info(`Automation · ${d.when} → ${d.then}`);
    }
    case "undone_kept_rules":
      return info(`${EVENTS[n.event]} undone · not reverted, as they had already run: ${n.rules.join(", ")}`);
    case "alert":
      return n.level === "danger" ? bad(n.message) : info(n.message);
    case "preheat_ready":
      return info(`Preheat ready · ${temp(n.target, unit, 0)}`);
    case "preheat_timed_out":
      return info("Preheat stopped because nobody charged");
    case "charged_early":
      return info(`Charged before ready: ${waitingText(n.waiting, null, unit).toLowerCase()}`);
    case "drifting":
      return info(driftText(n.drift, unit));
    case "cooldown_started":
      return info("Cooling down · Heat off");
    case "cooldown_stopped":
      return info(`Cooling stopped · Air ${Math.round(n.air)}% and Drum ${Math.round(n.drum)}% left as they are`);
    case "cooldown_interrupted":
      return info(`Cooling stopped · you changed ${CHANNELS[n.channel]}`);
    case "cooldown_done":
      return info("Machine cooled · Heat, Air and Drum off");
    case "cooldown_stalled":
      return bad("The roaster isn't responding to cooling commands");
    case "quick_applied":
      return info(`${n.command} applied`);
    case "write_failed":
      return bad(`Could not set ${CHANNELS[n.channel]}. Showing the roaster's value.`);
    case "not_connected":
      return bad("The roaster is disconnected, so it can't be controlled.");
    case "saved":
      return info(`Roast ${batchNumber(n.batch)} saved`);
    case "error":
      return bad(n.message);
  }
}
