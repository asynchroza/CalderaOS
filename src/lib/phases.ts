// Where each phase sits on the roast's clock. Only arranges what Rust worked out (`Phases`).
import type { Phases } from "../ipc/bindings/Phases";

export interface Span {
  from: number;
  to: number;
}

export interface PhaseSpans {
  drying: Span | null;
  maillard: Span | null;
  development: Span | null;
}

/** A phase that never started, or has no length, has no span. */
export function phaseSpans(p: Phases): PhaseSpans {
  const fcFrom = p.development == null ? null : p.total - p.development;
  const keep = (from: number, to: number): Span | null => (to - from > 0 ? { from, to } : null);
  const dry = p.drying ?? 0;
  return {
    drying: keep(0, Math.min(dry, fcFrom ?? Infinity)),
    maillard: p.maillard == null ? null : keep(dry, dry + p.maillard),
    development: fcFrom == null ? null : keep(fcFrom, p.total),
  };
}
