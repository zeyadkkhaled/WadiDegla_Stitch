import { useEffect, useRef, useState } from "react";
import { api, errText, fmtTime } from "../api";
import { t } from "../strings";
import { Section, Spinner } from "./ui";

const WAVE_SECS = 10;

/** One phone: frame, scrubber, frame-step buttons, keys and a small sound waveform. */
function SidePlayer({ id, side, fps, time, setTime, onError }: {
  id: string;
  side: "left" | "right";
  fps: number;
  time: number;
  setTime: (t: number) => void;
  onError: (e: string) => void;
}) {
  const [img, setImg] = useState<string | null>(null);
  const [dur, setDur] = useState(0);
  const [loading, setLoading] = useState(false);
  const [peaks, setPeaks] = useState<{ start: number; v: number[] } | null>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const clamp = (x: number) => Math.max(0, dur ? Math.min(dur - 1 / fps, x) : x);

  useEffect(() => {
    let stale = false;
    setLoading(true);
    const h = setTimeout(() => {
      api.sideFrame(id, side, time, 640)
        .then((f) => { if (!stale) { setImg(f.image); setDur(f.duration); } })
        .catch((e) => !stale && onError(errText(e)))
        .finally(() => !stale && setLoading(false));
    }, 60);
    return () => { stale = true; clearTimeout(h); };
  }, [id, side, time]);

  // Waveform window: reload when the time leaves the middle part of the current window.
  useEffect(() => {
    if (peaks && time > peaks.start + WAVE_SECS * 0.25 && time < peaks.start + WAVE_SECS * 0.75) return;
    const start = time - WAVE_SECS / 2;
    let stale = false;
    const h = setTimeout(() => {
      api.audioPeaks(id, side, start, WAVE_SECS, 400).then((v) => !stale && setPeaks({ start, v })).catch(() => {});
    }, 150);
    return () => { stale = true; clearTimeout(h); };
  }, [id, side, time]);

  useEffect(() => {
    const c = canvas.current;
    if (!c || !peaks) return;
    const g = c.getContext("2d")!;
    const { width: w, height: h } = c;
    g.clearRect(0, 0, w, h);
    g.fillStyle = "rgba(140,140,150,0.85)";
    peaks.v.forEach((p, i) => {
      const bh = Math.max(1, p * h);
      g.fillRect((i / peaks.v.length) * w, (h - bh) / 2, Math.ceil(w / peaks.v.length), bh);
    });
    const x = ((time - peaks.start) / WAVE_SECS) * w;
    g.fillStyle = "#f59e0b";
    g.fillRect(x - 1, 0, 2, h);
  }, [peaks, time]);

  const step = (d: number) => setTime(clamp(time + d));
  return (
    <div
      tabIndex={0}
      className="rounded-xl border border-line p-2 outline-none focus:border-accent"
      onKeyDown={(e) => {
        if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
          e.preventDefault();
          const d = (e.shiftKey ? 1 : 1 / fps) * (e.key === "ArrowLeft" ? -1 : 1);
          step(d);
        }
      }}
    >
      <div className="mb-1 flex items-center justify-between text-sm font-medium">
        {side === "left" ? t.sync.left : t.sync.right}
        <span className="text-xs tabular-nums text-muted">{loading && <Spinner />} {fmtTime(time)} · {Math.round(time * fps)}</span>
      </div>
      {img ? <img src={img} className="w-full rounded-lg" /> : <div className="flex h-40 items-center justify-center"><Spinner /></div>}
      <input type="range" className="mt-2 w-full accent-[var(--accent)]" min={0} max={dur || 100} step={1 / fps} value={time} onChange={(e) => setTime(Number(e.target.value))} />
      <div className="mt-1 flex flex-wrap gap-1">
        {[-1, -1 / fps, 1 / fps, 1].map((d) => (
          <button key={d} className="btn btn-sm" onClick={() => step(d)}>
            {Math.abs(d) < 0.5 ? (d < 0 ? "◀ 1 frame" : "1 frame ▶") : d < 0 ? "◀ 1 s" : "1 s ▶"}
          </button>
        ))}
      </div>
      <div className="mt-2 text-[10px] uppercase tracking-wider text-muted">{t.sync.sound}</div>
      <canvas
        ref={canvas}
        width={600}
        height={48}
        className="h-12 w-full cursor-pointer rounded bg-panel2"
        onClick={(e) => {
          if (!peaks) return;
          const r = e.currentTarget.getBoundingClientRect();
          setTime(clamp(peaks.start + ((e.clientX - r.left) / r.width) * WAVE_SECS));
        }}
      />
    </div>
  );
}

/** Manual sync: pause both phones on the same moment, then set the offset from the two times. */
export default function ManualSync({ id, fps, leftStart, rightStart, warn, onSet, onClose }: {
  id: string;
  fps: number;
  leftStart: number;
  rightStart: number;
  warn: string | null;
  onSet: (offsetFrames: number, leftTime: number) => Promise<void>;
  onClose: () => void;
}) {
  const [tl, setTl] = useState(leftStart);
  const [tr, setTr] = useState(rightStart);
  const [error, setError] = useState<string | null>(null);
  return (
    <Section title={t.sync.byHand} right={<button className="btn btn-sm" onClick={onClose}>{t.sync.byHandClose}</button>}>
      {warn && <div className="mb-3 rounded-lg border border-danger/50 bg-danger/10 p-3 text-sm font-medium">{warn}</div>}
      <p className="mb-1 text-sm text-muted">{t.sync.byHandIntro}</p>
      <p className="mb-3 text-xs text-muted">{t.sync.keys}</p>
      <div className="grid grid-cols-2 gap-3">
        <SidePlayer id={id} side="left" fps={fps} time={tl} setTime={setTl} onError={setError} />
        <SidePlayer id={id} side="right" fps={fps} time={tr} setTime={setTr} onError={setError} />
      </div>
      {error && <div className="mt-2 text-sm text-danger">{error}</div>}
      <div className="mt-3 flex justify-end">
        <button className="btn btn-primary" onClick={() => onSet(Math.round((tr - tl) * fps), tl).catch((e) => setError(errText(e)))}>
          {t.sync.sameMoment}
        </button>
      </div>
    </Section>
  );
}
