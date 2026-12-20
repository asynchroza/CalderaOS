import { useState } from "react";
import type { RoastSummary } from "../ipc/bindings/RoastSummary";
import { Dialog } from "../components/ui";
import { batchNumber, shortDate } from "../lib/format";

export function RoastPicker({ title, roasts, confirm, onPick, onClose }: {
  title: string;
  roasts: RoastSummary[];
  confirm: string;
  onPick: (roastId: string) => void;
  onClose: () => void;
}) {
  const [id, setId] = useState(roasts[0]?.id ?? "");
  return (
    <Dialog title={title} onClose={onClose}>
      {roasts.length === 0 ? (
        <p className="muted">Save a roast first.</p>
      ) : (
        <label className="field">
          Past roast
          <select className="sel" value={id} onChange={(e) => setId(e.target.value)}>
            {roasts.map((r) => (
              <option key={r.id} value={r.id}>{batchNumber(r.batch)} · {shortDate(r.startedAt)} · {r.coffee || "Unnamed"}</option>
            ))}
          </select>
        </label>
      )}
      <div className="row" style={{ justifyContent: "flex-end", marginTop: 16 }}>
        <button type="button" className="btn-ghost" onClick={onClose}>Cancel</button>
        {roasts.length > 0 && <button type="button" className="btn on-s2" onClick={() => onPick(id)}>{confirm}</button>}
      </div>
    </Dialog>
  );
}
