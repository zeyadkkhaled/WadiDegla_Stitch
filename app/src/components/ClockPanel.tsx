import { useState } from "react";
import { api, errText, fmtTime, type ClockMode, type ClockOptions, type Corner, type MatchProject } from "../api";
import { t } from "../strings";
import { Section, Spinner } from "./ui";
import { parseTime } from "../steps/StepTrim";

/** Default clock for a match: 00:00 at the detected kick-off, second half at the half-time cut. */
export function defaultClock(m: MatchProject): ClockOptions {
  const half = 45;
  const main = m.segments.slice(0, m.main_parts ?? m.segments.length);
  const kick = m.suggestion?.start ?? main[0]?.start ?? 0;
  const short = (s: string, d: string) => (s.trim() || d).replace(/\s+/g, "").slice(0, 3).toUpperCase();
  return {
    enabled: false,
    mode: "recording",
    first: { t: kick, reading: 0 },
    second: main.length > 1 ? { t: main[1].start, reading: half * 60 } : null,
    half_minutes: half,
    home: short(m.home, "HOM"),
    away: short(m.away, "AWY"),
    home_score: 0,
    away_score: 0,
    show_score: true,
    corner: "top_left",
    scale: 1,
    opacity: 0.92,
  };
}

function TimeBox({ value, onChange, title }: { value: number; onChange: (v: number) => void; title?: string }) {
  const [text, setText] = useState(fmtTime(value));
  const [bad, setBad] = useState(false);
  const commit = () => {
    const v = parseTime(text);
    setBad(v == null);
    if (v != null) onChange(v);
  };
  return (
    <input
      className={`input w-24 py-1 text-sm ${bad ? "border-red-500" : ""}`}
      value={text}
      title={title ?? t.trim.timeHelp}
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => e.key === "Enter" && commit()}
    />
  );
}

/** Seconds the earlier phone recorded before the stitched timeline starts. */
export function recordingOffset(m: MatchProject): number {
  const frames = m.sync_override ?? m.sync?.offset_frames ?? 0;
  const fps = m.sync?.fps && m.sync.fps > 1 ? m.sync.fps : 30000 / 1001;
  return Math.abs(frames) / fps;
}

/** The mode in effect (same rule as the backend). */
export function clockMode(c: ClockOptions): ClockMode {
  return c.mode ?? (c.first && c.first.reading !== 0 ? "custom" : "recording");
}

