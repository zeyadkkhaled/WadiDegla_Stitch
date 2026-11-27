import { useEffect, useState } from "react";
import { api, errText, fmtTime, type AiDiagnostics, type Follow, type MatchProject, type Speed } from "../api";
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
  const [follow, setFollow] = useState<Follow>("balanced");
  const [speed, setSpeed] = useState<Speed>("normal");
  const [ai, setAi] = useState<AiDiagnostics | null | undefined>(undefined);
  useEffect(() => {
    api.aiStatus().then(setAi).catch(() => setAi(null));
  }, []);
  const aiOk = ai === undefined || (ai !== null && ai.providers.length > 0);
  const aiCpu = ai != null && ai.providers.length > 0 && ai.providers.every((p) => p === "CPU");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const total = m.segments.reduce((a, s) => a + (s.end - s.start), 0);
  const myJobs = jobs.filter((j) => j.match_id === m.id && j.kind === "export");

  // ~6 fps on a typical laptop processor (measured GPU speed is ~28 fps).
  const cpuEta = fmtTime((total * 30) / 6);
  const go = async (preview: number | null, only?: "broadcast") => {
    setBusy(true);
    setError(null);
    try {
      await api.startExport({
        id: m.id,
        full_pitch: only ? false : full,
        broadcast: only ? true : bc,
        full_size: [FULL_SIZES[fullSize][0], FULL_SIZES[fullSize][1]],
        broadcast_size: [BC_SIZES[bcSize][0], BC_SIZES[bcSize][1]],
        quality,
        preview_secs: preview,
        broadcast_opts: { follow, speed },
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
          <div className="mt-3 grid grid-cols-2 gap-3">
            <div title={t.export.followHelp}>
              <label className="label">{t.export.follow}</label>
              <select className="input" value={follow} onChange={(e) => setFollow(e.target.value as Follow)} disabled={!bc}>
                <option value="balanced">{t.export.followBalanced}</option>
                <option value="ball">{t.export.followBall}</option>
                <option value="players">{t.export.followPlayers}</option>
              </select>
            </div>
            <div title={t.export.speedHelp}>
              <label className="label">{t.export.speed}</label>
              <select className="input" value={speed} onChange={(e) => setSpeed(e.target.value as Speed)} disabled={!bc}>
                <option value="calm">{t.export.speedCalm}</option>
                <option value="normal">{t.export.speedNormal}</option>
                <option value="fast">{t.export.speedFast}</option>
              </select>
            </div>
          </div>
          {!aiOk && <p className="mt-3 text-sm text-red-400">{t.export.aiMissing}</p>}
          {aiCpu && bc && <p className="mt-3 text-sm text-amber-400">{t.export.cpuWarning.replace("{eta}", cpuEta)}</p>}
          <button className="btn mt-3" disabled={busy || !aiOk} onClick={() => go(30, "broadcast")}>
            {t.export.bcPreview}
          </button>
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
        <button className="btn" disabled={busy || (!full && !bc)} onClick={() => go(60)}>
          {t.export.preview}
        </button>
        <button className="btn btn-primary" disabled={busy || (!full && !bc)} onClick={() => go(null)}>
          {busy && <Spinner />} {t.export.start}
        </button>
      </div>
      <Section title={t.jobs.title}>
        <JobList jobs={myJobs} />
      </Section>
    </div>
  );
}
