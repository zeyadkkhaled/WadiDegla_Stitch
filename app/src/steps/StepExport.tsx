import { useEffect, useMemo, useState } from "react";
import {
  api,
  errText,
  fmtBytes,
  fmtTime,
  type AiDiagnostics,
  type ClockOptions,
  type ExportEstimate,
  type Follow,
  type MatchProject,
  type Speed,
  steadyPoint,
} from "../api";
import { t } from "../strings";
import { useStore, useStepTour } from "../store";
import { ErrorBox, Section, Spinner } from "../components/ui";
import JobList from "../components/JobList";
import ClockPanel, { defaultClock } from "../components/ClockPanel";

// [width, height, label]. Height 0 = custom width (32:9).
const FULL_SIZES: [number, number, string][] = [
  [5120, 1440, "5120 x 1440 (sharpest, big files)"],
  [3840, 1080, "3840 x 1080 (recommended)"],
  [2560, 720, "2560 x 720"],
  [1920, 540, "1920 x 540 (small)"],
  [1920, 1080, "1920 x 1080 (16:9 TV, with bars)"],
  [3840, 2160, "3840 x 2160 (16:9 4K TV, with bars)"],
  [0, 0, "Custom width..."],
];
const BC_SIZES: [number, number, string][] = [
  [3840, 2160, "3840 x 2160 (4K)"],
  [1920, 1080, "1920 x 1080 (recommended)"],
  [1280, 720, "1280 x 720"],
];
type Quality = "draft" | "standard" | "high" | "archive";
const Q_VALUE: Record<Quality, number> = {
  draft: 26,
  standard: 36,
  high: 50,
  archive: 75,
};