export default function ClockPanel({ m, clock, onChange }: { m: MatchProject; clock: ClockOptions; onChange: (c: ClockOptions) => void }) {
  const mode = clockMode(clock);
  const manual = mode === "custom";
  const startT = m.segments[0]?.start ?? m.suggestion?.start ?? 0;
  const [previewT, setPreviewT] = useState((clock.first?.t ?? 0) + 600);
  const [img, setImg] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const set = (p: Partial<ClockOptions>) => onChange({ ...clock, ...p });
  const half = clock.half_minutes * 60;

  const preview = async () => {
    setBusy(true);
    setError(null);
    try {
      await api.saveClock(m.id, clock);
      const f = await api.stitchedFrame({ id: m.id, t: previewT, view: "full", width: 1600, clock: { ...clock, enabled: true } });
      setImg(f.image);
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Section
      tour="export-clock"
      title={t.clock.title}
      right={
        <label className="flex items-center gap-2 text-sm">
          <input type="checkbox" checked={clock.enabled} onChange={(e) => set({ enabled: e.target.checked })} />
          {t.clock.enable}
        </label>
      }
    >
      <p className="text-xs text-muted">{t.clock.help}</p>
      {clock.enabled && (
        <div className="mt-3 space-y-3 text-sm">
          <div className="flex flex-col gap-1">
            <label className="flex items-center gap-2">
              <input type="radio" checked={mode === "recording"} onChange={() => set({ mode: "recording" })} />
              <span className="font-medium">{t.clock.recording}</span>
              <span className="text-muted">
                ({t.clock.recordingStart.replace("{time}", fmtTime(recordingOffset(m) + startT))}) - {t.clock.isDefault}
              </span>
            </label>
            <label className="flex items-center gap-2">
              <input
                type="radio"
                checked={mode === "kick_off"}
                onChange={() => set({ mode: "kick_off", first: { t: m.suggestion?.start ?? clock.first?.t ?? 0, reading: 0 } })}
              />
              {t.clock.auto}
              {m.suggestion && <span className="text-muted">({fmtTime(m.suggestion.start)})</span>}
            </label>
            <label className="flex items-center gap-2">
              <input type="radio" checked={manual} onChange={() => set({ mode: "custom" })} />
              {t.clock.manual}
            </label>
          </div>
          {manual && (
            <div className="flex flex-wrap items-center gap-2">
              {t.clock.atVideo}
              <TimeBox value={clock.first?.t ?? 0} onChange={(v) => set({ first: { t: v, reading: clock.first?.reading ?? 0 } })} />
              {t.clock.reads}
              <TimeBox value={clock.first?.reading ?? 0} onChange={(v) => set({ first: { t: clock.first?.t ?? 0, reading: v } })} />
            </div>
          )}
          <div className="flex flex-wrap items-center gap-2">
            <label className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={clock.second != null}
                onChange={(e) => {
                  const main = m.segments.slice(0, m.main_parts ?? m.segments.length);
                  const guess = main[1]?.start ?? (clock.first?.t ?? 0) + half + 15 * 60;
                  set({ second: e.target.checked ? { t: guess, reading: half } : null });
                }}
              />
              {t.clock.secondHalf}
            </label>
            {clock.second && (
              <>
                <TimeBox value={clock.second.t} onChange={(v) => set({ second: { t: v, reading: half } })} />
                <span className="text-muted">{t.clock.secondHelp.replace("{min}", String(clock.half_minutes))}</span>
              </>
            )}
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {t.clock.halfLength}
            <input
              type="number"
              className="input w-20 py-1"
              min={10}
              max={60}
              value={clock.half_minutes}
              onChange={(e) => {
                const hm = Math.max(1, Number(e.target.value) || 45);
                set({ half_minutes: hm, second: clock.second ? { ...clock.second, reading: hm * 60 } : null });
              }}
            />
            {t.clock.minutes}
          </div>
          <div className="flex flex-wrap items-center gap-3">
            <label className="flex items-center gap-2">
              <input type="checkbox" checked={clock.show_score} onChange={(e) => set({ show_score: e.target.checked })} />
              {t.clock.showScore}
            </label>
            {clock.show_score && (
              <>
                <input className="input w-20 py-1" maxLength={4} value={clock.home} onChange={(e) => set({ home: e.target.value.toUpperCase() })} />
                <input
                  type="number"
                  className="input w-16 py-1"
                  min={0}
                  value={clock.home_score}
                  onChange={(e) => set({ home_score: Math.max(0, Number(e.target.value)) })}
                />
                <span>-</span>
                <input
                  type="number"
                  className="input w-16 py-1"
                  min={0}
                  value={clock.away_score}
                  onChange={(e) => set({ away_score: Math.max(0, Number(e.target.value)) })}
                />
                <input className="input w-20 py-1" maxLength={4} value={clock.away} onChange={(e) => set({ away: e.target.value.toUpperCase() })} />
              </>
            )}
          </div>
          <div className="flex flex-wrap items-center gap-4">
            <label className="flex items-center gap-2">
              {t.clock.position}
              <select className="input py-1" value={clock.corner} onChange={(e) => set({ corner: e.target.value as Corner })}>
                <option value="top_left">{t.clock.corners.top_left}</option>
                <option value="top_right">{t.clock.corners.top_right}</option>
                <option value="bottom_left">{t.clock.corners.bottom_left}</option>
                <option value="bottom_right">{t.clock.corners.bottom_right}</option>
              </select>
            </label>
            <label className="flex items-center gap-2">
              {t.clock.size}
              <input type="range" min={0.6} max={1.8} step={0.1} value={clock.scale} onChange={(e) => set({ scale: Number(e.target.value) })} />
            </label>
            <label className="flex items-center gap-2">
              {t.clock.opacity}
              <input type="range" min={0.4} max={1} step={0.05} value={clock.opacity} onChange={(e) => set({ opacity: Number(e.target.value) })} />
            </label>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {t.clock.previewAt}
            <TimeBox value={previewT} onChange={setPreviewT} />
            <button className="btn btn-sm" disabled={busy} onClick={preview}>
              {busy && <Spinner />} {t.clock.preview}
            </button>
          </div>
          {error && <div className="text-red-400">{error}</div>}
          {img && <img src={img} className="w-full rounded-lg" />}
          <p className="text-xs text-muted">{t.clock.note}</p>
        </div>
      )}
    </Section>
  );
}
