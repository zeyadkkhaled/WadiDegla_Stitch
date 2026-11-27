import { useEffect, useMemo, useState } from "react";
import { api, errText, type FieldRoi, type LensCandidate, type LensChoice, type MatchProject, type Venue } from "../api";
import { t } from "../strings";
import { useStore } from "../store";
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
  const { settings, jobsVersion } = useStore();
  const [venues, setVenues] = useState<Venue[]>([]);
  const [venue, setVenue] = useState<Venue | null>(null);
  const [mode, setMode] = useState<"reuse" | "new">("new");
  const [name, setName] = useState(m.home ? `${m.home} ground` : "Home ground");
  const [same, setSame] = useState(true);
  const [left, setLeft] = useState<LensChoice | null>(null);
  const [right, setRight] = useState<LensChoice | null>(null);
  const [roi, setRoi] = useState<FieldRoi>({ left: [], right: [] });
  const [cams, setCams] = useState<{ left: string; right: string } | null>(null);
  const [error, setError] = useState<{ m: string; d?: string } | null>(null);
  const [starting, setStarting] = useState(false);
  const [detecting, setDetecting] = useState(false);
  const w = m.prepared?.target.width ?? 1920;
  const h = m.prepared?.target.height ?? 1080;
  const model = m.prepared?.left.info.model ?? null;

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
      if (v.left_lens) setLeft(v.left_lens);
      if (v.right_lens) setRight(v.right_lens);
      if (v.field_roi) setRoi(v.field_roi);
    }).catch(() => setVenue(null));
  }, [m.venue_id, jobsVersion]);

  useEffect(() => {
    if (left) return;
    api.lensDefault(model, w, h).then((c) => {
      if (c) {
        setLeft(c);
        setRight(c);
      }
    });
  }, [model, w, h, left]);

  useEffect(() => {
    const t0 = m.suggestion ? (m.suggestion.start + m.suggestion.end) / 2 : 30;
    api.cameraFrames(m.id, t0, 1000).then(setCams).catch(() => {});
  }, [m.id, m.suggestion]);

  const lastVenue = useMemo(() => venues.find((v) => v.id === settings?.last_venue), [venues, settings]);

  const calibrate = async () => {
    if (!left || !(same ? left : right)) return;
    setError(null);
    setStarting(true);
    try {
      await api.startCalibration({
        id: m.id,
        venue_name: name.trim() || "Venue",
        venue_id: venue?.id ?? null,
        left_lens: left,
        right_lens: same ? left : right!,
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
          <Section title="Lens">
            <div className="grid grid-cols-3 gap-4">
              <div>
                <label className="label">{t.venue.name}</label>
                <input className="input" value={name} onChange={(e) => setName(e.target.value)} />
              </div>
              <LensPicker label={same ? "Lens (both cameras)" : t.venue.lensLeft} value={left} onChange={setLeft} width={w} height={h} />
              {!same && <LensPicker label={t.venue.lensRight} value={right} onChange={setRight} width={w} height={h} />}
            </div>
            <label className="mt-3 flex items-center gap-2 text-sm text-muted">
              <input type="checkbox" checked={same} onChange={(e) => setSame(e.target.checked)} /> {t.venue.sameLens}
            </label>
          </Section>

          <Section
            title={t.venue.outline}
            right={
              <button
                className="btn btn-sm"
                disabled={detecting}
                onClick={async () => {
                  setDetecting(true);
                  try {
                    setRoi(await api.detectPitch(m.id));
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
            {cams ? (
              <div className="grid grid-cols-2 gap-3">
                <RoiEditor label="Left camera" image={cams.left} points={roi.left} onChange={(p) => setRoi((r) => ({ ...r, left: p }))} />
                <RoiEditor label="Right camera" image={cams.right} points={roi.right} onChange={(p) => setRoi((r) => ({ ...r, right: p }))} />
              </div>
            ) : (
              <Spinner />
            )}
          </Section>

          <div className="flex justify-end">
            <button className="btn btn-primary" disabled={busy || starting || !left} onClick={calibrate}>
              {(busy || starting) && <Spinner />} {t.venue.calibrate}
            </button>
          </div>
        </>
      )}

      {error && <ErrorBox message={error.m} details={error.d} onClose={() => setError(null)} />}

      {m.venue_id && !busy && venue && venue.id === m.venue_id && (
        <FramingPanel matchId={m.id} venue={venue} onChange={setVenue} start={m.suggestion?.start ?? 0} />
      )}

      <div className="flex justify-end">
        <button className="btn btn-primary" disabled={!m.venue_id || busy} onClick={onNext}>
          {t.venue.next}
        </button>
      </div>
    </div>
  );
}
