import { useState } from "react";
import { api, errText, fmtTime, type MatchProject } from "../api";
import { t } from "../strings";
import { useStore } from "../store";
import { ErrorBox, Section, Spinner } from "../components/ui";
import JobList from "../components/JobList";

const FULL_SIZES: [number, number, string][] = [
  [3840, 1080, "3840 x 1080 (recommended)"],
  [2560, 720, "2560 x 720"],
  [1920, 540, "1920 x 540"],
  [1920, 1080, "1920 x 1080 (16:9 with bars)"],
];
const BC_SIZES: [number, number, string][] = [
  [1920, 1080, "1920 x 1080"],
  [1280, 720, "1280 x 720"],
  [3840, 2160, "3840 x 2160"],
];

export default function StepExport({ m }: { m: MatchProject }) {
  const { settings, jobs } = useStore();
  const [full, setFull] = useState(true);
  const [bc, setBc] = useState(false);
  const [fullSize, setFullSize] = useState(0);
  const [bcSize, setBcSize] = useState(0);
  const [quality, setQuality] = useState(settings?.default_quality ?? "standard");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const total = m.segments.reduce((a, s) => a + (s.end - s.start), 0);
  const myJobs = jobs.filter((j) => j.match_id === m.id && j.kind === "export");

  const go = async (preview: boolean) => {
    setBusy(true);
    setError(null);
    try {
      await api.startExport({
        id: m.id,
        full_pitch: full,
        broadcast: bc,
        full_size: [FULL_SIZES[fullSize][0], FULL_SIZES[fullSize][1]],
        broadcast_size: [BC_SIZES[bcSize][0], BC_SIZES[bcSize][1]],
        quality,
        preview_secs: preview ? 60 : null,
      });
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-4">
      <div className="grid grid-cols-2 gap-4">
        <Section title={t.export.fullPitch}>
          <label className="flex items-start gap-3 text-sm">
            <input type="checkbox" className="mt-1" checked={full} onChange={(e) => setFull(e.target.checked)} />
            <span className="text-muted">{t.export.fullPitchHelp}</span>
          </label>
          <label className="label mt-3">{t.export.size}</label>
          <select className="input" value={fullSize} onChange={(e) => setFullSize(Number(e.target.value))} disabled={!full}>
            {FULL_SIZES.map((s, i) => (
              <option key={s[2]} value={i}>
                {s[2]}
              </option>
            ))}
          </select>
        </Section>
        <Section title={t.export.broadcast}>
          <label className="flex items-start gap-3 text-sm">
            <input type="checkbox" className="mt-1" checked={bc} onChange={(e) => setBc(e.target.checked)} />
            <span className="text-muted">{t.export.broadcastHelp}</span>
          </label>
          <label className="label mt-3">{t.export.size}</label>
          <select className="input" value={bcSize} onChange={(e) => setBcSize(Number(e.target.value))} disabled={!bc}>
            {BC_SIZES.map((s, i) => (
              <option key={s[2]} value={i}>
                {s[2]}
              </option>
            ))}
          </select>
        </Section>
      </div>
      <Section title={t.export.quality}>
        <div className="flex items-center gap-6">
          {(["draft", "standard", "high"] as const).map((q) => (
            <label key={q} className="flex items-center gap-2 text-sm">
              <input type="radio" checked={quality === q} onChange={() => setQuality(q)} />
              {t.export[q]}
            </label>
          ))}
          <span className="ml-auto text-xs text-muted">
            {m.segments.length} part(s), {fmtTime(total)} of video. Saved to {settings?.output_dir}
          </span>
        </div>
      </Section>
      {error && <ErrorBox message={error} onClose={() => setError(null)} />}
      <div className="flex justify-end gap-2">
        <button className="btn" disabled={busy || (!full && !bc)} onClick={() => go(true)}>
          {t.export.preview}
        </button>
        <button className="btn btn-primary" disabled={busy || (!full && !bc)} onClick={() => go(false)}>
          {busy && <Spinner />} {t.export.start}
        </button>
      </div>
      <Section title={t.jobs.title}>
        <JobList jobs={myJobs} />
      </Section>
    </div>
  );
}
