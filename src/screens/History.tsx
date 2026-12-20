// Past roasts, one roast in detail, and its exports (docs/spec/04-history.html).
import { useEffect, useState } from "react";
import { useNavigate } from "react-router";
import { save } from "@tauri-apps/plugin-dialog";
import * as api from "../ipc/api";
import type { ExportKind } from "../ipc/bindings/ExportKind";
import type { RoastDetail } from "../ipc/bindings/RoastDetail";
import { RoastChart } from "../components/RoastChart";
import { Dialog, TopBar } from "../components/ui";
import { EVENTS, batchNumber, clock, longDate, loss, percent, shortDate, temp, timeOfDay } from "../lib/format";
import { attempt, send, useStore } from "../store";

export function History() {
  const library = useStore((s) => s.library)!;
  const toast = useStore((s) => s.toast);
  const navigate = useNavigate();
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
  const [detail, setDetail] = useState<RoastDetail | null>(null);
  const [notes, setNotes] = useState("");
  const [profileName, setProfileName] = useState<string | null>(null);

  const unit = library.settings.unit;
  const profileOf = (id: string | null) => library.profiles.find((p) => p.id === id)?.name ?? "No profile";
  const needle = query.trim().toLowerCase();
  const rows = library.roasts.filter((r) => !needle || [r.coffee, profileOf(r.profileId), r.notes].some((s) => s.toLowerCase().includes(needle)));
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

  const tp = roast?.events.find((e) => e.type === "tp");
  const drop = roast?.events.find((e) => e.type === "drop");
  const moveTp = (by: number) => {
    if (roast && tp) void attempt(api.updateRoast(roast.id, { tpT: tp.t + by }));
  };
  const phase = detail?.phases;
  const span = (v: number | null | undefined) => (v == null ? "—" : clock(v));

  return (
    <div className="page">
      <TopBar>
        <label style={{ width: 280, maxWidth: "100%" }}>
          <span className="sr-only">Search roasts</span>
          <input type="search" className="input" style={{ borderRadius: 999, background: "var(--s1)" }} placeholder="Search coffee, profile, notes" value={query} onChange={(e) => setQuery(e.target.value)} />
        </label>
      </TopBar>

      <div className="cols">
        <main className="card hist-list">
          <div style={{ display: "flex", alignItems: "baseline", gap: 10, padding: "8px 10px 10px" }}>
            <h1 className="h2" style={{ fontSize: 22 }}>History</h1>
            <span className="small muted">{library.roasts.length} {library.roasts.length === 1 ? "roast" : "roasts"} · stored on this computer</span>
          </div>
          {rows.length === 0 ? (
            <div className="muted" style={{ padding: 24, textAlign: "center" }}>{library.roasts.length ? "No roasts match." : "Saved roasts appear here."}</div>
          ) : (
            <div style={{ overflowX: "auto" }}>
              <table className="table">
                <thead>
                  <tr>
                    {["Batch", "Date", "Coffee", "Profile", "In → out"].map((h) => <th key={h} scope="col">{h}</th>)}
                    {["Loss", "Time", "DTR"].map((h) => <th key={h} scope="col" className="r">{h}</th>)}
                  </tr>
                </thead>
                <tbody>
                  {rows.map((r) => (
                    <tr key={r.id} tabIndex={0} aria-selected={r.id === id} onClick={() => setSelected(r.id)} onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), setSelected(r.id))}>
                      <th scope="row">{batchNumber(r.batch)}</th>
                      <td>{shortDate(r.startedAt)}</td>
                      <td className="coffee">{r.coffee || "Unnamed"}</td>
                      <td className="muted">{profileOf(r.profileId)}</td>
                      <td>{r.greenWeightG} → {r.roastedWeightG ?? "—"} g</td>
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
          <aside className="card hist-detail" aria-label="Roast detail">
            <div>
              <div className="xs muted">{batchNumber(roast.batch)} · {longDate(roast.startedAt)} · {timeOfDay(roast.startedAt)} · {roast.machine.name}</div>
              <h2 className="h2" style={{ marginTop: 2 }}>{roast.coffee || "Unnamed"}</h2>
            </div>
            <div className="on-s2" style={{ borderRadius: 14 }}>
              <RoastChart label={`Curves for roast ${roast.batch}`} unit={unit} samples={roast.samples} events={roast.events} ror={detail.ror} />
            </div>
            <div className="stats">
              {[
                ["Total time", clock(phase.total)],
                ["Drop bean temp", temp(drop?.bt, unit)],
                ["Weight loss", loss(roast.greenWeightG, roast.roastedWeightG)],
                ["Drying", span(phase.drying)],
                ["Maillard", span(phase.maillard)],
                ["Development", phase.development == null ? "—" : `${clock(phase.development)} · ${Math.round((phase.dtr ?? 0) * 100)}%`],
              ].map(([name, value]) => (
                <div className="stat" key={name}><span className="xs muted">{name}</span><b>{value}</b></div>
              ))}
            </div>
            <div>
              <div className="small" style={{ fontWeight: 600, marginBottom: 6 }}>Events</div>
              {roast.events.map((e) => (
                <div key={e.type} className="wrap-row small muted" style={{ minHeight: 24 }}>
                  <span>{EVENTS[e.type]}{e.auto ? " (auto)" : ""} {clock(e.t)} · {temp(e.bt, unit)}</span>
                  {e.type === "tp" && (
                    <>
                      <button type="button" className="chip" aria-label="Move turning point 1 second earlier" onClick={() => moveTp(-1)}>−1 s</button>
                      <button type="button" className="chip" aria-label="Move turning point 1 second later" onClick={() => moveTp(1)}>+1 s</button>
                    </>
                  )}
                </div>
              ))}
            </div>
            <label className="field">
              Notes
              <textarea className="input" value={notes} onChange={(e) => setNotes(e.target.value)} onBlur={() => notes !== roast.notes && void attempt(api.updateRoast(roast.id, { notes }))} />
            </label>
            <div className="three">
              <button type="button" className="btn" style={{ background: "var(--cta)", color: "var(--oncta)" }} onClick={() => void exportFile("pdf")}>PDF</button>
              <button type="button" className="btn on-s2" onClick={() => void exportFile("json")}>JSON</button>
              <button type="button" className="btn on-s2" onClick={() => void exportFile("csv")}>Log file</button>
            </div>
            <div className="row">
              <button type="button" className="btn on-s2" style={{ flex: 1, height: 44 }} onClick={() => setProfileName(roast.coffee || "New profile")}>Save as profile</button>
              <button
                type="button"
                className="btn on-s2"
                style={{ flex: 1, height: 44 }}
                onClick={() => {
                  void send({ type: "roast_again", id: roast.id });
                  navigate("/");
                }}
              >
                Roast again
              </button>
            </div>
            <div className="small muted" style={{ display: "flex", gap: 10, padding: 12, borderRadius: 14, boxShadow: "inset 0 0 0 1px var(--s2)" }}>
              <span className="badge badge-soon">Later</span>
              <span>AI roast feedback with your own LLM API key. Only this roast's data is sent, and only when you ask.</span>
            </div>
          </aside>
        )}
      </div>

      {profileName !== null && roast && (
        <Dialog title="Save as profile" onClose={() => setProfileName(null)}>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              const name = profileName.trim() || "New profile";
              setProfileName(null);
              void attempt(api.createProfile(roast.id, name)).then((p) => p && toast(`Profile “${p.name}” saved`));
            }}
          >
            <label className="field">Name<input className="input" value={profileName} onChange={(e) => setProfileName(e.target.value)} /></label>
            <div className="row" style={{ justifyContent: "flex-end", marginTop: 16 }}>
              <button type="button" className="btn-ghost" onClick={() => setProfileName(null)}>Cancel</button>
              <button type="submit" className="btn on-s2">Save profile</button>
            </div>
          </form>
        </Dialog>
      )}
    </div>
  );
}
