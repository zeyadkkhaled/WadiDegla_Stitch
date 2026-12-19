import { useEffect, useMemo, useState } from "react";
import { api, errText, steadyPoint, type CameraIds, type FieldRoi, type LensChoice, type MatchProject, type Venue } from "../api";
import { t } from "../strings";
import { useStore, useStepTour } from "../store";
import { ErrorBox, Section, Spinner } from "../components/ui";
import RoiEditor from "../components/RoiEditor";
import FramingPanel from "../components/FramingPanel";
import LensPicker from "../components/LensPicker";

export default function StepVenue({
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
  // Not while a calibration / analysis job runs for this match: start when it's done.
  useStepTour("venue", !busy);
  const { settings, jobsVersion, jobs } = useStore();
  const [venues, setVenues] = useState<Venue[]>([]);
  const [venue, setVenue] = useState<Venue | null>(null);
  const [mode, setMode] = useState<"reuse" | "new">("new");
  const [name, setName] = useState(m.home ? `${m.home} ground` : "Home ground");
  // null = detect automatically during calibration.
  const [left, setLeft] = useState<LensChoice | null>(null);
  const [right, setRight] = useState<LensChoice | null>(null);
  const [editing, setEditing] = useState<"left" | "right" | null>(null);
  const [ids, setIds] = useState<CameraIds | null>(null);
  const [roi, setRoiState] = useState<FieldRoi>({ left: [], right: [] });
  const [roiDirty, setRoiDirty] = useState(0);
  const [edges, setEdges] = useState<[[number, number][], [number, number][]] | null>(null);
  const [framingKey, setFramingKey] = useState(0);
  /** Outline edited by the analyst (saved live once the venue is calibrated). */
  const editRoi = (fn: (r: FieldRoi) => FieldRoi) => {
    setRoiState(fn);
    setRoiDirty((d) => d + 1);
  };
  const setRoi = (r: FieldRoi) => setRoiState(r);
  const [cams, setCams] = useState<{ left: string; right: string } | null>(null);
  const [error, setError] = useState<{ m: string; d?: string } | null>(null);
  const [starting, setStarting] = useState(false);
  const [recal, setRecal] = useState(false);
  const [detecting, setDetecting] = useState(false);
  const w = m.prepared?.target.width ?? 1920;
  const h = m.prepared?.target.height ?? 1080;

  useEffect(() => {
    api.listVenues().then((vs) => {
      setVenues(vs);
      if (vs.length && !m.venue_id) setMode("reuse");
    });
  }, [jobsVersion, m.venue_id]);

  useEffect(() => {
    if (m.venue_id) api.getVenue(m.venue_id).then((v) => {
      setVenue(v);
      setName(v.name);
      if (v.lens_info?.[0]?.source === "manual" && v.left_lens) setLeft(v.left_lens);
      if (v.lens_info?.[1]?.source === "manual" && v.right_lens) setRight(v.right_lens);
      if (v.field_roi) setRoi(v.field_roi);
    }).catch(() => setVenue(null));
  }, [m.venue_id, jobsVersion]);

  useEffect(() => {
    api.cameraIds(m.id).then(setIds).catch(() => setIds(null));
  }, [m.id]);

  /** What we know about one camera's phone + lens right now ("low" = ask the analyst to pick). */
  const kindOf = (lens: string) => {
    const l = lens.toLowerCase();
    const mm = /(\d+(?:\.\d+)?)\s*mm/.exec(l);
    if (l.includes("ultra") || l.includes("0.5") || (mm && Number(mm[1]) <= 17)) return t.venue.kinds.ultra;
    return t.venue.kinds.main;
  };
  const lensText = (side: "left" | "right"): { text: string; low: boolean } => {
    const manual = side === "left" ? left : right;
    if (manual?.candidate) return { text: `${manual.candidate.camera.replace("Apple ", "")} · ${kindOf(manual.candidate.lens)} (${t.venue.chosen})`, low: false };
    // Automatic: the phone model from the file, else iPhone 13 1x.
    const meta = side === "left" ? ids?.left_lens : ids?.right_lens;
    const model = side === "left" ? ids?.left.model : ids?.right.model;
    if (meta?.candidate && model) return { text: t.venue.autoFile.replace("{lens}", `${model} · ${kindOf(meta.candidate.lens)}`), low: false };
    return { text: t.venue.auto.replace("{lens}", "iPhone 13 · 1x"), low: false };
  };

  useEffect(() => {
    const t0 = steadyPoint(m.suggestion, m.suggestion ? (m.suggestion.start + m.suggestion.end) / 2 : 30, 2);
    api.cameraFrames(m.id, t0, 1000).then(setCams).catch(() => {});
    // Pitch boundary for "snap to pitch lines" (in the background).
    api.pitchEdges(m.id).then(setEdges).catch(() => setEdges([[], []]));
  }, [m.id, m.suggestion]);

  // Calibrated venue: outline edits only re-fit the framing (no re-calibration).
  useEffect(() => {
    if (!roiDirty || !venue || venue.id !== m.venue_id) return;
    const ok = (p: [number, number][]) => p.length >= 3;
    if (!(ok(roi.left) && ok(roi.right)) && (roi.left.length || roi.right.length)) return;
    const h = setTimeout(async () => {
      try {
        const v = await api.saveVenueRoi(venue.id, ok(roi.left) && ok(roi.right) ? roi : null);
        setVenue(v);
        setFramingKey((k) => k + 1);
      } catch (e) {
        setError({ m: errText(e) });
      }
    }, 700);
    return () => clearTimeout(h);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [roiDirty]);

  const calibrating = jobs.some((j) => j.match_id === m.id && j.kind === "calibrate" && (j.status === "running" || j.status === "queued"));

  // A guessed lens from an older beta was set back to automatic: calibrate again once.
  const [resetStarted, setResetStarted] = useState(false);
  useEffect(() => {
    if (!venue || venue.id !== m.venue_id || !venue.lens_reset || venue.calibration || busy || resetStarted) return;
    setResetStarted(true);
    calibrate();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [venue, busy]);

  const lastVenue = useMemo(() => venues.find((v) => v.id === settings?.last_venue), [venues, settings]);

  const calibrate = async (lens?: { left: LensChoice | null; right: LensChoice | null }) => {
    setError(null);
    setStarting(true);
    try {
      await api.startCalibration({
        id: m.id,
        venue_name: name.trim() || "Venue",
        venue_id: venue?.id ?? null,
        left_lens: lens ? lens.left : left,
        right_lens: lens ? lens.right : right,
        field_roi: roi.left.length >= 3 && roi.right.length >= 3 ? roi : null,
      });
    } catch (e) {
      setError({ m: "Could not start calibration.", d: errText(e) });
    } finally {
      setStarting(false);
    }
  };

  return (
    <div className="space-y-4">
      <p className="max-w-3xl text-sm text-muted">{t.venue.intro}</p>

      {venues.length > 0 && (
        <div className="flex rounded-lg border border-line p-0.5 text-sm" style={{ width: "fit-content" }}>
          {(["reuse", "new"] as const).map((k) => (
            <button key={k} className={`rounded-md px-4 py-1.5 ${mode === k ? "bg-panel2 text-ink" : "text-muted"}`} onClick={() => {
              setMode(k);
              setError(null);
            }}>
              {k === "reuse" ? t.venue.reuse : t.venue.newVenue}
            </button>
          ))}
        </div>
      )}

        <Section title={t.venue.lensTitle} tour="venue-lenses">
          <p className="mb-3 text-xs text-muted">{t.venue.lensHelp}</p>
          {recal && <p className="mb-3 text-sm text-accent">{t.venue.recalibrating}</p>}
          {venue?.lens_reset && !venue.calibration && venue.id === m.venue_id && <p className="mb-3 text-sm text-accent">{t.venue.lensReset}</p>}
          <div className="space-y-2">
            {(["left", "right"] as const).map((side) => {
              const lt = lensText(side);
              const manual = side === "left" ? left : right;
              return (
                <div key={side} className={`rounded-lg border p-3 ${lt.low ? "border-2 border-warn bg-warn/10" : "border-line"}`}>
                  <div className="flex flex-wrap items-center gap-3 text-sm">
                    <span className="font-semibold">{side === "left" ? t.venue.phoneLeft : t.venue.phoneRight}:</span>
                    <span className={lt.low ? "font-medium text-warn" : ""}>{lt.text}</span>
                    <span className="ml-auto flex gap-2">
                      {manual && (
                        <button
                          className="btn btn-sm"
                          onClick={() => {
                            const next = side === "left" ? { left: null, right } : { left, right: null };
                            setLeft(next.left);
                            setRight(next.right);
                            if (calibrating || (venue && venue.id === m.venue_id)) {
                              setRecal(true);
                              calibrate(next);
                            }
                          }}
                        >
                          {t.venue.useAuto}
                        </button>
                      )}
                      <button className="btn btn-sm" onClick={() => setEditing(editing === side ? null : side)}>
                        {t.venue.change}
                      </button>
                    </span>
                  </div>
                  {editing === side && (
                    <div className="mt-3 max-w-xl">
                      <LensPicker
                        width={w}
                        height={h}
                        onPick={(c) => {
                          const next = side === "left" ? { left: c, right } : { left, right: c };
                          setLeft(next.left);
                          setRight(next.right);
                          setEditing(null);
                          // Calibrating now or already calibrated: (re)start with the picked lens.
                          // The backend cancels a running calibration for this match.
                          if (calibrating || (venue && venue.id === m.venue_id)) {
                            setRecal(true);
                            calibrate(next);
                          }
                        }}
                      />
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </Section>

      {mode === "reuse" && venues.length > 0 && (
        <Section title={t.venue.reuse}>
          <div className="grid grid-cols-3 gap-3">
            {[...venues].sort((a) => (a.id === lastVenue?.id ? -1 : 1)).map((v) => (
              <button
                key={v.id}
                className={`rounded-lg border p-3 text-left text-sm ${m.venue_id === v.id ? "border-accent bg-accent/10" : "border-line hover:border-muted"}`}
                onClick={async () => {
                  try {
                    onChange(await api.useVenue(m.id, v.id));
                  } catch (e) {
                    setError({ m: errText(e) });
                  }
                }}
              >
                <div className="font-medium">{v.name}</div>
                <div className="text-xs text-muted">
                  {v.left_lens?.candidate?.camera ?? t.venue.auto.replace("{lens}", "iPhone 13 · 1x")} · {v.video_size ? `${v.video_size[0]}x${v.video_size[1]}` : ""}
                </div>
                <div className="text-xs text-muted">Updated {v.updated.slice(0, 10)}</div>
              </button>
            ))}
          </div>
        </Section>
      )}

      {mode === "new" && (
        <>
          <div className="max-w-sm">
            <label className="label">{t.venue.name}</label>
            <input className="input" value={name} onChange={(e) => setName(e.target.value)} />
          </div>




          <Section
            title={t.venue.outline}
            right={
              <button
                data-tour="venue-find-pitch"
                className="btn btn-sm"
                disabled={detecting}
                onClick={async () => {
                  setDetecting(true);
                  try {
                    const r = await api.detectPitch(m.id);
                    editRoi(() => r);
                  } catch (e) {
                    setError({ m: t.venue.detectFailed, d: errText(e) });
                  } finally {
                    setDetecting(false);
                  }
                }}
              >
                {detecting && <Spinner />} {t.venue.detect}
              </button>
            }
          >
            <p className="mb-3 text-xs text-muted">{t.venue.outlineHelp}</p>
            {venue && venue.id === m.venue_id && <p className="mb-3 text-xs text-accent">{t.venue.outlineLive}</p>}
            {cams ? (
              <div className="grid grid-cols-2 gap-3">
                <RoiEditor
                  label={t.files.left}
                  image={cams.left}
                  points={roi.left}
                  snapPoints={edges ? edges[0] : null}
                  onChange={(p) => editRoi((r) => ({ ...r, left: p }))}
                />
                <RoiEditor
                  label={t.files.right}
                  image={cams.right}
                  points={roi.right}
                  snapPoints={edges ? edges[1] : null}
                  onChange={(p) => editRoi((r) => ({ ...r, right: p }))}
                />
              </div>
            ) : (
              <Spinner />
            )}
          </Section>

          <div className="flex justify-end">
            <button data-tour="venue-calibrate" className="btn btn-primary" disabled={busy || starting} onClick={() => calibrate()}>
              {(busy || starting) && <Spinner />} {t.venue.calibrate}
            </button>
          </div>
        </>
      )}

      {error && <ErrorBox message={error.m} details={error.d} onClose={() => setError(null)} />}

      {mode !== "new" && m.venue_id && venue && venue.id === m.venue_id && (
        // Outline editor for a calibrated venue (changes re-fit the framing live).
        <>
          <Section
            title={t.venue.outline}
            right={
              <button
                data-tour="venue-find-pitch"
                className="btn btn-sm"
                disabled={detecting}
                onClick={async () => {
                  setDetecting(true);
                  try {
                    const r = await api.detectPitch(m.id);
                    editRoi(() => r);
                  } catch (e) {
                    setError({ m: t.venue.detectFailed, d: errText(e) });
                  } finally {
                    setDetecting(false);
                  }
                }}
              >
                {detecting && <Spinner />} {t.venue.detect}
              </button>
            }
          >
            <p className="mb-3 text-xs text-muted">{t.venue.outlineHelp}</p>
            {venue && venue.id === m.venue_id && <p className="mb-3 text-xs text-accent">{t.venue.outlineLive}</p>}
            {cams ? (
              <div className="grid grid-cols-2 gap-3">
                <RoiEditor
                  label={t.files.left}
                  image={cams.left}
                  points={roi.left}
                  snapPoints={edges ? edges[0] : null}
                  onChange={(p) => editRoi((r) => ({ ...r, left: p }))}
                />
                <RoiEditor
                  label={t.files.right}
                  image={cams.right}
                  points={roi.right}
                  snapPoints={edges ? edges[1] : null}
                  onChange={(p) => editRoi((r) => ({ ...r, right: p }))}
                />
              </div>
            ) : (
              <Spinner />
            )}
          </Section>
        </>
      )}

      {m.venue_id && !busy && venue && venue.id === m.venue_id && !!venue.calibration && (
        <FramingPanel key={framingKey} matchId={m.id} venue={venue} onChange={setVenue} start={steadyPoint(m.suggestion, m.suggestion?.start ?? 0, 10)} />
      )}

      <div className="flex justify-end">
        <button className="btn btn-primary" disabled={!m.venue_id || busy} onClick={onNext}>
          {t.venue.next}
        </button>
      </div>
    </div>
  );
}
