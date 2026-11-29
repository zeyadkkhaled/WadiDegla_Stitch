import { t as tr } from "../strings";
import { useEffect, useRef, useState } from "react";
import { api, errText, fmtTime, type Pose } from "../api";
import { ErrorBox, Spinner } from "./ui";

/**
 * Stitched preview rendered by the engine as JPEG. Play mode asks for the
 * next frame 0.1 s later each time (about 10 frames per second).
 */
export default function StitchedPreview({
  id,
  start = 0,
  version = 0,
  outline = false,
  pose = null,
  aspect,
  hideViewToggle = false,
  updating = false,
}: {
  id: string;
  start?: number;
  version?: number;
  outline?: boolean;
  pose?: Pose | null;
  /** Picture shape for a hand-set pose (width / height). */
  aspect?: number;
  hideViewToggle?: boolean;
  /** A change is being saved: show "Updating preview..." until the new picture is in. */
  updating?: boolean;
}) {
  const [view, setView] = useState<"full" | "wide">("full");
  const [img, setImg] = useState<string | null>(null);
  const [t, setT] = useState(start);
  const [dur, setDur] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const playRef = useRef(false);
  // Only the newest request may update the picture (older ones can finish later).
  const seq = useRef(0);
  const [loading, setLoading] = useState(0);

  const load = async (time: number | null, step: number | null) => {
    const n = ++seq.current;
    setLoading((x) => x + 1);
    try {
      const f = await api.stitchedFrame({ id, t: time, step, view, width: view === "full" ? 1600 : 1200, outline, pose, aspect: pose ? aspect : undefined });
      if (n !== seq.current) return;
      setImg(f.image);
      setT(f.t);
      setDur(f.duration);
    } finally {
      setLoading((x) => x - 1);
    }
  };

  useEffect(() => {
    setError(null);
    load(t, null).catch((e) => setError(errText(e)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, view, version, outline, aspect, pose?.yaw, pose?.pitch, pose?.fov, pose?.cylindrical, pose?.frame?.window.join(","), pose?.frame?.projection, pose?.frame?.curve, pose?.frame?.panini]);

  useEffect(() => {
    playRef.current = playing;
    if (!playing) return;
    let alive = true;
    (async () => {
      while (alive && playRef.current) {
        const t0 = performance.now();
        try {
          await load(null, 0.1);
        } catch (e) {
          setError(errText(e));
          setPlaying(false);
          break;
        }
        const wait = 100 - (performance.now() - t0);
        if (wait > 0) await new Promise((r) => setTimeout(r, wait));
      }
    })();
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [playing]);

  // Keyboard: space = play / pause, left / right = one frame (when not typing).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return;
      const el = e.target as HTMLElement | null;
      if (el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.tagName === "SELECT" || el.isContentEditable)) return;
      if (e.key === " ") {
        e.preventDefault();
        setPlaying((p) => !p);
      } else if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
        e.preventDefault();
        setPlaying(false);
        const nt = Math.max(0, Math.min(dur || 0, t + (e.key === "ArrowRight" ? 1 : -1) / 30));
        load(nt, null).catch((er) => setError(errText(er)));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [t, dur, view, pose?.yaw, pose?.pitch, pose?.fov]);

  return (
    <div>
      <div className="mb-2 flex items-center gap-2">
        <div className={`flex rounded-lg border border-line p-0.5 text-xs ${hideViewToggle ? "hidden" : ""}`}>
          {(["full", "wide"] as const).map((v) => (
            <button
              key={v}
              className={`rounded-md px-3 py-1 ${view === v ? "bg-panel2 text-ink" : "text-muted"}`}
              onClick={() => setView(v)}
            >
              {v === "full" ? tr.player.full : tr.player.wide}
            </button>
          ))}
        </div>
        <button className="btn btn-sm" onClick={() => setPlaying((p) => !p)}>
          {playing ? `❚❚ ${tr.player.pause}` : `▶ ${tr.player.play}`}
        </button>
        <span className="ml-auto text-xs text-muted">{tr.player.keys}</span>
        <span className="text-xs tabular-nums text-muted">
          {fmtTime(t)} / {fmtTime(dur)}
        </span>
      </div>
      <div
        className="relative flex min-h-40 items-center justify-center overflow-hidden rounded-lg bg-black"
        data-tour-ready={img ? "true" : "false"}
        data-preview-busy={updating || (loading > 0 && !playing) ? "true" : undefined}
      >
        {img ? <img src={img} className="block w-full" /> : <Spinner />}
        {img && (updating || (loading > 0 && !playing)) && (
          <div className="absolute right-2 top-2 flex items-center gap-2 rounded-full bg-black/70 px-3 py-1 text-xs text-white">
            <Spinner />
            {tr.framing.updating}
          </div>
        )}
      </div>
      <input
        type="range"
        className="mt-2 w-full accent-[var(--accent)]"
        min={0}
        max={dur || 1}
        step={1}
        value={t}
        onChange={(e) => {
          setPlaying(false);
          const v = Number(e.target.value);
          setT(v);
          load(v, null).catch((er) => setError(errText(er)));
        }}
      />
      {error && <ErrorBox message={error} onClose={() => setError(null)} />}
    </div>
  );
}
