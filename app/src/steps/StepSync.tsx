import { useStepTour } from "../store";
import { useEffect, useState } from "react";
import { api, errText, fmtTime, type MatchProject } from "../api";
import { t } from "../strings";
import { Confidence, ErrorBox, Section, Spinner } from "../components/ui";

export default function StepSync({
  m,
  onChange,
  onNext,
  busy,
}: {
  m: MatchProject;
  onChange: (m: MatchProject) => void;
  onNext: () => void;
  busy: boolean;
}) {
  useStepTour("sync");
  const s = m.sync;
  const offset = m.sync_override ?? s?.offset_frames ?? 0;
  const fps = s?.fps ?? 30;
  const [time, setTime] = useState<number>(m.suggestion ? (m.suggestion.start + m.suggestion.end) / 2 : 60);
  const [frames, setFrames] = useState<{ left: string; right: string; duration: number } | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!s) return;
    let stale = false;
    setLoading(true);
    const h = setTimeout(() => {
      api
        .cameraFrames(m.id, time, 900)
        .then((f) => !stale && setFrames(f))
        .catch((e) => !stale && setError(errText(e)))
        .finally(() => !stale && setLoading(false));
    }, 120);
    return () => {
      stale = true;
      clearTimeout(h);
    };
  }, [m.id, time, offset, s]);

  if (!s) return busy ? null : <ErrorBox message="The videos are not prepared yet." />;

  const nudge = async (d: number) => {
    try {
      onChange(await api.setSyncOverride(m.id, offset + d));
    } catch (e) {
      setError(errText(e));
    }
  };

  return (
    <div className="space-y-4">
      <p className="max-w-3xl text-sm text-muted">{t.sync.intro}</p>
      <div className="grid grid-cols-3 gap-4">
        <Section title={t.sync.offset} tour="sync-offset">
          <div className="text-2xl font-semibold tabular-nums">
            {(offset / fps).toFixed(2)} s <span className="text-sm text-muted">({offset} {t.sync.frames})</span>
          </div>
          <div className="mt-1 text-xs text-muted">
            {offset > 0 ? "The right phone started first." : offset < 0 ? "The left phone started first." : "Both started together."}
            {m.sync_override !== null && " (set by hand)"}
          </div>
        </Section>
        <Section title={t.sync.confidence}>
          <Confidence value={s.confidence} />
          <div className="mt-2 text-xs text-muted">{s.verdict}</div>
        </Section>
        <Section title={t.sync.nudge} tour="sync-nudge">
          <div className="flex flex-wrap gap-2">
            {[-10, -1, 1, 10].map((d) => (
              <button key={d} className="btn btn-sm" onClick={() => nudge(d)}>
                {d > 0 ? `+${d}` : d} fr
              </button>
            ))}
            <button className="btn btn-sm" disabled={m.sync_override === null} onClick={async () => onChange(await api.setSyncOverride(m.id, null))}>
              {t.sync.reset}
            </button>
          </div>
        </Section>
      </div>
      <Section
        tour="sync-preview"
        title="Side by side"
        right={
          <span className="text-xs text-muted">
            {loading && <Spinner />} {fmtTime(time)} / {fmtTime(frames?.duration ?? 0)}
          </span>
        }
      >
        <div className="grid grid-cols-2 gap-2">
          {frames ? (
            <>
              <img src={frames.left} className="w-full rounded-lg" />
              <img src={frames.right} className="w-full rounded-lg" />
            </>
          ) : (
            <div className="col-span-2 flex h-48 items-center justify-center">
              <Spinner />
            </div>
          )}
        </div>
        <input
          type="range"
          className="mt-3 w-full accent-[var(--accent)]"
          min={0}
          max={frames?.duration ?? 100}
          step={0.5}
          value={time}
          onChange={(e) => setTime(Number(e.target.value))}
        />
        <div className="mt-1 flex gap-2">
          {[-1, -1 / fps, 1 / fps, 1].map((d) => (
            <button key={d} className="btn btn-sm" onClick={() => setTime((x) => Math.max(0, x + d))}>
              {Math.abs(d) < 0.5 ? (d < 0 ? "◀ 1 frame" : "1 frame ▶") : d < 0 ? "◀ 1 s" : "1 s ▶"}
            </button>
          ))}
        </div>
      </Section>
      {error && <ErrorBox message={error} onClose={() => setError(null)} />}
      <div className="flex justify-end">
        <button className="btn btn-primary" onClick={onNext}>
          {t.sync.next}
        </button>
      </div>
    </div>
  );
}
