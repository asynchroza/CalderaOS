// Searches for the chosen machine over Bluetooth and lets the user pick it.
import { useEffect, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import * as api from "../ipc/api";
import type { BluetoothDevice } from "../ipc/bindings/BluetoothDevice";
import type { MachineDescriptor } from "../ipc/bindings/MachineDescriptor";
import { BLUETOOTH_SETTINGS } from "../lib/links";
import { attempt } from "../store";

/** How long the radio searches, and how often the list is refreshed meanwhile. */
const SEARCH_MS = 13_000;
const REFRESH_MS = 1000;

export function BluetoothFinder({ machine, picked, connected, onPick }: {
  machine: MachineDescriptor;
  /** The device being connected to, so that its button can say how that is going. */
  picked?: string | null;
  connected?: boolean;
  onPick: (address: string) => void;
}) {
  const [devices, setDevices] = useState<BluetoothDevice[]>([]);
  const [searching, setSearching] = useState(true);
  const [problem, setProblem] = useState<string | null>(null);
  const [round, setRound] = useState(0);

  useEffect(() => {
    let current = true;
    let timer: ReturnType<typeof setInterval> | undefined;
    let end: ReturnType<typeof setTimeout> | undefined;
    const refresh = () => api.bluetoothDevices().then((found) => current && setDevices(found ?? []), () => {});
    const stop = () => {
      clearInterval(timer);
      clearTimeout(end);
      end = undefined;
      void api.bluetoothScan(false).catch(() => {});
    };
    setSearching(true);
    setProblem(null);
    // Starting can wait for the user to allow Bluetooth, so nothing is timed or polled until it has.
    api.bluetoothScan(true).then(
      () => {
        // Closed while waiting: the scan that just started is no longer wanted.
        if (!current) return stop();
        void refresh();
        timer = setInterval(refresh, REFRESH_MS);
        end = setTimeout(() => {
          void refresh();
          stop();
          setSearching(false);
        }, SEARCH_MS);
      },
      (e: unknown) => {
        if (!current) return;
        setSearching(false);
        setProblem(String(e));
      },
    );
    return () => {
      current = false;
      // Only a running search has a timer. One still starting stops itself above.
      if (end !== undefined) stop();
    };
  }, [round]);

  const ours = (d: BluetoothDevice) => machine.bluetoothNames.some((n) => d.name.toLowerCase().includes(n.toLowerCase()));
  // Only devices with a serial port can be connected to. An unpaired one has none yet, so it is
  // offered for pairing if its name says it is this machine.
  const shown = devices.filter((d) => d.serial || (!d.paired && ours(d)));

  return (
    <section className="card" style={{ padding: "8px 20px" }} aria-label="Bluetooth devices">
      <div className="wrap-row" style={{ padding: "12px 0" }}>
        <span className="grow" style={{ fontWeight: 600 }}>{searching ? `Searching for your ${machine.name}…` : "Search finished"}</span>
        {!searching && <button type="button" className="btn on-s2" style={{ height: 44, fontSize: 13 }} onClick={() => setRound(round + 1)}>Search again</button>}
      </div>
      {problem && <p className="small" role="alert" style={{ color: "var(--warm)" }}>{problem}</p>}
      {shown.map((d) => (
        <div key={d.id}>
          <div className="divider" />
          <div style={{ display: "flex", alignItems: "center", gap: 12, padding: "12px 0" }}>
            <span className="grow">
              <span style={{ display: "block", fontWeight: 600 }}>{d.name}</span>
              <span className="small muted">
                {d.paired ? "Paired" : "Not paired. Pair it, then search again."}
              </span>
            </span>
            {d.serial && d.id === picked && (
              <button type="button" className="btn on-s2" style={{ height: 44, fontSize: 13 }} disabled>{connected ? "Connected" : "Connecting…"}</button>
            )}
            {d.serial && d.id !== picked && (
              <button type="button" className="btn on-s2" style={{ height: 44, fontSize: 13 }} aria-label={`Connect to ${d.name}`} onClick={() => onPick(d.id)}>Connect</button>
            )}
            {!d.paired && (
              <button type="button" className="btn on-s2" style={{ height: 44, fontSize: 13 }} aria-label={`Pair ${d.name}`} onClick={() => void attempt(openUrl(BLUETOOTH_SETTINGS))}>
                Pair in settings
              </button>
            )}
          </div>
        </div>
      ))}
      {!searching && !problem && shown.length === 0 && (
        <p className="small muted">Not found. Switch the roaster on, keep it close, and make sure no other app or phone is connected to it.</p>
      )}
    </section>
  );
}
