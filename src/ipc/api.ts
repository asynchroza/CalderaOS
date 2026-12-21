// The only file that talks to the Rust side.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { AppEvent } from "./bindings/AppEvent";
import type { BluetoothDevice } from "./bindings/BluetoothDevice";
import type { ExportKind } from "./bindings/ExportKind";
import type { Intent } from "./bindings/Intent";
import type { PreviewResult } from "./bindings/PreviewResult";
import type { Profile } from "./bindings/Profile";
import type { ProfilePreview } from "./bindings/ProfilePreview";
import type { ProfileVersion } from "./bindings/ProfileVersion";
import type { RoastDetail } from "./bindings/RoastDetail";
import type { Rule } from "./bindings/Rule";
import type { Setting } from "./bindings/Setting";
import type { Settings } from "./bindings/Settings";
import type { Snapshot } from "./bindings/Snapshot";

export const onEvent = (handle: (event: AppEvent) => void) => listen<AppEvent>("caldera", (e) => handle(e.payload));

export const snapshot = () => invoke<Snapshot>("snapshot");
export const dispatch = (intent: Intent) => invoke<void>("dispatch", { intent });
export const saveSettings = (settings: Settings) => invoke<void>("save_settings", { settings });
export const saveRules = (set: string, rules: Rule[]) => invoke<void>("save_rules", { set, rules });
export const saveProfile = (profile: Profile) => invoke<Profile>("save_profile", { profile });
export const profileVersions = (id: string) => invoke<ProfileVersion[]>("profile_versions", { id });
export const profilePreview = (profile: Profile) => invoke<ProfilePreview>("profile_preview", { profile });
export const profileFromRoast = (roastId: string) => invoke<Profile>("profile_from_roast", { roast_id: roastId });
export const roastDetail = (id: string) => invoke<RoastDetail>("roast_detail", { id });
export const updateRoast = (id: string, change: { coffee?: string; notes?: string; tpT?: number }) =>
  invoke<void>("update_roast", { id, coffee: change.coffee ?? null, notes: change.notes ?? null, tp_t: change.tpT ?? null });
export const previewRules = (rules: Rule[], referenceId: string) =>
  invoke<PreviewResult[]>("preview_rules", { rules, reference_id: referenceId });
export const parseQuick = (command: string) => invoke<Setting[]>("parse_quick", { command });
export const exportRoast = (id: string, kind: ExportKind, path: string) => invoke<void>("export_roast", { id, kind, path });
export const writePdf = (path: string, bytes: number[]) => invoke<void>("write_pdf", { path, bytes });
export const exportAll = (path: string) => invoke<void>("export_all", { path });
export const setDataDir = (path: string) => invoke<void>("set_data_dir", { path });
export const openDataDir = () => invoke<void>("open_data_dir");
export const voices = () => invoke<string[]>("voices");
export const speak = (text: string, voice: string, urgent: boolean) => invoke<void>("speak", { text, voice, urgent });
export const bluetoothScan = (on: boolean) => invoke<void>("bluetooth_scan", { on });
export const bluetoothDevices = () => invoke<BluetoothDevice[]>("bluetooth_devices");
