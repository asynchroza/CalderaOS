import type { Notice } from "../ipc/bindings/Notice";
import type { TempUnit } from "../ipc/bindings/TempUnit";
import { describeRule } from "./describe";
import { CHANNELS, batchNumber, clock, temp } from "./format";

/** The toast for a notice; `null` for those that show some other way. */
export function noticeText(n: Notice, unit: TempUnit): { text: string; danger: boolean } | null {
  const info = (text: string) => ({ text, danger: false });
  const bad = (text: string) => ({ text, danger: true });
  switch (n.kind) {
    case "marked":
      return null; // the marker on the graph says it
    case "turning_point":
      return info(`Turning point marked · ${clock(n.t)} · ${temp(n.bt, unit)}`);
    case "rule_fired": {
      const d = describeRule(n.rule, unit);
      return info(`Automation · ${d.when} → ${d.then}`);
    }
    case "alert":
      return n.level === "danger" ? bad(n.message) : info(n.message);
    case "preheat_ready":
      return info(`Preheat ready · ${temp(n.target, unit, 0)}`);
    case "preheat_timed_out":
      return info("Preheat stopped because nobody charged");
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
