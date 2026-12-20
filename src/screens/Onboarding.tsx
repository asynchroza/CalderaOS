// First launch: pick the machine, connect, set defaults (docs/spec/01-onboarding.html).
import { useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import * as api from "../ipc/api";
import type { LinkKind } from "../ipc/bindings/LinkKind";
import type { TempUnit } from "../ipc/bindings/TempUnit";
import type { Theme } from "../ipc/bindings/Theme";
import { BluetoothFinder } from "../components/BluetoothFinder";
import { MachineProblems } from "../components/MachineProblems";
import { GramStepper, Segmented, Switch } from "../components/ui";
import { temp } from "../lib/format";
import { ADDING_A_MACHINE } from "../lib/links";
import { useTheme } from "../lib/theme";
import { attempt, send, useStore } from "../store";

export function Onboarding() {
  const library = useStore((s) => s.library)!;
  const state = useStore((s) => s.state)!;
  const [machineId, setMachineId] = useState(library.machines[0].id);
  const machine = library.machines.find((m) => m.id === machineId) ?? library.machines[0];
  const [step, setStep] = useState(1);
  const [link, setLink] = useState<LinkKind>("usb");
  // Set when the user picks a device from the Bluetooth search.
  const [port, setPort] = useState<string | null>(null);
  const [unit, setUnit] = useState<TempUnit>(library.settings.unit);
  const [theme, setTheme] = useState<Theme>(library.settings.theme);
  const [batch, setBatch] = useState(library.settings.batchG);
  const [autoTp, setAutoTp] = useState(library.settings.autoTp);
  const [tips, setTips] = useState(false);
  useTheme(theme);

  const connected = state.connection === "connected" && state.session.bt != null;
  const connect = (kind: LinkKind, device: string | null = null) => {
    setLink(kind);
    setPort(device);
    void send({ type: "connect", machine: { id: machine.id, link: kind, port: device } });
  };
  const next = () => {
    // Not every roaster has both links.
    if (step === 1) connect(machine.links.includes(link) ? link : machine.links[0]);
    setStep(step + 1);
  };
  const finish = () => {
    window.location.hash = "#/";
    void attempt(api.saveSettings({ ...library.settings, machine: { id: machine.id, link, port }, unit, theme, batchG: batch, autoTp }));
  };
  const colour = connected ? "var(--on)" : state.connection === "disconnected" ? "var(--danger)" : "var(--warm)";
  const stateWord = connected ? "Connected" : state.connection === "disconnected" ? "Not found" : "Searching";

  return (
    <div className="onboard">
      <header className="top">
        <span className="brand">CalderaOS</span>
        <span className="grow" />
        <span className="small muted">Works offline · No account needed</span>
        <div className="dots" role="img" aria-label={`Step ${step} of 4`}>
          {[1, 2, 3, 4].map((n) => <span key={n} className={n <= step ? "on" : ""} />)}
        </div>
      </header>

      <main>
        {step === 1 && (
          <>
            <div>
              <h1 className="h1">Which roaster do you use?</h1>
              <p className="muted" style={{ fontSize: 16, margin: "8px 0 0" }}>CalderaOS supports {library.machines.map((m) => m.name).join(", ")} to start. More machines will come as contributors add them.</p>
              <MachineProblems problems={library.machineProblems} />
            </div>
            <div className="grid3">
              {library.machines.map((m) => (
                <button type="button" key={m.id} className="pick stack" aria-pressed={m.id === machine.id} style={{ gap: 14, minHeight: 160 }} onClick={() => setMachineId(m.id)}>
                  <span style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-start" }}>
                    <svg width="44" height="44" viewBox="0 0 44 44" fill="none" stroke="currentColor" strokeWidth="2" strokeLinejoin="round" aria-hidden="true">
                      <path d="M16 6h12l-3 8h-6z" /><rect x="7" y="14" width="30" height="20" rx="6" /><circle cx="22" cy="24" r="5" /><path d="M11 34v4M33 34v4" />
                    </svg>
                    <span className="badge">Supported</span>
                  </span>
                  <span>
                    <span style={{ display: "block", fontSize: 16, fontWeight: 600 }}>{m.name}</span>
                    <span className="small muted">{m.links.map((l) => (l === "usb" ? "USB" : "Bluetooth")).join(" · ")}</span>
                  </span>
                </button>
              ))}
              <div className="pick stack" style={{ gap: 14, minHeight: 160, background: "transparent", boxShadow: "inset 0 0 0 1.5px var(--s2)" }}>
                <span><span style={{ display: "block", fontSize: 16, fontWeight: 600 }}>Your roaster next?</span><span className="small muted">Help add support for your machine.</span></span>
                <button type="button" className="btn-ghost small" style={{ marginTop: "auto", alignSelf: "flex-start", padding: 0, textDecoration: "underline" }} onClick={() => void attempt(openUrl(ADDING_A_MACHINE))}>
                  How to contribute a machine
                </button>
              </div>
            </div>
          </>
        )}

        {step === 2 && (
          <>
            <div>
              <h1 className="h1">Connect your {machine.name}</h1>
              <p className="muted" style={{ fontSize: 16, margin: "8px 0 0" }}>Switch the roaster on, then choose how it's connected.</p>
            </div>
            <div className="grid2">
              {([["usb", "USB", "USB cable", "Most reliable while roasting"], ["bluetooth", "BT", "Bluetooth", "Pair it in your computer's Bluetooth settings first"]] as const).filter(([kind]) => machine.links.includes(kind)).map(([kind, icon, name, hint]) => (
                <button type="button" key={kind} className="pick" aria-pressed={link === kind} style={{ display: "flex", gap: 14, alignItems: "center" }} onClick={() => connect(kind)}>
                  <span className="btn-icon on-s2" style={{ fontWeight: 700, fontSize: 13 }}>{icon}</span>
                  <span><span style={{ display: "block", fontSize: 16, fontWeight: 600 }}>{name}</span><span className="small muted">{hint}</span></span>
                </button>
              ))}
            </div>
            {link === "bluetooth" && <BluetoothFinder machine={machine} picked={port} connected={connected} onPick={(device) => connect("bluetooth", device)} />}
            <section className="card" style={{ padding: "8px 20px" }}>
              <div style={{ display: "flex", alignItems: "center", gap: 14, padding: "14px 0" }}>
                <span className="dot" style={{ width: 10, height: 10, background: colour }} />
                <div className="grow">
                  <div style={{ fontSize: 15, fontWeight: 600 }}>{machine.name}</div>
                  <div className="small muted">{state.endpoint ?? (link === "usb" ? `Looking for your ${machine.name} on USB…` : `Looking for your paired ${machine.name}…`)}</div>
                </div>
                <span className="small" role="status" style={{ fontWeight: 600, color: colour }}>{stateWord}</span>
              </div>
              <div className="divider" />
              <div className="wrap-row" style={{ gap: 40, padding: "16px 0", alignItems: "flex-end" }}>
                <div><div className="small muted">Bean</div><div className="metric">{temp(state.session.bt, unit)}</div></div>
                <div><div className="small muted">Air</div><div className="metric">{temp(state.session.et, unit)}</div></div>
                <div className="small muted" style={{ paddingBottom: 6 }}>{connected ? "Live readings, so the probes are working." : "Waiting for the first reading…"}</div>
              </div>
            </section>
            <button type="button" className="btn-ghost small" style={{ alignSelf: "flex-start", padding: 0 }} aria-expanded={tips} onClick={() => setTips(!tips)}>Not showing up? Troubleshooting tips</button>
            {tips && (
              <ul className="small muted" style={{ margin: 0 }}>
                <li>
                  {link === "usb"
                    ? "Check the roaster is switched on and the cable carries data, not only power."
                    : "Check the roaster is switched on and paired in your computer's Bluetooth settings."}
                </li>
                {machine.setupTips.map((tip) => <li key={tip}>{tip}</li>)}
                <li>Close other roasting software. Only one program can use the connection.</li>
              </ul>
            )}
          </>
        )}

        {step === 3 && (
          <>
            <div>
              <h1 className="h1">Make it yours</h1>
              <p className="muted" style={{ fontSize: 16, margin: "8px 0 0" }}>A few defaults. You can change all of them later in Settings.</p>
            </div>
            <section className="card rows">
              <div><span className="text t1">Temperature</span><Segmented label="Temperature unit" value={unit} options={[["C", "°C"], ["F", "°F"]]} onChange={setUnit} /></div>
              <div><span className="text t1">Theme</span><Segmented label="Theme" value={theme} options={[["dark", "Dark"], ["light", "Light"], ["system", "System"]]} onChange={setTheme} /></div>
              <div>
                <span className="text"><span className="t1">Usual batch size</span><span className="t2">Green coffee per roast. Pre-filled on every new roast.</span></span>
                <GramStepper value={batch} min={10} max={1000} label="Usual batch size in grams" onChange={setBatch} />
              </div>
              <div>
                <span className="text"><span className="t1">Mark turning point automatically</span><span className="t2">You can still move it after the roast.</span></span>
                <Switch checked={autoTp} label="Mark turning point automatically" onChange={setAutoTp} />
              </div>
            </section>
          </>
        )}

        {step === 4 && (
          <>
            <div>
              <h1 className="h1">You're ready to roast</h1>
              <p className="muted" style={{ fontSize: 16, margin: "8px 0 0" }}>Press Preheat when you're ready to warm up, then Charge when the beans go in.</p>
            </div>
            <section className="card rows">
              <div><span className="text muted">Machine</span><b>{machine.name}</b></div>
              <div><span className="text muted">Connection</span><b>{link === "usb" ? "USB cable" : "Bluetooth"}</b></div>
              <div><span className="text muted">Units · usual batch</span><b>°{unit} · {batch} g</b></div>
            </section>
            <div className="grid2">
              {[["Import from Artisan", "Bring in past roasts and profiles (.alog)"], ["Try a demo roast", "Replay a recorded roast, no machine needed"]].map(([name, hint]) => (
                <button type="button" key={name} className="pick" disabled style={{ border: "none" }}>
                  <span style={{ display: "flex", justifyContent: "space-between" }}>
                    <span style={{ fontSize: 15, fontWeight: 600 }}>{name}</span><span className="badge badge-soon">Coming soon</span>
                  </span>
                  <span className="small muted" style={{ display: "block", marginTop: 4 }}>{hint}</span>
                </button>
              ))}
            </div>
            <p className="small muted" style={{ margin: 0 }}>Your roasts stay on this computer. AI roast feedback with your own API key will come in a later version.</p>
          </>
        )}
      </main>

      <footer>
        {step > 1 && <button type="button" className="btn" onClick={() => setStep(step - 1)}>Back</button>}
        <span className="grow" />
        {step < 4 ? (
          <button type="button" className="btn-cta" style={{ height: 52, fontSize: 16, padding: "0 32px" }} disabled={step === 2 && !connected} onClick={next}>Continue</button>
        ) : (
          <button type="button" className="btn-cta" style={{ height: 56, fontSize: 17 }} onClick={finish}>Start using CalderaOS</button>
        )}
      </footer>
    </div>
  );
}
