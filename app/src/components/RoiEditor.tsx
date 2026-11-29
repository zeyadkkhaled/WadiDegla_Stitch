import { useCallback, useEffect, useRef, useState } from "react";
import { t } from "../strings";

type Pt = [number, number];

/**
 * Field-outline editor on one camera picture (normalised 0..1 coordinates).
 *
 * - click empty area: add a point (inserted into the nearest edge once the shape has 3 points)
 * - drag a point; "+" handles on each edge midpoint insert a point
 * - Delete / Backspace or right-click > Delete removes the selected point (never below 3)
 * - Alt + drag inside (or the Move tool) moves the whole shape
 * - Ctrl+Z / Ctrl+Y (Ctrl+Shift+Z) undo / redo every kind of edit
 * - wheel zooms around the cursor, drag empty area (when zoomed) or middle-drag pans
 * - arrow keys nudge the selected point 1 px (Shift: 10 px)
 * - optional snap to the detected pitch boundary
 * - a loupe shows the area under a point while dragging it
 */
export default function RoiEditor({
  image,
  points,
  onChange,
  label,
  snapPoints,
}: {
  image: string;
  points: Pt[];
  onChange: (p: Pt[]) => void;
  label: string;
  /** Candidate positions (normalised) for snapping; undefined = no snap available. */
  snapPoints?: Pt[] | null;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [nat, setNat] = useState<[number, number]>([1920, 1080]);
  const [loaded, setLoaded] = useState(false);
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState<[number, number]>([0, 0]); // px, in container space
  const [sel, setSel] = useState<number | null>(null);
  const [hover, setHover] = useState<number | null>(null);
  const [moveTool, setMoveTool] = useState(false);
  const [snap, setSnap] = useState(false);
  const [menu, setMenu] = useState<{ i: number; x: number; y: number } | null>(null);
  const [loupe, setLoupe] = useState<Pt | null>(null);
  const past = useRef<Pt[][]>([]);
  const future = useRef<Pt[][]>([]);
  const latest = useRef(points);
  useEffect(() => {
    latest.current = points;
  }, [points]);
  const drag = useRef<
    | { kind: "point"; i: number; moved: boolean }
    | { kind: "shape"; start: Pt; orig: Pt[] }
    | { kind: "pan"; sx: number; sy: number; orig: [number, number]; moved: boolean }
    | null
  >(null);

  /** Commit an edit (recorded for undo). */
  const commit = useCallback(
    (next: Pt[], record = true) => {
      if (record) {
        past.current.push(latest.current);
        if (past.current.length > 200) past.current.shift();
        future.current = [];
      }
      latest.current = next;
      onChange(next);
    },
    [onChange],
  );
  const undo = () => {
    const prev = past.current.pop();
    if (!prev) return;
    future.current.push(latest.current);
    commit(prev, false);
    setSel(null);
  };
  const redo = () => {
    const nx = future.current.pop();
    if (!nx) return;
    past.current.push(latest.current);
    commit(nx, false);
  };

  // Container px -> normalised image coordinates (accounts for zoom / pan).
  const toNorm = (clientX: number, clientY: number): Pt => {
    const b = box.current!.getBoundingClientRect();
    const x = (clientX - b.left - pan[0]) / (b.width * zoom);
    const y = (clientY - b.top - pan[1]) / (b.height * zoom);
    return [Math.min(1, Math.max(0, x)), Math.min(1, Math.max(0, y))];
  };
  const pxPerNorm = () => {
    const b = box.current?.getBoundingClientRect();
    return b ? [b.width * zoom, b.height * zoom] : [1, 1];
  };
  const snapTo = (p: Pt): Pt => {
    if (!snap || !snapPoints?.length) return p;
    const [sw, sh] = pxPerNorm();
    let best: Pt = p;
    let bd = 14 * 14; // px
    for (const s of snapPoints) {
      const d = ((s[0] - p[0]) * sw) ** 2 + ((s[1] - p[1]) * sh) ** 2;
      if (d < bd) {
        bd = d;
        best = s;
      }
    }
    return best;
  };

  /** Index to insert a new point: after the vertex starting the nearest edge. */
  const nearestEdge = (p: Pt, pts: Pt[]) => {
    let best = pts.length - 1;
    let bd = Infinity;
    for (let i = 0; i < pts.length; i++) {
      const a = pts[i];
      const b = pts[(i + 1) % pts.length];
      const dx = b[0] - a[0];
      const dy = b[1] - a[1];
      const l2 = dx * dx + dy * dy || 1e-12;
      const u = Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2));
      const d = (a[0] + u * dx - p[0]) ** 2 + (a[1] + u * dy - p[1]) ** 2;
      if (d < bd) {
        bd = d;
        best = i;
      }
    }
    return best + 1;
  };

  const inside = (p: Pt, pts: Pt[]) => {
    let c = false;
    for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) {
      const [xi, yi] = pts[i];
      const [xj, yj] = pts[j];
      if (yi > p[1] !== yj > p[1] && p[0] < ((xj - xi) * (p[1] - yi)) / (yj - yi) + xi) c = !c;
    }
    return c;
  };

  // ---- pointer handling
  const onDown = (e: React.MouseEvent) => {
    box.current?.focus();
    setMenu(null);
    if (e.button === 1 || (e.button === 0 && e.shiftKey && zoom > 1)) {
      e.preventDefault();
      drag.current = { kind: "pan", sx: e.clientX, sy: e.clientY, orig: pan, moved: true };
      return;
    }
    if (e.button !== 0) return;
    const p = toNorm(e.clientX, e.clientY);
    const pts = latest.current;
    if ((e.altKey || moveTool) && pts.length >= 3 && inside(p, pts)) {
      past.current.push(pts);
      future.current = [];
      drag.current = { kind: "shape", start: p, orig: pts };
      return;
    }
    // Empty area: pan when zoomed (decided on move), else add on mouse up.
    drag.current = { kind: "pan", sx: e.clientX, sy: e.clientY, orig: pan, moved: false };
  };
  const startPoint = (i: number, e: React.MouseEvent) => {
    e.stopPropagation();
    if (e.button !== 0) return;
    box.current?.focus();
    setSel(i);
    setMenu(null);
    past.current.push(latest.current);
    future.current = [];
    drag.current = { kind: "point", i, moved: false };
  };
  const insertAt = (i: number, e: React.MouseEvent) => {
    e.stopPropagation();
    const pts = latest.current;
    const a = pts[i];
    const b = pts[(i + 1) % pts.length];
    const mid: Pt = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
    const next = [...pts.slice(0, i + 1), mid, ...pts.slice(i + 1)];
    commit(next);
    setSel(i + 1);
    // The insertion is already recorded; the drag that follows is part of it.
    drag.current = { kind: "point", i: i + 1, moved: true };
  };

  useEffect(() => {
    const move = (e: MouseEvent) => {
      const d = drag.current;
      if (!d) return;
      if (d.kind === "point") {
        d.moved = true;
        const p = snapTo(toNorm(e.clientX, e.clientY));
        const next = latest.current.slice();
        next[d.i] = p;
        latest.current = next;
        onChange(next);
        setLoupe(p);
      } else if (d.kind === "shape") {
        const p = toNorm(e.clientX, e.clientY);
        const dx = p[0] - d.start[0];
        const dy = p[1] - d.start[1];
        const next = d.orig.map(([x, y]) => [Math.min(1, Math.max(0, x + dx)), Math.min(1, Math.max(0, y + dy))] as Pt);
        latest.current = next;
        onChange(next);
      } else if (d.kind === "pan") {
        const dx = e.clientX - d.sx;
        const dy = e.clientY - d.sy;
        if (!d.moved && Math.hypot(dx, dy) < 4) return;
        if (zoom <= 1 && !d.moved) return; // nothing to pan at 1x
        d.moved = true;
        setPan(clampPan([d.orig[0] + dx, d.orig[1] + dy], zoom));
      }
    };
    const up = (e: MouseEvent) => {
      const d = drag.current;
      drag.current = null;
      setLoupe(null);
      if (!d) return;
      if (d.kind === "point" && !d.moved) past.current.pop(); // a plain click selects only
      if (d.kind === "pan" && !d.moved && box.current) {
        const b = box.current.getBoundingClientRect();
        if (e.clientX < b.left || e.clientX > b.right || e.clientY < b.top || e.clientY > b.bottom) return;
        const p = snapTo(toNorm(e.clientX, e.clientY));
        const pts = latest.current;
        const at = pts.length >= 3 ? nearestEdge(p, pts) : pts.length;
        commit([...pts.slice(0, at), p, ...pts.slice(at)]);
        setSel(at);
      }
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
    return () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [zoom, pan, snap, snapPoints, onChange]);

  const clampPan = (p: [number, number], z: number): [number, number] => {
    const b = box.current?.getBoundingClientRect();
    if (!b) return p;
    return [Math.min(0, Math.max(b.width * (1 - z), p[0])), Math.min(0, Math.max(b.height * (1 - z), p[1]))];
  };

  // Wheel zoom around the cursor (non-passive so the page doesn't scroll).
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      const b = el.getBoundingClientRect();
      const cx = e.clientX - b.left;
      const cy = e.clientY - b.top;
      setZoom((z) => {
        const nz = Math.min(8, Math.max(1, z * (e.deltaY < 0 ? 1.25 : 0.8)));
        setPan((p) => clampPan([cx - ((cx - p[0]) * nz) / z, cy - ((cy - p[1]) * nz) / z], nz));
        return nz;
      });
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, []);

  const del = (i: number | null) => {
    const pts = latest.current;
    if (i == null || i >= pts.length || pts.length === 3) return;
    commit(pts.filter((_, k) => k !== i));
    setSel(null);
    setMenu(null);
  };

  const onKey = (e: React.KeyboardEvent) => {
    const mod = e.ctrlKey || e.metaKey;
    if (mod && e.key.toLowerCase() === "z" && !e.shiftKey) {
      e.preventDefault();
      undo();
    } else if (mod && (e.key.toLowerCase() === "y" || (e.key.toLowerCase() === "z" && e.shiftKey))) {
      e.preventDefault();
      redo();
    } else if ((e.key === "Delete" || e.key === "Backspace") && sel != null) {
      e.preventDefault();
      del(sel);
    } else if (e.key.startsWith("Arrow") && sel != null && sel < latest.current.length) {
      e.preventDefault();
      const step = e.shiftKey ? 10 : 1;
      const dx = e.key === "ArrowLeft" ? -step : e.key === "ArrowRight" ? step : 0;
      const dy = e.key === "ArrowUp" ? -step : e.key === "ArrowDown" ? step : 0;
      const next = latest.current.slice();
      const [x, y] = next[sel];
      next[sel] = [Math.min(1, Math.max(0, x + dx / nat[0])), Math.min(1, Math.max(0, y + dy / nat[1]))];
      commit(next);
    } else if (e.key === "Escape") {
      setSel(null);
      setMenu(null);
    }
  };

  const pts = points;
  const poly = pts.map(([x, y]) => `${x * 100},${y * 100}`).join(" ");
  // Marker sizes in viewBox units that stay constant on screen.
  const [bw, bh] = box.current ? [box.current.clientWidth, box.current.clientHeight] : [800, 450];
  const rx = (px: number) => (px / (bw * zoom)) * 100;
  const ry = (px: number) => (px / (bh * zoom)) * 100;

  return (
    <div data-tour-ready={loaded ? "true" : "false"}>
      <div className="mb-1 flex flex-wrap items-center gap-1 text-xs text-muted" data-tour="venue-outline-tools" data-tour-ready={loaded ? "true" : "false"}>
        <span className="mr-auto font-medium text-ink">{label}</span>
        <button className="btn btn-xs" title={t.roi.undoTip} disabled={!past.current.length} onClick={undo}>
          {t.roi.undo}
        </button>
        <button className="btn btn-xs" title={t.roi.redoTip} disabled={!future.current.length} onClick={redo}>
          {t.roi.redo}
        </button>
        <button className={`btn btn-xs ${moveTool ? "btn-active" : ""}`} title={t.roi.moveTip} onClick={() => setMoveTool((m) => !m)}>
          {t.roi.move}
        </button>
        {snapPoints !== undefined && (
          <label className="flex items-center gap-1 px-1" title={t.roi.snapTip}>
            <input type="checkbox" checked={snap} disabled={!snapPoints?.length} onChange={(e) => setSnap(e.target.checked)} />
            {t.roi.snap}
          </label>
        )}
        <button className="btn btn-xs" disabled={zoom === 1} onClick={() => (setZoom(1), setPan([0, 0]))} title={t.roi.fitTip}>
          {Math.round(zoom * 100)}%
        </button>
        <button className="btn btn-xs" disabled={!pts.length} onClick={() => (commit([]), setSel(null))}>
          {t.venue.clear}
        </button>
      </div>
      <div
        ref={box}
        tabIndex={0}
        onKeyDown={onKey}
        onMouseDown={onDown}
        onContextMenu={(e) => e.preventDefault()}
        className={`relative overflow-hidden rounded-lg outline-none ring-accent/60 focus:ring-2 ${moveTool ? "cursor-move" : "cursor-crosshair"}`}
      >
        <div style={{ transform: `translate(${pan[0]}px, ${pan[1]}px) scale(${zoom})`, transformOrigin: "0 0" }}>
          <img
            src={image}
            className="block w-full select-none"
            draggable={false}
            onLoad={(e) => {
              setNat([e.currentTarget.naturalWidth, e.currentTarget.naturalHeight]);
              setLoaded(true);
            }}
          />
          <svg className="absolute inset-0 h-full w-full" viewBox="0 0 100 100" preserveAspectRatio="none">
            {pts.length >= 3 && (
              <polygon points={poly} fill="color-mix(in srgb, var(--accent) 16%, transparent)" stroke="var(--accent)" strokeWidth={rx(2)} pointerEvents="none" />
            )}
            {pts.length > 0 && pts.length < 3 && <polyline points={poly} fill="none" stroke="var(--accent)" strokeWidth={rx(2)} pointerEvents="none" />}
            {snap &&
              snapPoints?.map(([x, y], i) =>
                i % 3 === 0 ? <circle key={`s${i}`} cx={x * 100} cy={y * 100} r={rx(1)} fill="#38bdf8" opacity={0.6} pointerEvents="none" /> : null,
              )}
            {pts.length >= 3 &&
              pts.map((a, i) => {
                const b = pts[(i + 1) % pts.length];
                const mx = ((a[0] + b[0]) / 2) * 100;
                const my = ((a[1] + b[1]) / 2) * 100;
                return (
                  <g key={`m${i}`} className="cursor-copy" onMouseDown={(e) => insertAt(i, e)}>
                    <title>{t.roi.insertTip}</title>
                    <ellipse cx={mx} cy={my} rx={rx(7)} ry={ry(7)} fill="rgba(0,0,0,0.55)" stroke="var(--accent)" strokeWidth={rx(1)} />
                    <path d={`M ${mx - rx(4)} ${my} H ${mx + rx(4)} M ${mx} ${my - ry(4)} V ${my + ry(4)}`} stroke="var(--accent)" strokeWidth={rx(1.5)} />
                  </g>
                );
              })}
            {pts.map(([x, y], i) => (
              <g
                key={i}
                className="cursor-grab"
                onMouseDown={(e) => startPoint(i, e)}
                onMouseEnter={() => setHover(i)}
                onMouseLeave={() => setHover((h) => (h === i ? null : h))}
                onContextMenu={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  setSel(i);
                  const b = box.current!.getBoundingClientRect();
                  setMenu({ i, x: e.clientX - b.left, y: e.clientY - b.top });
                }}
              >
                {/* large invisible hit area */}
                <ellipse cx={x * 100} cy={y * 100} rx={rx(12)} ry={ry(12)} fill="transparent" />
                <ellipse
                  cx={x * 100}
                  cy={y * 100}
                  rx={rx(sel === i ? 7 : hover === i ? 6.5 : 5)}
                  ry={ry(sel === i ? 7 : hover === i ? 6.5 : 5)}
                  fill={sel === i ? "#ffffff" : "var(--accent)"}
                  stroke={sel === i || hover === i ? "var(--accent)" : "#000"}
                  strokeWidth={rx(sel === i ? 2.5 : 1.2)}
                />
              </g>
            ))}
          </svg>
        </div>
        {loupe && (
          <div
            className="pointer-events-none absolute right-2 top-2 h-32 w-32 rounded-full border-2 border-accent shadow-lg"
            style={{
              backgroundImage: `url(${image})`,
              backgroundRepeat: "no-repeat",
              backgroundSize: `${(box.current?.clientWidth ?? 800) * 4}px ${(box.current?.clientHeight ?? 450) * 4}px`,
              backgroundPosition: `${64 - loupe[0] * (box.current?.clientWidth ?? 800) * 4}px ${64 - loupe[1] * (box.current?.clientHeight ?? 450) * 4}px`,
            }}
          >
            <div className="absolute left-1/2 top-1/2 h-3 w-3 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-white" />
          </div>
        )}
        {menu && (
          <div className="absolute z-10 rounded-md border border-line bg-panel py-1 text-sm shadow-lg" style={{ left: menu.x, top: menu.y }} onMouseDown={(e) => e.stopPropagation()}>
            <button className="block w-full px-3 py-1 text-left hover:bg-panel2 disabled:opacity-40" disabled={pts.length === 3} onClick={() => del(menu.i)}>
              {t.roi.delete}
            </button>
          </div>
        )}
      </div>
      <div className="mt-1 text-[11px] text-muted">{t.roi.help}</div>
    </div>
  );
}
