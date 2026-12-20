/* Default automation rules used by the prototypes. Schema: SPEC.md → "Automation rule". */
window.CALDERA_RULES = [
  { id: "safety_et", set: "safety", locked: true, enabled: true, name: "Air temperature limit",
    trigger: { type: "temp", probe: "et", op: ">=", value: 270 },
    actions: [{ type: "set", channel: "heat", value: 0 }, { type: "alert", message: "Air above 270° — heat cut to 0%", level: "danger" }],
    repeat: "while", hysteresis: 5 },
  { id: "g_drop_cool", set: "always", enabled: true, name: "Cool down after drop",
    trigger: { type: "event", event: "drop" },
    actions: [{ type: "set", channel: "heat", value: 0 }, { type: "set", channel: "air", value: 100 }, { type: "set", channel: "drum", value: 100 }], repeat: "once" },
  { id: "p1_charge", set: "p_guji_light", enabled: true, name: "Full power at charge",
    trigger: { type: "event", event: "charge" },
    actions: [{ type: "set", channel: "target", value: 250 }, { type: "set", channel: "heat", value: 70 }], repeat: "once" },
  { id: "p1_dry", set: "p_guji_light", enabled: true, name: "Ease off after drying",
    trigger: { type: "event", event: "dry_end" },
    actions: [{ type: "set", channel: "heat", value: 60 }], repeat: "once" },
  { id: "p1_185", set: "p_guji_light", enabled: true, name: "Slow down before crack",
    trigger: { type: "temp", probe: "bt", op: ">=", value: 185 },
    actions: [{ type: "set", channel: "heat", value: 45 }], repeat: "once" },
  { id: "p1_fc", set: "p_guji_light", enabled: true, name: "Open up at first crack",
    trigger: { type: "event", event: "fc_start" },
    actions: [{ type: "set", channel: "heat", value: 35 }, { type: "set", channel: "air", value: 60 }], repeat: "once" },
  { id: "p1_dev", set: "p_guji_light", enabled: true, name: "Development reminder",
    trigger: { type: "time", after: "fc_start", seconds: 75 },
    actions: [{ type: "alert", message: "1:15 into development — get ready to drop", level: "info" }], repeat: "once" },
  { id: "p1_210", set: "p_guji_light", enabled: false, name: "Drop alert",
    trigger: { type: "temp", probe: "bt", op: ">=", value: 210 },
    actions: [{ type: "alert", message: "Bean at 210° — ready to drop", level: "info" }], repeat: "once" }
];
window.CALDERA_PROFILES = [
  { id: "p_guji_light", name: "Guji natural – light filter", referenceRoastId: "r_041", meta: "Reference #041 · 9:30" },
  { id: "p_colombia", name: "Colombia washed – omni", referenceRoastId: "r_042", meta: "Reference #042 · 10:20" },
  { id: "p_brazil", name: "Brazil – espresso", referenceRoastId: "r_043", meta: "Reference #043 · 11:35" }
];
/* Human-readable sentence for a rule, used in lists. */
window.describeRule = function (r) {
  var ev = { charge: "Charge", tp: "Turning point", dry_end: "Dry end", fc_start: "First crack", sc_start: "Second crack", drop: "Drop" };
  var ch = { heat: "Heat", air: "Air", drum: "Drum", target: "Target" };
  var t = r.trigger, when;
  if (t.type === "event") when = "At " + ev[t.event];
  else if (t.type === "temp") when = (t.probe === "bt" ? "Bean " : "Air ") + (t.op === ">=" ? "≥ " : "≤ ") + t.value + "°";
  else if (t.type === "time") { var m = Math.floor(t.seconds / 60) + ":" + String(t.seconds % 60).padStart(2, "0"); when = m + " after " + ev[t.after]; }
  else if (t.type === "ror") when = "RoR " + (t.op === ">=" ? "≥ " : "≤ ") + t.value + "°/min";
  var then = r.actions.map(function (a) {
    if (a.type === "set") return ch[a.channel] + " " + a.value + (a.channel === "target" ? "°" : "%");
    if (a.type === "alert") return "Alert: " + a.message;
    return a.type;
  }).join(" · ");
  return { when: when, then: then };
};
