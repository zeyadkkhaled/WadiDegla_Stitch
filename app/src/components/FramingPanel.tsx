import { useEffect, useState } from "react";
import { api, errText, type Framing, type Pose, type Venue } from "../api";
import { t } from "../strings";
import { ErrorBox, Section, Spinner } from "./ui";
import StitchedPreview from "./StitchedPreview";

/**
 * Full-pitch framing after calibration: mode (Fit pitch / No empty areas /
 * Manual), projection (Flat / Curved), the preview with the pitch outline
 * drawn on it, and the "Is the whole pitch visible?" confirmation.
 */
export default function FramingPanel({ matchId, venue, onChange, start }: { matchId: string; venue: Venue; onChange: (v: Venue) => void; start: number }) {
  const s = t.framing;
  const current = venue.full_pitch_views.find(([k]) => k === "3840x1080")?.[1];
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [manual, setManual] = useState<Pose>(() => ({
    yaw: venue.manual?.[0] ?? current?.yaw ?? 0,
    pitch: venue.manual?.[1] ?? current?.pitch ?? 0,
    fov: venue.manual?.[2] ?? current?.fov ?? 45,
    cylindrical: venue.cylindrical,
    fill: true,
  }));
  const [version, setVersion] = useState(0);

  useEffect(() => {
    setManual((m) => ({ ...m, cylindrical: venue.cylindrical }));
  }, [venue.cylindrical]);

  const apply = async (framing: Framing, cylindrical: boolean, confirmed: boolean, manualPose: [number, number, number] | null = null) => {
    setBusy(true);
    setError(null);
    try {
      const v = await api.setVenueFraming({ venue_id: venue.id, framing, cylindrical, manual: manualPose, confirmed });
      onChange(v);
      const nv = v.full_pitch_views.find(([k]) => k === "3840x1080")?.[1];
      if (nv && framing !== "manual") setManual({ yaw: nv.yaw, pitch: nv.pitch, fov: nv.fov, cylindrical, fill: true });
      setVersion((x) => x + 1);
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };

  const isManual = venue.framing === "manual";
  const slider = (label: string, key: "yaw" | "pitch" | "fov", min: number, max: number, step: number, tip: string) => (
    <label className="block text-xs text-muted" title={tip}>
      <span className="flex justify-between">
        <span>{label}</span>
        <span className="tabular-nums">{key === "fov" ? `${manual[key].toFixed(1)}°` : `${((manual[key] * 180) / Math.PI).toFixed(1)}°`}</span>
      </span>
      <input
        type="range"
        className="w-full accent-[var(--accent)]"
        min={min}
        max={max}
        step={step}
        value={manual[key]}
        onChange={(e) => setManual((m) => ({ ...m, [key]: Number(e.target.value) }))}
      />
    </label>
  );

  return (
    <Section title={s.title} right={busy ? <Spinner /> : null}>
      <div className="mb-3 flex flex-wrap items-center gap-6 text-sm">
        <div className="flex items-center gap-2" title={s.framingTip}>
          <span className="label mb-0">{s.framing}</span>
          {(
            [
              ["fit_pitch", s.fit],
              ["no_empty", s.noEmpty],
              ["manual", s.manual],
            ] as const
          ).map(([k, label]) => (
            <button
              key={k}
              disabled={busy}
              className={`btn btn-sm ${venue.framing === k ? "btn-primary" : ""}`}
              onClick={() => apply(k, venue.cylindrical, false, k === "manual" ? [manual.yaw, manual.pitch, manual.fov] : null)}
            >
              {label}
            </button>
          ))}
        </div>
        <div className="flex items-center gap-2" title={s.projectionTip}>
          <span className="label mb-0">{s.projection}</span>
          {(
            [
              [false, s.flat],
              [true, s.curved],
            ] as const
          ).map(([c, label]) => (
            <button
              key={String(c)}
              disabled={busy}
              className={`btn btn-sm ${venue.cylindrical === c ? "btn-primary" : ""}`}
              onClick={() => apply(venue.framing, c, false, isManual ? [manual.yaw, manual.pitch, manual.fov] : null)}
            >
              {label}
            </button>
          ))}
        </div>
      </div>
      <p className="mb-3 text-xs text-muted">
        {venue.framing === "fit_pitch" ? s.fitHelp : venue.framing === "no_empty" ? s.noEmptyHelp : s.manualHelp}
      </p>
      {isManual && (
        <div className="mb-3 grid grid-cols-3 gap-4">
          {slider(s.pan, "yaw", -0.8, 0.8, 0.005, s.panTip)}
          {slider(s.tilt, "pitch", -0.6, 0.4, 0.005, s.tiltTip)}
          {slider(s.zoom, "fov", 15, 100, 0.5, s.zoomTip)}
        </div>
      )}
      <StitchedPreview id={matchId} start={start} version={version} outline hideViewToggle pose={isManual ? manual : null} />
      {error && <ErrorBox message={error} onClose={() => setError(null)} />}
      <div className="mt-3 flex flex-wrap items-center gap-3 rounded-lg bg-panel2 p-3 text-sm">
        <span className="font-medium">{s.question}</span>
        {venue.framing_confirmed && <span className="chip">{s.confirmed}</span>}
        <span className="ml-auto flex gap-2">
          {isManual && (
            <button className="btn btn-sm" disabled={busy} onClick={() => apply("manual", venue.cylindrical, false, [manual.yaw, manual.pitch, manual.fov])}>
              {s.saveManual}
            </button>
          )}
          <button
            className="btn btn-sm"
            disabled={busy || isManual}
            onClick={() => apply("manual", venue.cylindrical, false, [manual.yaw, manual.pitch, manual.fov])}
          >
            {s.no}
          </button>
          <button
            className="btn btn-sm btn-primary"
            disabled={busy}
            onClick={() => apply(venue.framing, venue.cylindrical, true, isManual ? [manual.yaw, manual.pitch, manual.fov] : null)}
          >
            {s.yes}
          </button>
        </span>
      </div>
    </Section>
  );
}
