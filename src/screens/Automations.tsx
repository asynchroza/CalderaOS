// Rule sets, the rules in one of them, and where each would fire on a past roast
// (docs/spec/03-automations.html).
import { useEffect, useState } from "react";
import * as api from "../ipc/api";
import type { PreviewResult } from "../ipc/bindings/PreviewResult";
import type { RoastDetail } from "../ipc/bindings/RoastDetail";
import type { RoastSummary } from "../ipc/bindings/RoastSummary";
import type { Rule } from "../ipc/bindings/Rule";
import { RoastChart } from "../components/RoastChart";
import { Dialog, Switch, TopBar } from "../components/ui";
import { describeRule } from "../lib/describe";
import { batchNumber, clock, shortDate } from "../lib/format";
import { attempt, useStore } from "../store";
import { RuleEditor } from "./RuleEditor";

const newId = () => `r_${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;

function RoastPicker({ title, roasts, askName, onPick, onClose }: {
  title: string;
  roasts: RoastSummary[];
  askName: boolean;
  onPick: (roastId: string, name: string) => void;
  onClose: () => void;
}) {
  const [id, setId] = useState(roasts[0]?.id ?? "");
  const [name, setName] = useState("");
  const chosen = roasts.find((r) => r.id === id);
  return (
    <Dialog title={title} onClose={onClose}>
      {roasts.length === 0 ? (
        <p className="muted">Save a roast first. A profile follows the curve of a past roast.</p>
      ) : (
        <div className="stack" style={{ gap: 12 }}>
          <label className="field">
            Reference roast
            <select className="sel" value={id} onChange={(e) => setId(e.target.value)}>
              {roasts.map((r) => (
                <option key={r.id} value={r.id}>{batchNumber(r.batch)} · {shortDate(r.startedAt)} · {r.coffee || "Unnamed"}</option>
              ))}
            </select>
          </label>
          {askName && (
            <label className="field">
              Name
              <input className="input" value={name} placeholder={chosen?.coffee || "Profile name"} onChange={(e) => setName(e.target.value)} />
            </label>
          )}
        </div>
      )}
      <div className="row" style={{ justifyContent: "flex-end", marginTop: 16 }}>
        <button type="button" className="btn-ghost" onClick={onClose}>Cancel</button>
        {chosen && (
          <button type="button" className="btn on-s2" onClick={() => onPick(id, name.trim() || chosen.coffee || "New profile")}>
            {askName ? "Create profile" : "Use this roast"}
          </button>
        )}
      </div>
    </Dialog>
  );
}

export function Automations() {
  const library = useStore((s) => s.library)!;
  const selectedProfile = useStore((s) => s.state?.session.setup.profileId);
  const [setId, setSetId] = useState(selectedProfile ?? "always");
  const [ruleId, setRuleId] = useState<string | null>(null);
  const [picking, setPicking] = useState<"new" | "reference" | null>(null);
  const [reference, setReference] = useState<RoastDetail | null>(null);
  const [preview, setPreview] = useState<PreviewResult[]>([]);

  const unit = library.settings.unit;
  const profile = library.profiles.find((p) => p.id === setId);
  const rules = library.rules.filter((r) => r.set === setId);
  const rule = rules.find((r) => r.id === ruleId) ?? rules[0];
  // Safety and every-roast rules preview on the latest roast.
  const referenceId = profile?.referenceRoastId ?? library.roasts[0]?.id;
  const specs = (library.machines.find((m) => m.id === library.settings.machine?.id) ?? library.machines[0])?.controls ?? [];

  useEffect(() => {
    let current = true;
    setReference(null);
    if (referenceId) api.roastDetail(referenceId).then((d) => current && setReference(d), () => {});
    return () => {
      current = false;
    };
  }, [referenceId]);

  const rulesKey = JSON.stringify(rules);
  useEffect(() => {
    let current = true;
    setPreview([]);
    if (referenceId) api.previewRules(JSON.parse(rulesKey), referenceId).then((p) => current && setPreview(p), () => {});
    return () => {
      current = false;
    };
  }, [rulesKey, referenceId, library.settings.rorWindowS]);

  const save = (next: Rule[]) => void attempt(api.saveRules(setId, next));
  const update = (changed: Rule) => save(rules.map((r) => (r.id === changed.id ? changed : r)));
  const add = (r: Rule) => {
    save([...rules, r]);
    setRuleId(r.id);
  };

  const sets = [
    { id: "safety", name: "Safety", meta: "Always on, every roast" },
    { id: "always", name: "Every roast", meta: "Runs with or without a profile" },
    ...library.profiles.map((p) => {
      const r = library.roasts.find((x) => x.id === p.referenceRoastId);
      return { id: p.id, name: p.name, meta: r ? `Reference ${batchNumber(r.batch)} · ${clock(r.totalS)}` : "Reference roast missing" };
    }),
  ];
  const current = sets.find((s) => s.id === setId) ?? sets[1];
  const batch = reference ? batchNumber(reference.roast.batch) : "";

  return (
    <div className="page">
      <TopBar />
      <div className="cols">
        <aside className="card sets" aria-label="Rule sets">
          {sets.map((s, i) => (
            <div key={s.id}>
              {i === 0 && <div className="sec">Rule sets</div>}
              {i === 2 && <div className="sec">Profiles</div>}
              <button type="button" className="set" aria-pressed={s.id === setId} onClick={() => { setSetId(s.id); setRuleId(null); }}>
                <span className="grow"><span style={{ display: "block", fontWeight: 600 }}>{s.name}</span><span className="xs muted">{s.meta}</span></span>
                <span className="badge">{library.rules.filter((r) => r.set === s.id).length}</span>
              </button>
            </div>
          ))}
          <button type="button" className="set muted" style={{ fontWeight: 600, marginTop: 6 }} onClick={() => setPicking("new")}>+ New profile from a past roast</button>
        </aside>

        <main className="mid">
          <section className="card stack" style={{ padding: 18, gap: 12 }}>
            <div className="wrap-row" style={{ alignItems: "flex-end", gap: 12 }}>
              <div className="grow">
                <h1 className="h2" style={{ fontSize: 24 }}>{current.name}</h1>
                <div className="small muted" style={{ marginTop: 2 }}>
                  {profile
                    ? `${batch ? `Reference roast ${batch} · ${reference!.roast.machine.name} · ${reference!.roast.greenWeightG} g. ` : ""}Rules here run only when this profile is selected.`
                    : setId === "safety"
                      ? "Protects the machine. These rules can be adjusted but never turned off."
                      : "These rules run on every roast, whatever profile is selected."}
                </div>
              </div>
              {profile && <button type="button" className="btn on-s2" style={{ height: 44, fontSize: 13 }} onClick={() => setPicking("reference")}>Change reference</button>}
            </div>
            {reference ? (
              <>
                <div className="small" style={{ fontWeight: 600 }}>Preview on reference roast {batch}</div>
                <RoastChart
                  label="Reference roast with the moments each rule would run"
                  unit={unit}
                  samples={reference.roast.samples}
                  events={reference.roast.events}
                  show={{ ror: false, ref: false }}
                  markers={preview.flatMap((p, i) => (p.state === "at" ? [{ t: p.t, bt: p.bt, n: i + 1, selected: rules[i]?.id === rule?.id }] : []))}
                />
                <div className="wrap-row small" style={{ gap: "6px 16px" }} data-testid="preview-legend">
                  {preview.map((p, i) => (
                    <span key={i}><b>{i + 1}</b> <span className="muted">{p.state === "off" ? "off" : p.state === "never" ? "would not run" : clock(p.t)}</span></span>
                  ))}
                </div>
              </>
            ) : (
              <div className="small muted">Save a roast to preview where rules fire.</div>
            )}
          </section>

          <div className="wrap-row">
            <h2 className="h3">Rules</h2>
            <span className="small muted">Checked every reading, top to bottom</span>
            <span className="grow" />
            {setId !== "safety" && (
              <button type="button" className="btn" style={{ height: 44, fontSize: 13 }} onClick={() => add({ id: newId(), set: setId, name: "New rule", enabled: true, locked: false, trigger: { type: "event", event: "fc_start" }, actions: [{ type: "set", channel: "heat", value: 40 }], repeat: "once" })}>+ Add rule</button>
            )}
          </div>
          {rules.length === 0 && (
            <div className="card" style={{ padding: 28, textAlign: "center" }}>
              <div style={{ fontWeight: 600 }}>No rules yet</div>
              <div className="small muted" style={{ marginTop: 4 }}>Add one, for example “At first crack, set Heat to 35%”.</div>
            </div>
          )}
          {rules.map((r, i) => {
            const d = describeRule(r, unit);
            return (
              <div key={r.id} className={r.id === rule?.id ? "rule selected" : "rule"} style={{ opacity: r.enabled ? 1 : 0.6 }}>
                <button type="button" className="rule-main" aria-pressed={r.id === rule?.id} onClick={() => setRuleId(r.id)}>
                  <span className="num-badge">{i + 1}</span>
                  <span className="grow"><span style={{ display: "block", fontWeight: 600 }}>{d.when}</span><span className="small muted">{d.then}</span></span>
                  <span className="xs muted">{r.name}</span>
                </button>
                {r.locked ? <span className="badge">Always on</span> : <Switch checked={r.enabled} label={`Rule: ${r.name}`} onChange={(enabled) => update({ ...r, enabled })} />}
              </div>
            );
          })}
        </main>

        <aside className="card editor" aria-label="Rule editor">
          {rule ? (
            <RuleEditor
              key={rule.id}
              rule={rule}
              unit={unit}
              specs={specs}
              onChange={update}
              onDuplicate={() => add({ ...rule, id: newId(), name: `${rule.name} (copy)` })}
              onDelete={() => { save(rules.filter((r) => r.id !== rule.id)); setRuleId(null); }}
            />
          ) : (
            <div className="small muted">Select a rule to edit it.</div>
          )}
        </aside>
      </div>

      {picking && (
        <RoastPicker
          title={picking === "new" ? "New profile from a past roast" : "Change reference"}
          roasts={library.roasts}
          askName={picking === "new"}
          onClose={() => setPicking(null)}
          onPick={(roastId, name) => {
            setPicking(null);
            if (picking === "new") {
              void attempt(api.createProfile(roastId, name)).then((p) => p && setSetId(p.id));
            } else if (profile) void attempt(api.updateProfile({ ...profile, referenceRoastId: roastId }));
          }}
        />
      )}
    </div>
  );
}