export default function StepExport({ m }: { m: MatchProject }) {
  useStepTour("export");
  const { settings, jobs } = useStore();
  const [full, setFull] = useState(true);
  const [bc, setBc] = useState(false);
  const [fullSize, setFullSize] = useState(1);
  const [customW, setCustomW] = useState(3200);
  const [bcSize, setBcSize] = useState(1);
  const [quality, setQuality] = useState<Quality>(
    (settings?.default_quality as Quality) ?? "standard",
  );
  const [advanced, setAdvanced] = useState(false);
  const [showAdv, setShowAdv] = useState(false);
  const [qValue, setQValue] = useState<number | null>(null);
  const [codec, setCodec] = useState("hevc");
  const [codecs, setCodecs] = useState<[string, string, boolean][]>([]);
  const [fpsOut, setFpsOut] = useState<number | null>(null);
  const [audio, setAudio] = useState(true);
  const [separate, setSeparate] = useState(false);
  const [follow, setFollow] = useState<Follow>("balanced");
  const [speed, setSpeed] = useState<Speed>("normal");
  const [ai, setAi] = useState<AiDiagnostics | null | undefined>(undefined);
  const [est, setEst] = useState<ExportEstimate | null>(null);
  const [estimating, setEstimating] = useState(false);
  const [clock, setClock] = useState<ClockOptions>(
    () => m.clock ?? defaultClock(m),
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api
      .aiStatus()
      .then(setAi)
      .catch(() => setAi(null));
    api
      .outputCodecs()
      .then((c) => {
        setCodecs(c);
        if (c.length && !c.some((x) => x[0] === "hevc")) setCodec(c[0][0]);
      })
      .catch(() => setCodecs([]));
  }, []);

  const aiOk = ai === undefined || (ai !== null && ai.providers.length > 0);
  const aiCpu =
    ai != null &&
    ai.providers.length > 0 &&
    ai.providers.every((p) => p === "CPU");
  const total = m.segments.reduce((a, s) => a + (s.end - s.start), 0);
  const myJobs = jobs.filter((j) => j.match_id === m.id && j.kind === "export");
  const clips =
    m.segments.length > (m.main_parts ?? m.segments.length) ||
    m.segments.length > 2;
  // ~6 fps on a typical laptop processor (measured GPU speed is ~28 fps).
  const cpuEta = fmtTime((total * 30) / 6);

  const fullDims = useMemo<[number, number]>(() => {
    const [w, h] = FULL_SIZES[fullSize];
    if (w > 0) return [w, h];
    const cw = Math.max(1280, Math.min(7680, Math.round(customW / 16) * 16));
    return [cw, Math.round((cw * 1080) / 3840 / 2) * 2];
  }, [fullSize, customW]);

  // Previews start on a steady part (clear of bumps), unless moved by hand.
  const seg0 = m.segments[0] ?? { start: 0, end: Infinity };
  const [previewAt, setPreviewAt] = useState<number | null>(null);
  const [movePreview, setMovePreview] = useState(false);
  const autoAt = steadyPoint(m.suggestion, seg0.start, 60, seg0.start, seg0.end);
  const opts = (preview: number | null, only?: "broadcast") => ({
    preview_at: preview ? previewAt : null,
    id: m.id,
    full_pitch: only ? false : full,
    broadcast: only ? true : bc,
    full_size: fullDims,
    broadcast_size: [BC_SIZES[bcSize][0], BC_SIZES[bcSize][1]] as [
      number,
      number,
    ],
    quality,
    preview_secs: preview,
    broadcast_opts: { follow, speed },
    codec,
    quality_value: advanced ? qValue : null,
    fps_out: fpsOut,
    audio,
    separate_clips: separate,
  });

  // Any change makes the last prediction stale.
  useEffect(
    () => setEst(null),
    [
      full,
      bc,
      fullDims,
      bcSize,
      quality,
      advanced,
      qValue,
      codec,
      fpsOut,
      audio,
      follow,
      speed,
    ],
  );

  const go = async (preview: number | null, only?: "broadcast") => {
    setBusy(true);
    setError(null);
    try {
      await api.saveClock(m.id, clock);
      await api.startExport(opts(preview, only));
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };

  const estimate = async () => {
    setEstimating(true);
    setError(null);
    try {
      setEst(await api.estimateExport(opts(null)));
    } catch (e) {
      setError(errText(e));
    } finally {
      setEstimating(false);
    }
  };

  const tooBig = est != null && est.disk_needed > est.free;
  const cq = Math.round(40 - 0.28 * (qValue ?? Q_VALUE[quality]));

  return (
    <div className="space-y-4">
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-2" data-tour="export-views">
        <Section title={t.export.fullPitch}>
          <label className="flex items-start gap-3 text-sm">
            <input
              type="checkbox"
              className="mt-1"
              checked={full}
              onChange={(e) => setFull(e.target.checked)}
            />
            <span className="text-muted">{t.export.fullPitchHelp}</span>
          </label>
          <label className="label mt-3">{t.export.size}</label>
          <select
            className="input"
            value={fullSize}
            onChange={(e) => setFullSize(Number(e.target.value))}
            disabled={!full}
          >
            {FULL_SIZES.map((s, i) => (
              <option key={s[2]} value={i}>
                {s[2]}
              </option>
            ))}
          </select>
          {FULL_SIZES[fullSize][0] === 0 && (
            <div className="mt-2 flex items-center gap-2 text-sm">
              <input
                type="number"
                className="input w-28"
                min={1280}
                max={7680}
                step={16}
                value={customW}
                onChange={(e) => setCustomW(Number(e.target.value))}
              />
              <span className="text-muted">
                {t.export.width} → {fullDims[0]} x {fullDims[1]}
              </span>
            </div>
          )}
        </Section>
        <Section title={t.export.broadcast}>
          <label className="flex items-start gap-3 text-sm">
            <input
              type="checkbox"
              className="mt-1"
              checked={bc}
              onChange={(e) => setBc(e.target.checked)}
              disabled={!aiOk}
            />
            <span className="text-muted">{t.export.broadcastHelp}</span>
          </label>
          <label className="label mt-3">{t.export.size}</label>
          <select
            className="input"
            value={bcSize}
            onChange={(e) => setBcSize(Number(e.target.value))}
            disabled={!bc}
          >
            {BC_SIZES.map((s, i) => (
              <option key={s[2]} value={i}>
                {s[2]}
              </option>
            ))}
          </select>
          <div className="mt-3 grid grid-cols-2 gap-3">
            <div title={t.export.followHelp}>
              <label className="label">{t.export.follow}</label>
              <select
                className="input"
                value={follow}
                onChange={(e) => setFollow(e.target.value as Follow)}
                disabled={!bc}
              >
                <option value="balanced">{t.export.followBalanced}</option>
                <option value="ball">{t.export.followBall}</option>
                <option value="players">{t.export.followPlayers}</option>
              </select>
            </div>
            <div title={t.export.speedHelp}>
              <label className="label">{t.export.speed}</label>
              <select
                className="input"
                value={speed}
                onChange={(e) => setSpeed(e.target.value as Speed)}
                disabled={!bc}
              >
                <option value="calm">{t.export.speedCalm}</option>
                <option value="normal">{t.export.speedNormal}</option>
                <option value="fast">{t.export.speedFast}</option>
              </select>
            </div>
          </div>
          {!aiOk && (
            <p className="mt-3 text-sm text-red-400">{t.export.aiMissing}</p>
          )}
          {aiCpu && bc && (
            <p className="mt-3 text-sm text-amber-400">
              {(/Mac/i.test(navigator.userAgent) ? t.export.cpuWarningMac : t.export.cpuWarning).replace("{eta}", cpuEta)}
            </p>
          )}
          <button
            className="btn mt-3"
            disabled={busy || !aiOk}
            onClick={() => go(30, "broadcast")}
            title={t.export.bcPreviewHelp}
          >
            {t.export.bcPreview}
          </button>
        </Section>
      </div>

      <Section title={t.export.quality} tour="export-quality">
        <div className="flex flex-wrap items-center gap-6">
          {(["draft", "standard", "high", "archive"] as const).map((q) => (
            <label
              key={q}
              className="flex items-center gap-2 text-sm"
              title={t.export.qualityHelp[q]}
            >
              <input
                type="radio"
                checked={quality === q}
                onChange={() => {
                  setQuality(q);
                  setQValue(null);
                }}
              />
              {t.export[q]}
            </label>
          ))}
          <span className="ml-auto text-xs text-muted">
            {t.export.qualityHelp[quality]}
          </span>
        </div>
      </Section>

      {/* Advanced options, folded away by default */}
      <div className="card p-0" data-tour="export-advanced">
        <button
          className="flex w-full items-center justify-between px-6 py-4 text-left"
          onClick={() => setShowAdv((v) => !v)}
        >
          <span>
            <span className="font-display text-base font-semibold">
              {t.export.advancedTitle}
            </span>
            <span className="ml-3 text-xs text-muted">
              {t.export.advancedSummary}
            </span>
          </span>
          <span className="text-muted">{showAdv ? "▲" : "▼"}</span>
        </button>
        {showAdv && (
          <div className="space-y-5 border-t border-line px-6 py-5">
            <label className="flex items-center gap-2 text-sm">
              <input
                type="checkbox"
                checked={advanced}
                onChange={(e) => setAdvanced(e.target.checked)}
              />
              {t.export.advanced}
            </label>
            {advanced && (
              <div className="mt-3 flex items-center gap-3 text-sm">
                <span className="text-muted">{t.export.smaller}</span>
                <input
                  type="range"
                  min={20}
                  max={95}
                  value={qValue ?? Q_VALUE[quality]}
                  onChange={(e) => setQValue(Number(e.target.value))}
                  className="w-72"
                />
                <span className="text-muted">{t.export.better}</span>
                <span className="tabular-nums">CQ {cq}</span>
              </div>
            )}
            <div className="grid grid-cols-2 gap-4 md:grid-cols-4">
              <div title={t.export.codecHelp}>
                <label className="label">{t.export.codec}</label>
                <select
                  className="input"
                  value={codec}
                  onChange={(e) => setCodec(e.target.value)}
                >
                  {(codecs.length
                    ? codecs
                    : ([
                        ["hevc", "", true],
                        ["h264", "", true],
                      ] as [string, string, boolean][])
                  ).map(([c, enc, hw]) => (
                    <option key={c} value={c}>
                      {t.export.codecs[c as "hevc" | "h264" | "av1"]}
                      {enc && !hw ? ` (${t.export.software})` : ""}
                    </option>
                  ))}
                </select>
              </div>
              <div>
                <label className="label">{t.export.frameRate}</label>
                <select
                  className="input"
                  value={fpsOut ?? ""}
                  onChange={(e) =>
                    setFpsOut(e.target.value ? Number(e.target.value) : null)
                  }
                >
                  <option value="">{t.export.fpsSource}</option>
                  <option value="30">30 fps</option>
                  <option value="25">25 fps</option>
                </select>
              </div>
              <div>
                <label className="label">{t.export.audio}</label>
                <select
                  className="input"
                  value={audio ? "keep" : "mute"}
                  onChange={(e) => setAudio(e.target.value === "keep")}
                >
                  <option value="keep">{t.export.audioKeep}</option>
                  <option value="mute">{t.export.audioMute}</option>
                </select>
              </div>
              {clips && (
                <div>
                  <label className="label">{t.export.clips}</label>
                  <select
                    className="input"
                    value={separate ? "sep" : "join"}
                    onChange={(e) => setSeparate(e.target.value === "sep")}
                  >
                    <option value="join">{t.export.clipsJoin}</option>
                    <option value="sep">{t.export.clipsSeparate}</option>
                  </select>
                </div>
              )}
            </div>
          </div>
        )}
      </div>

      <ClockPanel m={m} clock={clock} onChange={setClock} />

      <Section
        tour="export-estimate"
        title={t.export.estimate}
        right={
          <button
            className="btn btn-sm"
            disabled={estimating || (!full && !bc)}
            onClick={estimate}
          >
            {estimating && <Spinner />}{" "}
            {estimating ? t.export.estimating : t.export.estimateBtn}
          </button>
        }
      >
        <div className="text-sm text-muted">
          {m.segments.length} part(s), {fmtTime(total)} of video.{" "}
          {t.export.savedTo} {settings?.output_dir}
        </div>
        {est && (
          <div className="mt-2 space-y-1 text-sm">
            <div>
              {t.export.predicted}: <b>{fmtBytes(est.bytes)}</b>,{" "}
              {t.export.about} <b>{fmtTime(est.secs)}</b>
              {!est.measured && (
                <span className="text-muted"> ({t.export.rough})</span>
              )}
            </div>
            <div className={tooBig ? "text-red-400" : "text-muted"}>
              {t.export.diskNeeded
                .replace("{need}", fmtBytes(est.disk_needed))
                .replace("{free}", fmtBytes(est.free))}
            </div>
            {est.reprepare_bytes > 0 && (
              <div className="text-amber-400">
                {t.export.reprepare.replace(
                  "{size}",
                  fmtBytes(est.reprepare_bytes),
                )}
              </div>
            )}
          </div>
        )}
        {!settings?.keep_intermediates && (
          <p className="mt-2 text-xs text-muted">{t.export.autoClean}</p>
        )}
      </Section>

      {error && <ErrorBox message={error} onClose={() => setError(null)} />}
      <div className="flex flex-wrap items-center justify-end gap-2 text-xs text-muted">
        <span>{(previewAt === null ? t.export.previewFrom : t.export.previewFromSet).replace("{t}", fmtTime(previewAt ?? autoAt))}</span>
        <button className="underline hover:text-ink" onClick={() => setMovePreview((v) => !v)}>{t.export.previewMove}</button>
        {previewAt !== null && (
          <button className="underline hover:text-ink" onClick={() => setPreviewAt(null)}>{t.export.previewAuto}</button>
        )}
        {movePreview && (
          <input
            type="range"
            className="w-64 accent-[var(--accent)]"
            min={seg0.start}
            max={Number.isFinite(seg0.end) ? Math.max(seg0.start, seg0.end - 30) : seg0.start + 3600}
            step={1}
            value={previewAt ?? autoAt}
            onChange={(e) => setPreviewAt(Number(e.target.value))}
          />
        )}
      </div>
      <div className="flex justify-end gap-2">
        <button
          className="btn"
          disabled={busy || (!full && !bc)}
          onClick={() => go(60)}
        >
          {t.export.preview}
        </button>
        <button
          className="btn btn-primary"
          disabled={busy || (!full && !bc) || tooBig}
          onClick={() => go(null)}
        >
          {busy && <Spinner />} {t.export.start}
        </button>
      </div>

      <Section title={t.jobs.title}>
        <JobList jobs={myJobs} />
      </Section>

      {m.exports.length > 0 && (
        <Section title={t.export.done}>
          <ul className="space-y-1 text-sm">
            {m.exports
              .slice()
              .reverse()
              .map((e) => (
                <li
                  key={e.path + e.finished}
                  className="flex justify-between gap-4"
                >
                  <span className="truncate" title={e.path}>
                    {e.path.split(/[\\/]/).pop()}
                  </span>
                  <span className="shrink-0 text-muted">
                    {e.width} x {e.height} ·{" "}
                    {e.size_bytes ? fmtBytes(e.size_bytes) : "-"} ·{" "}
                    {fmtTime(e.elapsed_secs)}
                  </span>
                </li>
              ))}
          </ul>
        </Section>
      )}
    </div>
  );
}
