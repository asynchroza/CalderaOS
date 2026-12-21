// Past roasts, one roast in detail, and its exports.
import { useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { useNavigate } from "react-router";
import { save } from "@tauri-apps/plugin-dialog";
import * as api from "../ipc/api";
import type { ExportKind } from "../ipc/bindings/ExportKind";
import type { RoastDetail } from "../ipc/bindings/RoastDetail";
import { RoastPreview } from "../components/RoastPreview";
import { VersionDialog } from "../components/VersionDialog";
import { CommitInput } from "../components/ui";
import { EVERYTHING, type SheetShow } from "../components/RoastSheet";
import { EVENTS, batchNumber, clock, longDate, loss, percent, phaseText, shortDate, temp, timeOfDay } from "../lib/format";
import { ordinal } from "../lib/thermal";
import { useViewActive } from "../lib/view";
import { attempt, send, useStore } from "../store";
import { GraphDialog } from "./history/GraphDialog";

export function History() {
  const library = useStore((s) => s.library)!;
  const toast = useStore((s) => s.toast);
  const navigate = useNavigate();
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
  const [detail, setDetail] = useState<RoastDetail | null>(null);
  const [notes, setNotes] = useState("");
  const [open, setOpen] = useState(false);
  const [comparing, setComparing] = useState(false);
  // Kept while History stays loaded, so the dialog reopens with the same lines.
  const [show, setShow] = useState<SheetShow>(EVERYTHING);
  const thumb = useRef<HTMLButtonElement>(null);
  const active = useViewActive();
  // Put away when another tab is shown: a modal left open would block the whole app unseen.
  useEffect(() => {
    if (!active) setOpen(false);
  }, [active]);
  const close = () => {
    // Gone before focusing: nothing outside an open modal can take focus.
    flushSync(() => setOpen(false));
    thumb.current?.focus();
  };

  const unit = library.settings.unit;
  // A roast made with Roast again points at the roast it repeated, which is no longer a profile once the roast is saved.
  const profileName = (id: string | null) => {
    const repeated = library.roasts.find((r) => r.id === id);
    return library.profiles.find((p) => p.id === id)?.name ?? (repeated ? `Repeat of ${batchNumber(repeated.batch)}` : undefined);
  };
  /** With the version the roast was run on, where that was recorded. */
  const profileAs = (id: string | null, version: number | null | undefined) => {
    const name = profileName(id);
    return name && version ? `${name} v${version}` : name;
  };
  const profileOf = (id: string | null, version?: number | null) => profileAs(id, version) ?? "No profile";
  const needle = query.trim().toLowerCase();
  const rows = library.roasts.filter((r) => !needle || [r.coffee, profileOf(r.profileId, r.profileRevision), r.notes].some((s) => s.toLowerCase().includes(needle)));
  const id = selected ?? library.roasts[0]?.id;

  // Reloads after an edit, because saving changes the library.
  useEffect(() => {
    let current = true;
    if (!id) return setDetail(null);
    api.roastDetail(id).then(
      (d) => {
        if (!current) return;
        setDetail(d);
        setNotes(d.roast.notes);
      },
      () => current && setDetail(null),
    );
    return () => {
      current = false;
    };
  }, [id, library]);

  const roast = detail?.roast;
  const saved = library.profiles.find((p) => p.id === roast?.profileId && !p.temporary);

  const exportFile = async (kind: ExportKind | "pdf") => {
    if (!detail || !roast) return;
    const stem = `calderaos-roast-${String(roast.batch).padStart(3, "0")}`;
    const [name, extension] = { json: [`${stem}.json`, "json"], csv: [`${stem}.log.csv`, "csv"], pdf: [`${stem}.pdf`, "pdf"] }[kind];
    const path = await save({ defaultPath: name, filters: [{ name: extension.toUpperCase(), extensions: [extension] }] });
    if (!path) return;
    // The PDF library is large, so it loads only when someone asks for a PDF.
    const pdf = () => import("../lib/pdf").then((m) => m.roastPdf(detail, library)).then((bytes) => api.writePdf(path, Array.from(bytes)));
    const work = kind === "pdf" ? pdf() : api.exportRoast(roast.id, kind, path);
    void attempt(work.then(() => toast(`Saved ${path.split(/[\\/]/).pop()}`)));
  };

  /** Opens the editor on this roast's curve and controls, to check before saving. */
  const saveAsProfile = () => {
    if (!roast) return;
    if (useStore.getState().editing) toast("Finish the profile you're editing first");
    else useStore.setState({ editing: { roastId: roast.id } });
    navigate("/automations");
  };

  const tp = roast?.events.find((e) => e.type === "tp");
  const drop = roast?.events.find((e) => e.type === "drop");
  const moveTp = (by: number) => {
    if (roast && tp) void attempt(api.updateRoast(roast.id, { tpT: tp.t + by }));
  };
  const phase = detail?.phases;
  const span = (v: number | null | undefined) => (v == null ? "—" : clock(v));

  return (
    <div className="page split-page">
      <div className="cols">
        <main className="card hist-list">
          <div className="hist-head">
            <h1 className="h2" style={{ fontSize: 22 }}>History</h1>
            <span className="small muted">{library.roasts.length} {library.roasts.length === 1 ? "roast" : "roasts"} · stored on this computer</span>
            <span className="grow" />
            <label className="search">
              <span className="sr-only">Search roasts</span>
              <input type="search" className="input" placeholder="Search coffee, profile, notes" value={query} onChange={(e) => setQuery(e.target.value)} />
            </label>
          </div>
          {rows.length === 0 ? (
            <div className="muted" style={{ padding: 24, textAlign: "center" }}>{library.roasts.length ? "No roasts match." : "Saved roasts appear here."}</div>
          ) : (
            <div style={{ overflowX: "auto" }}>
              <table className="table">
                <thead>
                  <tr>
                    {["Batch", "Date", "Coffee", "Profile", "In → out"].map((h) => <th key={h} scope="col">{h}</th>)}
                    <th scope="col" title="Air temperature as the beans went in, and which batch of the session it was">At charge</th>
                    {["Loss", "Time", "DTR"].map((h) => <th key={h} scope="col" className="r">{h}</th>)}
                  </tr>
                </thead>
                <tbody>
                  {rows.map((r) => (
                    <tr key={r.id} tabIndex={0} aria-selected={r.id === id} onClick={() => setSelected(r.id)} onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), setSelected(r.id))}>
                      <th scope="row">{batchNumber(r.batch)}</th>
                      <td>{shortDate(r.startedAt)}</td>
                      <td className="coffee">{r.coffee || "Unnamed"}</td>
                      <td className="muted profile" title={profileOf(r.profileId, r.profileRevision)}>{profileOf(r.profileId, r.profileRevision)}</td>
                      <td>{r.greenWeightG} → {r.roastedWeightG ?? "—"} g</td>
                      <td>{temp(r.chargeEt, unit, 0)}{r.batchInSession ? ` · ${ordinal(r.batchInSession)}` : ""}</td>
                      <td className="r">{loss(r.greenWeightG, r.roastedWeightG)}</td>
                      <td className="r">{clock(r.totalS)}</td>
                      <td className="r">{percent(r.dtr)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </main>

        {detail && roast && phase && (
          <aside key={roast.id} className="card hist-detail" aria-label="Roast detail">
            <div>
              <div className="xs muted">{batchNumber(roast.batch)} · {longDate(roast.startedAt)} · {timeOfDay(roast.startedAt)} · {roast.machine.name}</div>
              <h2 className="h2" style={{ marginTop: 2 }}>{roast.coffee || "Unnamed"}</h2>
            </div>
            {saved && (
              <div className="wrap-row small">
                <span className="grow">
                  <b>{saved.name}</b>{" "}
                  <span className="muted">
                    {roast.profileRevision ? `· version ${roast.profileRevision}` : "· version not recorded"}
                    {roast.profileRevision && roast.profileRevision !== saved.revision ? ` · now at ${saved.revision}` : ""}
                  </span>
                </span>
                {saved.revision > 1 && <button type="button" className="chip" onClick={() => setComparing(true)}>Compare versions</button>}
              </div>
            )}
            <RoastPreview ref={thumb} detail={detail} unit={unit} onOpen={() => setOpen(true)} />
            <div className="stats">
              {([
                ["Total time", clock(phase.total)],
                ["Drop bean temp", temp(drop?.bt, unit)],
                ["Weight loss", loss(roast.greenWeightG, roast.roastedWeightG)],
                // The squares match the bands in the preview.
                ["Drying", phaseText(phase.drying, phase.dryingShare), "--p1"],
                ["Maillard", phaseText(phase.maillard, phase.maillardShare), "--p2"],
                ["Development", phaseText(phase.development, phase.developmentShare, 1), "--p3"],
              ] as [string, string, string?][]).map(([name, value, color]) => (
                <div className="stat" key={name}>
                  <span className="xs muted stat-key">
                    {color && <span className="swatch" style={{ background: `var(${color})` }} aria-hidden="true" />}
                    {name}
                  </span>
                  <b>{value}</b>
                </div>
              ))}
            </div>
            <div>
              <div className="small" style={{ fontWeight: 600, marginBottom: 4 }}>At charge</div>
              <div className="stats">
                {[
                  ["Air temp", temp(roast.samples[0]?.et, unit)],
                  ["Batch in session", roast.preCharge ? ordinal(roast.preCharge.batchInSession) : "—"],
                  ["Soak", span(roast.preCharge?.soakSeconds)],
                  ["Since last drop", span(roast.preCharge?.secondsSinceLastDrop)],
                  ["Preheat", temp(roast.preCharge?.setpoint, unit, 0)],
                  ["Ready", roast.preCharge ? (roast.preCharge.ready ? "Yes" : "No") : "—"],
                ].map(([name, value]) => (
                  <div className="stat" key={name}><span className="xs muted">{name}</span><b>{value}</b></div>
                ))}
              </div>
            </div>
            <div>
              <div className="small" style={{ fontWeight: 600, marginBottom: 4 }}>Events</div>
              <div className="wrap-row" style={{ gap: "2px 16px" }}>
                {roast.events.map((e) => (
                  <div key={e.type} className="wrap-row small muted" style={{ minHeight: 24 }}>
                    <span>{EVENTS[e.type]}{e.estimated ? " (est.)" : e.auto ? " (auto)" : ""} {clock(e.t)} · {temp(e.bt, unit)}</span>
                    {e.type === "tp" && (
                      <>
                        <button type="button" className="chip" aria-label="Move turning point 1 second earlier" onClick={() => moveTp(-1)}>−1 s</button>
                        <button type="button" className="chip" aria-label="Move turning point 1 second later" onClick={() => moveTp(1)}>+1 s</button>
                      </>
                    )}
                  </div>
                ))}
              </div>
            </div>
            <label className="field">
              Coffee
              <CommitInput className="input" value={roast.coffee} placeholder="Optional" onCommit={(coffee) => void attempt(api.updateRoast(roast.id, { coffee }))} />
            </label>
            <label className="field">
              Notes
              <textarea className="input" value={notes} onChange={(e) => setNotes(e.target.value)} onBlur={() => notes !== roast.notes && void attempt(api.updateRoast(roast.id, { notes }))} />
            </label>
            <div className="detail-actions">
              <button type="button" className="btn" style={{ background: "var(--cta)", color: "var(--oncta)" }} onClick={() => void exportFile("pdf")}>PDF</button>
              <button type="button" className="btn on-s2" onClick={() => void exportFile("json")}>JSON</button>
              <button type="button" className="btn on-s2" onClick={() => void exportFile("csv")}>Log file</button>
              <button type="button" className="btn on-s2" onClick={saveAsProfile}>Save as profile</button>
              <button
                type="button"
                className="btn on-s2"
                onClick={() => {
                  void send({ type: "roast_again", id: roast.id });
                  navigate("/");
                }}
              >
                Roast again
              </button>
            </div>
            <div className="xs muted detail-later">
              <span className="badge badge-soon">Later</span>
              <span>AI roast feedback with your own LLM API key. Only this roast's data is sent, and only when you ask.</span>
            </div>
          </aside>
        )}
      </div>

      {open && active && detail && roast && (
        <GraphDialog
          key={roast.id}
          detail={detail}
          profile={profileAs(roast.profileId, roast.profileRevision)}
          unit={unit}
          show={show}
          onShow={setShow}
          onMoveTp={moveTp}
          onClose={close}
        />
      )}
      {comparing && saved && (
        <VersionDialog profileId={saved.id} name={saved.name} from={roast?.profileRevision} onClose={() => setComparing(false)} />
      )}
    </div>
  );
}
