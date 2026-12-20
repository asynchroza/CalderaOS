// What is said aloud for each event. Words only; Rust does the speaking.
import type { ConnectionState } from "../ipc/bindings/ConnectionState";
import type { Cue } from "../ipc/bindings/Cue";
import type { EventType } from "../ipc/bindings/EventType";
import type { Notice } from "../ipc/bindings/Notice";
import type { Speech } from "../ipc/bindings/Speech";
import type { TempUnit } from "../ipc/bindings/TempUnit";
import { CHANNELS, toUnit } from "./format";
import { driftText } from "./thermal";

export interface Spoken {
  text: string;
  /** Cuts off whatever is being said. */
  urgent: boolean;
}

/** What can be filled into the wording. Temperatures are °C. */
export interface SpeechValues {
  temp?: number | null;
  air?: number | null;
  target?: number | null;
  /** Seconds since charge. */
  time?: number | null;
  rule?: string;
  message?: string;
  control?: string;
}

export const VARIABLES: { name: keyof SpeechValues; meaning: string; example: string }[] = [
  { name: "temp", meaning: "Bean temperature at that moment", example: "91 degrees" },
  { name: "air", meaning: "Air temperature at that moment", example: "228 degrees" },
  { name: "target", meaning: "The Target setting", example: "200 degrees" },
  { name: "time", meaning: "Time since Charge", example: "6 minutes 12 seconds" },
  { name: "rule", meaning: "Name of the automation (Automation only)", example: "Slow down before crack" },
  { name: "message", meaning: "The alert's message (Alerts only)", example: "Listen for first crack" },
  { name: "control", meaning: "The control that failed (A control could not be set only)", example: "Heat" },
];

interface CueInfo {
  cue: Cue;
  label: string;
  /** The usual wording. */
  words: string;
  /** Filled in when trying the cue out. */
  sample: SpeechValues;
}

export const CUES: CueInfo[] = [
  { cue: "charge", label: "Charge", words: "Beans are in. Charged at {temp}", sample: { temp: 200, time: 0 } },
  { cue: "turning_point", label: "Turning point", words: "Turning point reached at {temp}", sample: { temp: 91, time: 68 } },
  { cue: "dry_end", label: "Dry end", words: "Dry end reached at {temp}", sample: { temp: 160, time: 270 } },
  { cue: "first_crack", label: "First crack", words: "First crack has started at {temp}", sample: { temp: 196, time: 480 } },
  { cue: "second_crack", label: "Second crack", words: "Second crack has started at {temp}", sample: { temp: 224, time: 600 } },
  { cue: "drop", label: "Drop", words: "Beans dropped at {temp}, after {time}", sample: { temp: 212, time: 612 } },
  { cue: "drop_due", label: "Time to drop (profiles)", words: "Drop the beans now", sample: { temp: 208, time: 585 } },
  { cue: "preheat_ready", label: "Preheat ready", words: "Preheat is ready at {target}", sample: { temp: 199, target: 200 } },
  { cue: "preheat_stopped", label: "Preheat stopped on its own", words: "Preheat was switched off, because no beans were charged", sample: {} },
  { cue: "automation", label: "Automation ran", words: "Running your automation, {rule}", sample: { rule: "Slow down before crack" } },
  { cue: "alert", label: "Alerts", words: "Heads up. {message}", sample: { message: "Listen for first crack" } },
  { cue: "disconnected", label: "Roaster disconnected", words: "I have lost the connection to the roaster", sample: {} },
  { cue: "reconnected", label: "Roaster reconnected", words: "The roaster is connected again", sample: {} },
  { cue: "write_failed", label: "A control could not be set", words: "Sorry, I could not change the {control} setting", sample: { control: "Heat" } },
];

const count = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

function spokenTime(seconds: number) {
  const s = Math.max(0, Math.round(seconds));
  const parts = [s >= 60 ? count(Math.floor(s / 60), "minute") : "", s % 60 ? count(s % 60, "second") : ""];
  return parts.filter(Boolean).join(" ") || "0 seconds";
}

/** Puts the values into the wording. A name that is not a variable is left as typed. */
export function fill(words: string, values: SpeechValues, unit: TempUnit) {
  return words.replace(/\{(\w+)\}/g, (typed, name: string) => {
    if (!VARIABLES.some((v) => v.name === name)) return typed;
    const value = values[name as keyof SpeechValues];
    if (typeof value === "string") return value;
    if (name === "time") return value == null ? "an unknown time" : spokenTime(value);
    if (name === "temp" || name === "air" || name === "target") {
      return value == null ? "an unknown temperature" : `${Math.round(toUnit(value, unit))} degrees`;
    }
    return "";
  });
}

export const cueOn = (speech: Speech, cue: Cue) => speech.cues[cue]?.on ?? true;

/** Your wording for a cue, or the usual one. */
export const wording = (speech: Speech, cue: Cue) => speech.cues[cue]?.text.trim() || CUES.find((c) => c.cue === cue)!.words;

const STAGES: Record<EventType, Cue> = {
  charge: "charge",
  tp: "turning_point",
  dry_end: "dry_end",
  fc_start: "first_crack",
  sc_start: "second_crack",
  drop: "drop",
};

function say(speech: Speech, cue: Cue, values: SpeechValues, unit: TempUnit, urgent = false): Spoken | null {
  if (!speech.enabled || !cueOn(speech, cue)) return null;
  return { text: fill(wording(speech, cue), values, unit), urgent };
}

/** `now` is the roast at this moment; the notice's own figures take precedence. */
export function spokenNotice(n: Notice, speech: Speech, unit: TempUnit, now: SpeechValues = {}): Spoken | null {
  switch (n.kind) {
    case "marked":
      // An estimate is not something to announce as fact.
      return n.estimated ? null : say(speech, STAGES[n.event], { ...now, temp: n.bt, time: n.t }, unit);
    case "drop_due":
      return say(speech, "drop_due", { ...now, temp: n.bt, time: n.t }, unit, true);
    case "turning_point":
      return say(speech, "turning_point", { ...now, temp: n.bt, time: n.t }, unit);
    case "preheat_ready":
      return say(speech, "preheat_ready", { ...now, target: n.target }, unit);
    case "preheat_timed_out":
      return say(speech, "preheat_stopped", now, unit);
    case "rule_fired":
      return say(speech, "automation", { ...now, rule: n.rule.name }, unit);
    case "alert":
      return say(speech, "alert", { ...now, message: n.message }, unit, n.level === "danger");
    case "drifting":
      return say(speech, "alert", { ...now, message: driftText(n.drift, unit).replace(/°/g, " degrees").replace(/ s /g, " seconds ").replace(/·/g, ",") }, unit);
    case "write_failed":
      return say(speech, "write_failed", { ...now, control: CHANNELS[n.channel] }, unit);
    default:
      return null;
  }
}

export function spokenConnection(before: ConnectionState, after: ConnectionState, speech: Speech, unit: TempUnit, now: SpeechValues = {}): Spoken | null {
  if (before === "connected" && after === "reconnecting") return say(speech, "disconnected", now, unit);
  if (before === "reconnecting" && after === "connected") return say(speech, "reconnected", now, unit);
  return null;
}
