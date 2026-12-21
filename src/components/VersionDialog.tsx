// The versions of one profile, and what differs between any two.
import { useEffect, useState } from "react";
import * as api from "../ipc/api";
import type { ProfileVersion } from "../ipc/bindings/ProfileVersion";
import { batchNumber, shortDate } from "../lib/format";
import { compareVersions } from "../lib/versions";
import { attempt, useStore } from "../store";
import { Dialog } from "./ui";

interface Props {
  profileId: string;
  name: string;
  /** The version to compare against the latest, when opened from a roast. */
  from?: number;
  onClose: () => void;
}

export function VersionDialog({ profileId, name, from, onClose }: Props) {
  const library = useStore((s) => s.library)!;
  const [versions, setVersions] = useState<ProfileVersion[] | null>(null);
  const [picked, setPicked] = useState<[number, number] | null>(null);

  useEffect(() => {
    let current = true;
    void attempt(api.profileVersions(profileId)).then((v) => current && setVersions(v ?? []));
    return () => {
      current = false;
    };
  }, [profileId]);

  const unit = library.settings.unit;
  const numbers = versions?.map((v) => v.profile.revision) ?? [];
  const latest = numbers[numbers.length - 1];
  const start = from !== undefined && from !== latest && numbers.includes(from) ? from : numbers[numbers.length - 2];
  const [a, b] = picked ?? [start, latest];
  const before = versions?.find((v) => v.profile.revision === a);
  const after = versions?.find((v) => v.profile.revision === b);

  const of = library.roasts.filter((r) => r.profileId === profileId);
  const list = (roasts: typeof of) => roasts.map((r) => batchNumber(r.batch)).reverse().join(", ");
  const roastedAs = (revision: number) => {
    const run = list(of.filter((r) => r.profileRevision === revision));
    return run ? `Roasted as ${run}` : "Not roasted";
  };
  const unrecorded = list(of.filter((r) => r.profileRevision == null));
  const roastName = (id: string) => {
    const r = library.roasts.find((x) => x.id === id);
    return r ? batchNumber(r.batch) : "a deleted roast";
  };
  const machineName = (id: string) => library.machines.find((m) => m.id === id)?.name ?? id;
  const sections = before && after ? compareVersions(before, after, unit, roastName, machineName) : [];

  const select = (label: string, value: number, onChange: (n: number) => void) => (
    <div className="stack" style={{ flex: "1 1 200px", gap: 4, alignSelf: "flex-start" }}>
      <label className="field">
        {label}
        <select className="sel" value={value} onChange={(e) => onChange(Number(e.target.value))}>
          {versions!.map((v) => (
            <option key={v.profile.revision} value={v.profile.revision}>Version {v.profile.revision} · {shortDate(v.savedAt)}</option>
          ))}
        </select>
      </label>
      <span className="xs muted">{roastedAs(value)}</span>
    </div>
  );

  return (
    <Dialog title={`Versions of ${name}`} onClose={onClose}>
      <div className="stack" style={{ gap: 12 }}>
        {versions === null ? (
          <p className="muted">Opening…</p>
        ) : !before || !after ? (
          <p className="small muted">Only one version so far. Once it has been roasted, the next change to the profile makes a new one.</p>
        ) : (
          <>
            <div className="wrap-row">
              {select("Compare", a, (n) => setPicked([n, b]))}
              {select("With", b, (n) => setPicked([a, n]))}
            </div>
            {sections.length === 0 && <p className="small muted">Nothing differs.</p>}
            {sections.map((s) => (
              <table key={s.title} className="diff" aria-label={s.title}>
                <thead>
                  <tr><th scope="col">{s.title}</th><th scope="col">Version {a}</th><th scope="col">Version {b}</th></tr>
                </thead>
                <tbody>
                  {s.changes.map((c, i) => (
                    <tr key={i}>
                      <th scope="row">{c.label}</th>
                      <td>{c.before ?? <span className="muted">—</span>}</td>
                      <td>{c.after ?? <span className="muted">Removed</span>}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            ))}
          </>
        )}
        {unrecorded && <p className="xs muted">{unrecorded}: saved before versions were recorded.</p>}
        <div className="row" style={{ justifyContent: "flex-end" }}>
          <button type="button" className="btn on-s2" onClick={onClose}>Close</button>
        </div>
      </div>
    </Dialog>
  );
}
