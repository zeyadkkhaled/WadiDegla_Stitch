import { useEffect, useMemo, useState } from "react";
import { api, errText, type CameraIds, type FieldRoi, type LensCandidate, type LensChoice, type MatchProject, type Venue } from "../api";
import { t } from "../strings";
import { useStore, useStepTour } from "../store";
import { ErrorBox, Section, Spinner } from "../components/ui";
import RoiEditor from "../components/RoiEditor";
import FramingPanel from "../components/FramingPanel";

function LensPicker({
  label,
  value,
  onChange,
  width,
  height,
}: {
  label: string;
  value: LensChoice | null;
  onChange: (c: LensChoice) => void;
  width: number;
  height: number;
}) {
  const [q, setQ] = useState("");
  const [results, setResults] = useState<LensCandidate[]>([]);
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const h = setTimeout(() => api.lensSearch(q, width, height).then(setResults), 150);
    return () => clearTimeout(h);
  }, [q, width, height]);
  const c = value?.candidate;
  return (
    <div className="relative">
      <label className="label">{label}</label>
      <button className="input text-left" onClick={() => setOpen((o) => !o)}>
        {c ? `${c.camera} - ${c.lens || "default"} (${c.width}x${c.height})` : "Choose..."}
      </button>
      {open && (
        <div className="absolute z-20 mt-1 w-full rounded-lg border border-line bg-panel p-2 shadow-xl">
          <input autoFocus className="input mb-2" placeholder={t.venue.search} value={q} onChange={(e) => setQ(e.target.value)} />
          <div className="max-h-64 overflow-auto">
            {results.map((r) => (
              <button
                key={`${r.camera}|${r.lens}|${r.width}x${r.height}`}
                className="block w-full rounded px-2 py-1.5 text-left text-sm hover:bg-panel2"
                onClick={async () => {
                  onChange(await api.lensChoose(r, width, height));
                  setOpen(false);
                }}
              >
                {r.camera} <span className="text-muted">- {r.lens || "default"} ({r.width}x{r.height})</span>
              </button>
            ))}
            {!results.length && <div className="p-2 text-sm text-muted">No profiles found.</div>}
          </div>
        </div>
      )}
    </div>
  );
}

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
  const { settings, jobsVersion } = useStore();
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

  /** What we know about one camera's lens right now. */
  const lensText = (side: "left" | "right"): { text: string; low: boolean } => {
    const manual = side === "left" ? left : right;
    const i = side === "left" ? 0 : 1;
    if (manual?.candidate) return { text: `${manual.candidate.camera.replace("Apple ", "")} - ${manual.candidate.lens || "default"} (chosen by hand)`, low: false };
    const info = venue?.lens_info?.[i];
    if (info && info.source !== "manual") return { text: info.summary, low: info.source === "fallback" || (info.source === "auto" && info.confidence < 0.6) };
    const meta = side === "left" ? ids?.left_lens : ids?.right_lens;
    const model = side === "left" ? ids?.left.model : ids?.right.model;
    if (meta?.candidate && model) return { text: t.venue.fromMeta.replace("{lens}", `${model}, 1x`), low: false };
    return { text: `${t.venue.willDetect}${ids ? ` (${t.venue.noMeta})` : ""}`, low: false };
  };

  useEffect(() => {
    const t0 = m.suggestion ? (m.suggestion.start + m.suggestion.end) / 2 : 30;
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

  const lastVenue = useMemo(() => venues.find((v) => v.id === settings?.last_venue), [venues, settings]);

  const calibrate = async () => {
    setError(null);
    setStarting(true);
    try {
      await api.startCalibration({
        id: m.id,
        venue_name: name.trim() || "Venue",
        venue_id: venue?.id ?? null,
        left_lens: left,
        right_lens: right,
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
                  {v.left_lens?.candidate?.camera ?? "custom lens"} · {v.video_size ? `${v.video_size[0]}x${v.video_size[1]}` : ""}
                </div>
                <div className="text-xs text-muted">Updated {v.updated.slice(0, 10)}</div>
              </button>
            ))}
          </div>
        </Section>
      )}

      {mode === "new" && (
        <>
          <Section title={t.venue.lensTitle} tour="venue-lenses">
            <div className="mb-3 max-w-sm">
              <label className="label">{t.venue.name}</label>
              <input className="input" value={name} onChange={(e) => setName(e.target.value)} />
            </div>
            <p className="mb-3 text-xs text-muted">{t.venue.lensHelp}</p>
            <div className="space-y-2">
              {(["left", "right"] as const).map((side) => {
                const lt = lensText(side);
                const manual = side === "left" ? left : right;
                return (
                  <div key={side} className="rounded-lg border border-line p-3">
                    <div className="flex flex-wrap items-center gap-3 text-sm">
                      <span className="w-12 font-semibold">{side === "left" ? t.venue.left : t.venue.right}</span>
                      <span className={lt.low ? "text-warn" : ""}>{lt.text}</span>
                      <span className="ml-auto flex gap-2">
                        {manual && (
                          <button className="btn btn-sm" onClick={() => (side === "left" ? setLeft(null) : setRight(null))}>
                            {t.venue.useAuto}
                          </button>
                        )}
                        <button className="btn btn-sm" onClick={() => setEditing(editing === side ? null : side)}>
                          {t.venue.change}
                        </button>
                      </span>
                    </div>
                    {lt.low && <div className="mt-1 text-xs text-warn">{t.venue.lowConfidence}</div>}
                    {editing === side && (
                      <div className="mt-3 max-w-xl">
                        <LensPicker
                          label={side === "left" ? t.venue.lensLeft : t.venue.lensRight}
                          value={manual}
                          onChange={(c) => {
                            if (side === "left") setLeft(c);
                            else setRight(c);
                            setEditing(null);
                          }}
                          width={w}
                          height={h}
                        />
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          </Section>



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
            <button data-tour="venue-calibrate" className="btn btn-primary" disabled={busy || starting} onClick={calibrate}>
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

      {m.venue_id && !busy && venue && venue.id === m.venue_id && (
        <FramingPanel key={framingKey} matchId={m.id} venue={venue} onChange={setVenue} start={m.suggestion?.start ?? 0} />
      )}

      <div className="flex justify-end">
        <button className="btn btn-primary" disabled={!m.venue_id || busy} onClick={onNext}>
          {t.venue.next}
        </button>
      </div>
    </div>
  );
}
