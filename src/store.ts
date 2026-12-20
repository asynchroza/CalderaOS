// A mirror of what Rust last said. The UI never computes roast state itself.
import { create } from "zustand";
import * as api from "./ipc/api";
import type { AppEvent } from "./ipc/bindings/AppEvent";
import type { AppState } from "./ipc/bindings/AppState";
import type { Intent } from "./ipc/bindings/Intent";
import type { Library } from "./ipc/bindings/Library";
import type { Sample } from "./ipc/bindings/Sample";
import { noticeText } from "./lib/notices";
import { dropAlert } from "./lib/sound";
import { spokenConnection, spokenNotice, type SpeechValues, type Spoken } from "./lib/speech";

const TOAST_MS = 3500;

export interface Toast {
  id: number;
  text: string;
  danger: boolean;
}

interface Store {
  state: AppState | null;
  library: Library | null;
  samples: Sample[];
  toasts: Toast[];
  /** The profile editor, while it is open on the Automations tab. */
  editing: EditorRequest | null;
  apply: (event: AppEvent) => void;
  toast: (text: string, danger?: boolean) => void;
  dismiss: (id: number) => void;
}

/** What the editor was opened on: a saved profile, a past roast, or nothing. */
export interface EditorRequest {
  profileId?: string;
  roastId?: string;
}

let nextToast = 1;

/** The roast at this moment, for filling into announcements. */
function speechValues(state: AppState | null): SpeechValues {
  const session = state?.session;
  if (!session) return {};
  const roasting = session.phase === "roasting" || session.phase === "cooling";
  return { temp: session.bt, air: session.et, target: session.controls.target, time: roasting ? session.t : null };
}

/** Best effort: a voice that fails must not get in the way of the roast. */
function announce(spoken: Spoken | null, voice: string | undefined) {
  if (spoken && voice !== undefined) void api.speak(spoken.text, voice, spoken.urgent)?.catch(() => {});
}

export const useStore = create<Store>((set, get) => ({
  state: null,
  library: null,
  samples: [],
  toasts: [],
  editing: null,
  apply: (event) => {
    switch (event.type) {
      case "state": {
        const before = get().state?.connection;
        const settings = get().library?.settings;
        if (before && settings) {
          const spoken = spokenConnection(before, event.data.connection, settings.speech, settings.unit, speechValues(event.data));
          announce(spoken, settings.speech.voice);
        }
        set({ state: event.data });
        break;
      }
      case "library":
        set({ library: event.data });
        break;
      case "samples": {
        const { reset, samples } = event.data;
        const kept = reset ? [] : get().samples;
        const last = kept.length ? kept[kept.length - 1].t : -Infinity;
        set({ samples: kept.concat(samples.filter((s) => s.t > last)) });
        break;
      }
      case "notice": {
        const settings = get().library?.settings;
        const unit = settings?.unit ?? "C";
        if (event.data.kind === "drop_due") dropAlert();
        const toast = noticeText(event.data, unit);
        if (toast) get().toast(toast.text, toast.danger);
        if (settings) announce(spokenNotice(event.data, settings.speech, unit, speechValues(get().state)), settings.speech.voice);
        break;
      }
    }
  },
  toast: (text, danger = false) => {
    // The same complaint repeated is one toast.
    if (get().toasts.some((t) => t.text === text && t.danger === danger)) return;
    const id = nextToast++;
    set({ toasts: [...get().toasts, { id, text, danger }] });
    // Safety alerts stay until dismissed.
    if (!danger) setTimeout(() => get().dismiss(id), TOAST_MS);
  },
  dismiss: (id) => set({ toasts: get().toasts.filter((t) => t.id !== id) }),
}));

let started = false;

export async function connectStore() {
  if (started) return;
  started = true;
  await api.onEvent((e) => useStore.getState().apply(e));
  const first = await api.snapshot();
  useStore.setState({ state: first.state, library: first.library, samples: first.samples });
}

/** Shows a failed command to the user instead of losing it. */
export function attempt<T>(work: Promise<T>): Promise<T | undefined> {
  return work.catch((e: unknown) => {
    useStore.getState().toast(String(e), true);
    return undefined;
  });
}

export const send = (intent: Intent) => attempt(api.dispatch(intent));
