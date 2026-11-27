import { useStepTour } from "../store";
import { useEffect, useRef, useState } from "react";
import { api, errText, fmtTime, type MatchProject, type PreviewFrame, type Segment } from "../api";
import { t } from "../strings";
import { Confidence, ErrorBox, Section, Spinner } from "../components/ui";

type Marker = "start" | "cutA" | "cutB" | "end";

/** "1:02:03", "62:03", "45" -> seconds; null when unreadable. */
export function parseTime(s: string): number | null {
  const parts = s.trim().split(":").map((p) => p.trim());
  if (!parts.length || parts.some((p) => p === "" || isNaN(Number(p)))) return null;
  return parts.reduce((a, p) => a * 60 + Number(p), 0);
}

/** Typed time box: commits on Enter / leaving the field. */
function TimeInput({ value, onCommit, label }: { value: number; onCommit: (v: number) => void; label: string }) {
  const [text, setText] = useState(fmtTime(value));
  const [bad, setBad] = useState(false);
  useEffect(() => setText(fmtTime(value)), [value]);
  const commit = () => {
    const v = parseTime(text);
    if (v == null) {
      setBad(true);
      return;
    }
    setBad(false);
    onCommit(v);
  };
  return (
    <label className="flex items-center gap-1.5 text-xs text-muted">
      {label}
      <input
        className={`input w-24 py-1 text-sm ${bad ? "border-red-500" : ""}`}
        value={text}
        title={t.trim.timeHelp}
        onChange={(e) => setText(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => e.key === "Enter" && commit()}
      />
    </label>
  );
}

export default function StepTrim({ m, onChange, onNext }: { m: MatchProject; onChange: (m: MatchProject) => void; onNext: () => void }) {
  useStepTour("trim");
  const sug = m.suggestion;
  const [thumbs, setThumbs] = useState<PreviewFrame[]>([]);
  const [dur, setDur] = useState(0);
  const mainN = m.main_parts ?? m.segments.length;
  const initial = m.segments.length ? m.segments.slice(0, mainN) : sug ? [{ start: sug.start, end: sug.end }] : [];
  const [start, setStart] = useState(initial[0]?.start ?? 0);
  const [end, setEnd] = useState(initial[initial.length - 1]?.end ?? 0);
  const [cut, setCut] = useState<[number, number] | null>(initial.length > 1 ? [initial[0].end, initial[1].start] : null);
  // Clips after the main match part (highlights etc.).
  const [extra, setExtra] = useState<Segment[]>(m.segments.slice(mainN));
  const [drag, setDrag] = useState<Marker | null>(null);
  const [peek, setPeek] = useState<{ t: number; img: string } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const bar = useRef<HTMLDivElement>(null);

  useEffect(() => {
    api
      .timelineThumbnails(m.id, 16)
      .then((th) => {
        setThumbs(th);
        if (th.length) {
          setDur(th[0].duration);
          if (!initial.length) setEnd(th[0].duration);
        }
      })
      .catch((e) => setError(errText(e)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [m.id]);

  const pct = (x: number) => (dur ? `${(x / dur) * 100}%` : "0%");
  const timeAt = (clientX: number) => {
    const b = bar.current!.getBoundingClientRect();
    return Math.max(0, Math.min(dur, ((clientX - b.left) / b.width) * dur));
  };

  useEffect(() => {
    if (!drag) return;
    const move = (e: MouseEvent) => {
      const x = timeAt(e.clientX);
      if (drag === "start") setStart(Math.min(x, (cut?.[0] ?? end) - 5));
      if (drag === "end") setEnd(Math.max(x, (cut?.[1] ?? start) + 5));
      if (drag === "cutA" && cut) setCut([Math.max(start + 5, Math.min(x, cut[1] - 1)), cut[1]]);
      if (drag === "cutB" && cut) setCut([cut[0], Math.min(end - 5, Math.max(x, cut[0] + 1))]);
    };
    const up = (e: MouseEvent) => {
      setDrag(null);
      showPeek(timeAt(e.clientX));
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
    return () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [drag, cut, start, end, dur]);

  const showPeek = async (time: number) => {
    try {
      const f = await api.stitchedFrame({ id: m.id, t: time, view: "full", width: 1280 });
      setPeek({ t: f.t, img: f.image });
    } catch (e) {
      setError(errText(e));
    }
  };

  const main = (): Segment[] => (cut ? [{ start, end: cut[0] }, { start: cut[1], end }] : [{ start, end }]);
  const segments = (): Segment[] => [...main(), ...extra.filter((c) => c.end > c.start)];
  const clamp = (x: number) => Math.max(0, Math.min(dur || x, x));
  const total = segments().reduce((a, s) => a + (s.end - s.start), 0);

  const handle = (k: Marker, x: number, color: string, label: string) => (
    <div
      className="absolute top-0 z-10 h-full w-3 -translate-x-1/2 cursor-ew-resize"
      style={{ left: pct(x) }}
      onMouseDown={(e) => {
        e.preventDefault();
        setDrag(k);
      }}
      title={`${label} ${fmtTime(x)}`}
    >
      <div className="mx-auto h-full w-1 rounded" style={{ background: color }} />
      <div className="absolute -top-6 left-1/2 -translate-x-1/2 whitespace-nowrap rounded bg-panel2 px-1.5 text-[10px]">
        {label} {fmtTime(x)}
      </div>
    </div>
  );

  return (
    <div className="space-y-4">
      <p className="max-w-3xl text-sm text-muted">{t.trim.intro}</p>
      {sug && (
        <Section title={t.trim.suggested} right={<Confidence value={sug.confidence} />} tour="trim-suggested">
          <div className="text-sm">{sug.explanation}</div>
          <div className="mt-2 flex gap-2">
            <button
              className="btn btn-sm"
              onClick={() => {
                setStart(sug.start);
                setEnd(sug.end);
                setCut(sug.half_time);
              }}
            >
              Use suggestion
            </button>
          </div>
        </Section>
      )}
      <Section title="Timeline" right={<span className="text-xs text-muted">Output length {fmtTime(total)}</span>}>
        <div className="relative mt-6 select-none" ref={bar}>
          <div className="flex h-16 overflow-hidden rounded-lg bg-black">
            {thumbs.length ? (
              thumbs.map((th) => <img key={th.t} src={th.image} className="h-full min-w-0 flex-1 object-cover" draggable={false} />)
            ) : (
              <div className="flex w-full items-center justify-center">
                <Spinner />
              </div>
            )}
          </div>
          {/* dim excluded parts */}
          <div className="pointer-events-none absolute top-0 h-16 bg-black/70" style={{ left: 0, width: pct(start) }} />
          <div className="pointer-events-none absolute top-0 h-16 bg-black/70" style={{ left: pct(end), right: 0 }} />
          {cut && (
            <div className="pointer-events-none absolute top-0 h-16 bg-black/70" style={{ left: pct(cut[0]), width: pct(cut[1] - cut[0]) }} />
          )}
          {sug && (
            <>
              <div className="pointer-events-none absolute -bottom-2 h-1.5 w-0.5 bg-muted" style={{ left: pct(sug.start) }} />
              <div className="pointer-events-none absolute -bottom-2 h-1.5 w-0.5 bg-muted" style={{ left: pct(sug.end) }} />
            </>
          )}
          <div className="absolute inset-x-0 top-0 h-16" onDoubleClick={(e) => showPeek(timeAt(e.clientX))} />
          {handle("start", start, "var(--accent)", "Start")}
          {handle("end", end, "var(--accent)", "End")}
          {cut && handle("cutA", cut[0], "var(--warn)", "Half-time")}
          {cut && handle("cutB", cut[1], "var(--warn)", "2nd half")}
        </div>
        <div className="mt-4 flex flex-wrap items-center gap-2">
          {!cut ? (
            <button className="btn btn-sm" onClick={() => setCut([start + (end - start) * 0.48, start + (end - start) * 0.52])}>
              {t.trim.addCut}
            </button>
          ) : (
            <button className="btn btn-sm" onClick={() => setCut(null)}>
              {t.trim.removeCut}
            </button>
          )}
          <span className="text-xs text-muted">Drag the markers or type times. Double-click the strip to preview a moment.</span>
        </div>
        <div className="mt-3 flex flex-wrap items-center gap-4" data-tour="trim-times">
          <TimeInput label={t.trim.start} value={start} onCommit={(v) => setStart(Math.min(clamp(v), (cut?.[0] ?? end) - 5))} />
          {cut && (
            <>
              <TimeInput label={t.trim.halfTime} value={cut[0]} onCommit={(v) => setCut([Math.max(start + 5, Math.min(clamp(v), cut[1] - 1)), cut[1]])} />
              <TimeInput label={t.trim.secondHalf} value={cut[1]} onCommit={(v) => setCut([cut[0], Math.min(end - 5, Math.max(clamp(v), cut[0] + 1))])} />
            </>
          )}
          <TimeInput label={t.trim.end} value={end} onCommit={(v) => setEnd(Math.max(clamp(v), (cut?.[1] ?? start) + 5))} />
        </div>
        {peek && (
          <div className="mt-3">
            <div className="mb-1 text-xs text-muted">Preview at {fmtTime(peek.t)}</div>
            <img src={peek.img} className="w-full rounded-lg" />
          </div>
        )}
      </Section>
      <Section tour="trim-clips" title={t.trim.clips} right={<button className="btn btn-sm" onClick={() => setExtra([...extra, { start: end - 60 > 0 ? end - 60 : 0, end }])}>{t.trim.addClip}</button>}>
        <p className="text-xs text-muted">{t.trim.clipsHelp}</p>
        {extra.map((c, i) => (
          <div key={i} className="mt-2 flex flex-wrap items-center gap-4">
            <span className="w-14 text-sm">{t.trim.clip} {i + 1}</span>
            <TimeInput label={t.trim.start} value={c.start} onCommit={(v) => setExtra(extra.map((x, j) => (j === i ? { ...x, start: clamp(v) } : x)))} />
            <TimeInput label={t.trim.end} value={c.end} onCommit={(v) => setExtra(extra.map((x, j) => (j === i ? { ...x, end: clamp(v) } : x)))} />
            <span className={`text-xs ${c.end > c.start ? "text-muted" : "text-red-400"}`}>{c.end > c.start ? fmtTime(c.end - c.start) : t.trim.endBeforeStart}</span>
            <button className="btn btn-sm" onClick={() => showPeek(c.start)}>{t.trim.peek}</button>
            <button className="btn btn-sm" onClick={() => setExtra(extra.filter((_, j) => j !== i))}>{t.trim.remove}</button>
          </div>
        ))}
      </Section>
      {error && <ErrorBox message={error} onClose={() => setError(null)} />}
      <div className="flex justify-end">
        <button
          className="btn btn-primary"
          disabled={saving || end <= start}
          onClick={async () => {
            setSaving(true);
            try {
              onChange(await api.setSegments(m.id, segments(), main().length));
              onNext();
            } catch (e) {
              setError(errText(e));
            } finally {
              setSaving(false);
            }
          }}
        >
          {t.trim.next}
        </button>
      </div>
    </div>
  );
}
