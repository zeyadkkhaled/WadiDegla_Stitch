import { useEffect, useRef } from "react";

/** Click to add polygon points on an image (normalised 0..1 coordinates). */
export default function RoiEditor({
  image,
  points,
  onChange,
  label,
}: {
  image: string;
  points: [number, number][];
  onChange: (p: [number, number][]) => void;
  label: string;
}) {
  const ref = useRef<HTMLDivElement>(null);
  // Latest points, so quick successive clicks never append to a stale copy.
  const latest = useRef(points);
  useEffect(() => {
    latest.current = points;
  }, [points]);
  const add = (e: React.MouseEvent) => {
    const b = ref.current!.getBoundingClientRect();
    const x = (e.clientX - b.left) / b.width;
    const y = (e.clientY - b.top) / b.height;
    const next: [number, number][] = [...latest.current, [Math.min(1, Math.max(0, x)), Math.min(1, Math.max(0, y))]];
    latest.current = next;
    onChange(next);
  };
  const poly = points.map(([x, y]) => `${x * 100},${y * 100}`).join(" ");
  return (
    <div>
      <div className="mb-1 flex items-center justify-between text-xs text-muted">
        <span>{label}</span>
        <span>
          <button className="mr-2 hover:text-ink" onClick={() => onChange(points.slice(0, -1))} disabled={!points.length}>
            Undo point
          </button>
          <button className="hover:text-ink" onClick={() => onChange([])} disabled={!points.length}>
            Clear
          </button>
        </span>
      </div>
      <div ref={ref} className="relative cursor-crosshair overflow-hidden rounded-lg" onClick={add}>
        <img src={image} className="block w-full" draggable={false} />
        <svg className="pointer-events-none absolute inset-0 h-full w-full" viewBox="0 0 100 100" preserveAspectRatio="none">
          {points.length >= 3 && <polygon points={poly} fill="rgba(34,197,94,0.18)" stroke="var(--accent)" strokeWidth={0.4} />}
          {points.length > 0 && points.length < 3 && (
            <polyline points={poly} fill="none" stroke="var(--accent)" strokeWidth={0.4} />
          )}
          {points.map(([x, y], i) => (
            <circle key={i} cx={x * 100} cy={y * 100} r={0.9} fill="var(--accent)" />
          ))}
        </svg>
      </div>
    </div>
  );
}
