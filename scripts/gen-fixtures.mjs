// Runs the reference maths in docs/spec/assets and writes golden fixtures for the Rust port.
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import vm from "node:vm";

const window = {};
const ctx = vm.createContext({ window, document: {} });
for (const f of ["mock-data.js", "chart.js"]) {
  vm.runInContext(readFileSync(new URL(`../docs/spec/assets/${f}`, import.meta.url), "utf8"), ctx);
}
const { CALDERA_MOCK: M, CalderaChart: C } = window;
const pack = (r) => {
  // The mock events carry TP at 1:08, the middle of the flat minimum; detectTP returns its
  // first sample (1:06). The spec says 1:08, and the reference chart draws RoR from the event.
  const tp = r.events.find((e) => e.type === "tp");
  return {
    samples: r.samples,
    events: r.events,
    tp,
    ror: Object.fromEntries([15, 30, 60].map((w) => [w, C.computeRoR(r.samples, { startT: tp.t, windowSec: w })])),
    phases: C.phases(r.events),
  };
};
const out = new URL("../crates/caldera-core/tests/fixtures/", import.meta.url);
mkdirSync(out, { recursive: true });
writeFileSync(new URL("mock.json", out), JSON.stringify({ roast: pack(M.roast), reference: pack(M.reference), liveFeed: M.liveFeed }));
console.log("wrote", out.pathname);
