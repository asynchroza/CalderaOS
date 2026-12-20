import { openUrl } from "@tauri-apps/plugin-opener";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { BluetoothFinder } from "../components/BluetoothFinder";
import { arrange, calls, library } from "./fixtures";

const devices = [
  { id: "1", name: "Roaster_SRSv6", paired: true, serial: true },
  { id: "2", name: "Kitchen speaker", paired: true, serial: false },
  { id: "3", name: "Roaster_Two", paired: false, serial: false },
  { id: "4", name: "Serial_Adapter", paired: true, serial: true },
  { id: "5", name: "Somebody's phone", paired: false, serial: false },
];
const click = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
const scans = () => calls("bluetooth_scan").map((c) => c.on);

async function show(onPick = vi.fn()) {
  const view = render(<BluetoothFinder machine={library.machines[0]} onPick={onPick} />);
  await act(() => vi.advanceTimersByTimeAsync(1000));
  return view;
}

describe("Bluetooth search", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    arrange(undefined, library, { bluetooth_devices: devices });
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("lists devices with a serial port, and an unpaired one named like the machine", async () => {
    await show();
    for (const name of ["Roaster_SRSv6", "Serial_Adapter", "Roaster_Two"]) expect(screen.getByText(name)).toBeTruthy();
    expect(screen.queryByText("Kitchen speaker")).toBeNull();
    expect(screen.queryByText("Somebody's phone")).toBeNull();
  });

  it("connects to a paired device by its address", async () => {
    const onPick = vi.fn();
    await show(onPick);
    click("Connect to Roaster_SRSv6");
    expect(onPick).toHaveBeenCalledWith("1");
  });

  it("says how connecting to the chosen device is going", async () => {
    const view = render(<BluetoothFinder machine={library.machines[0]} picked="1" onPick={vi.fn()} />);
    await act(() => vi.advanceTimersByTimeAsync(1000));
    expect(screen.getByRole("button", { name: "Connecting…" })).toHaveProperty("disabled", true);
    view.rerender(<BluetoothFinder machine={library.machines[0]} picked="1" connected onPick={vi.fn()} />);
    expect(screen.getByRole("button", { name: "Connected" })).toHaveProperty("disabled", true);
    expect(screen.queryByRole("button", { name: "Connect to Roaster_SRSv6" })).toBeNull();
  });

  it("sends an unpaired device to the system's Bluetooth settings", async () => {
    await show();
    click("Pair Roaster_Two");
    expect(openUrl).toHaveBeenCalledWith("x-apple.systempreferences:com.apple.BluetoothSettings");
  });

  it("stops the radio when the search ends and when the list is closed", async () => {
    const view = await show();
    await act(() => vi.advanceTimersByTimeAsync(13_000));
    expect(scans()).toEqual([true, false]);
    click("Search again");
    view.unmount();
    await act(async () => {});
    expect(scans()).toEqual([true, false, true, false]);
  });

  it("does not poll or time out while the system is still asking for permission", async () => {
    let allow = () => {};
    const waiting = new Promise<void>((resolve) => (allow = resolve));
    arrange(undefined, library, { bluetooth_scan: waiting, bluetooth_devices: devices });
    await show();
    await act(() => vi.advanceTimersByTimeAsync(60_000));
    expect(calls("bluetooth_devices")).toEqual([]);
    expect(screen.getByText(/^Searching for your/)).toBeTruthy();
    await act(async () => allow());
    expect(calls("bluetooth_devices").length).toBeGreaterThan(0);
  });
});
