import { useEffect, useState } from "react";
import * as api from "../ipc/api";
import type { Cue } from "../ipc/bindings/Cue";
import type { CueSetting } from "../ipc/bindings/CueSetting";
import type { Speech } from "../ipc/bindings/Speech";
import type { TempUnit } from "../ipc/bindings/TempUnit";
import { CUES, VARIABLES, cueOn, fill, wording } from "../lib/speech";
import { attempt } from "../store";
import { CommitInput, Switch, Tooltip } from "./ui";

/** Which events are read aloud, in which voice and words. Hidden where there are no voices. */
export function VoiceSettings({ speech, unit, onChange }: { speech: Speech; unit: TempUnit; onChange: (speech: Speech) => void }) {
  const [voices, setVoices] = useState<string[]>([]);
  useEffect(() => {
    let current = true;
    api.voices().then((v) => current && setVoices(v ?? []), () => {});
    return () => {
      current = false;
    };
  }, []);
  if (!voices.length) return null;

  const hear = (text: string) => void attempt(api.speak(text, speech.voice, true));
  const change = (cue: Cue, next: Partial<CueSetting>) =>
    onChange({ ...speech, cues: { ...speech.cues, [cue]: { on: cueOn(speech, cue), text: speech.cues[cue]?.text ?? "", ...next } } });

  return (
    <section>
      <h2 className="h3">Voice announcements</h2>
      <div className="card rows">
        <div>
          <span className="text"><span className="t1">Read events aloud</span><span className="t2">Through your Mac's speakers, while the app is open</span></span>
          <Switch checked={speech.enabled} label="Read events aloud" onChange={(enabled) => onChange({ ...speech, enabled })} />
        </div>
        {speech.enabled && (
          <>
            <div>
              <span className="text"><span className="t1">Voice</span><span className="t2">More can be downloaded in System Settings → Accessibility → Spoken Content</span></span>
              <select className="sel" aria-label="Voice" value={speech.voice} onChange={(e) => onChange({ ...speech, voice: e.target.value })}>
                <option value="">System voice (your Mac's)</option>
                {speech.voice && !voices.includes(speech.voice) && <option value={speech.voice}>{speech.voice} (not installed)</option>}
                {voices.map((v) => <option key={v} value={v}>{v}</option>)}
              </select>
              <button type="button" className="btn on-s2" style={{ height: 44, fontSize: 13 }} onClick={() => hear("Hello. This is how your roast announcements will sound.")}>Test</button>
            </div>
            <div>
              <span className="text">
                <span className="t1">Wording</span>
                <span className="t2">{"Write your own, or leave a box empty for the usual words. Anything like {temp} is filled in as it speaks."}</span>
              </span>
              <Tooltip label="What can be filled in">
                <span className="tip-title">Filled in as it speaks</span>
                {VARIABLES.map(({ name, meaning, example }) => (
                  <span className="tip-row" key={name}>
                    <code>{`{${name}}`}</code>
                    <span>{meaning}, such as “{example}”</span>
                  </span>
                ))}
                <span className="tip-note">Temperatures follow your °C or °F setting and already say “degrees”.</span>
              </Tooltip>
            </div>
            {CUES.map(({ cue, label, words, sample }) => (
              <div key={cue} style={{ flexWrap: "wrap" }}>
                <span className="text">
                  <span className="t1">{label}</span>
                  <CommitInput
                    className="input"
                    style={{ marginTop: 6 }}
                    aria-label={`Words for ${label}`}
                    placeholder={words}
                    value={speech.cues[cue]?.text ?? ""}
                    onCommit={(text) => change(cue, { text })}
                  />
                </span>
                <button
                  type="button"
                  className="btn-icon on-s2"
                  aria-label={`Hear ${label}`}
                  onClick={() => hear(fill(wording(speech, cue), sample, unit))}
                >
                  ▶
                </button>
                <Switch checked={cueOn(speech, cue)} label={`Announce ${label}`} onChange={(on) => change(cue, { on })} />
              </div>
            ))}
          </>
        )}
      </div>
    </section>
  );
}
