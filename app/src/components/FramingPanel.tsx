import { useStepTour } from "../store";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  api,
  errText,
  NO_ADJUST,
  type CameraAdjust,
  type FillStyle,
  type Framing,
  type FramingGeometry,
  type Pose,
  type ProjectionOption,
  type Venue,
} from "../api";
import {
  boundary,
  edges,
  fromEdges,
  fromOverview,
  midLat,
  overviewAspect,
  overviewFrame,
  toOverview,
  type Frame,
  type Projection,
} from "../frame";
import { t } from "../strings";
import { ErrorBox, Section, Spinner } from "./ui";
import StitchedPreview from "./StitchedPreview";

const ASPECT = 3840 / 1080;
const PROJ_LABEL = (p: Projection) =>
  p === "flat"
    ? t.framing.flat
    : p === "curved"
      ? t.framing.curved
      : t.framing.panini;

/** Edges of a frame used by the manual controls (degrees). */
type Edges = { left: number; right: number; mid: number };

/** Wide overview of the whole panorama with the outline and the frame; the
 *  frame's left / right edges and its top / bottom are draggable. */
function Overview({
  matchId,
  geo,
  frame,
  onEdges,
  onCommit,
}: {
  matchId: string;
  geo: FramingGeometry;
  frame: Frame;
  onEdges: (e: Edges) => void;
  onCommit: () => void;
}) {
  const [img, setImg] = useState<string | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const drag = useRef<{
    kind: "left" | "right" | "move";
    start: [number, number];
    e: Edges;
  } | null>(null);
  useEffect(() => {
    const pose: Pose = {
      yaw: geo.centre_yaw,
      pitch: 0,
      fov: 20,
      fill: true,
      frame: overviewFrame(geo.centre_yaw),
    };
    api
      .stitchedFrame({
        id: matchId,
        t: null,
        view: "full",
        width: 1600,
        pose,
        aspect: overviewAspect(),
      })
      .then((f) => setImg(f.image))
      .catch(() => setImg(null));
  }, [matchId, geo.centre_yaw]);

  const [l, r] = edges(frame);
  const e: Edges = { left: l, right: r, mid: midLat(frame) };
  const toPct = ([lon, lat]: [number, number]) => {
    const [x, y] = toOverview(lon, lat);
    return `${x * 100},${y * 100}`;
  };
  const border = boundary(frame).map(toPct).join(" ");
  const at = (lon: number, lat: number) => toOverview(lon, lat);

  useEffect(() => {
    const move = (ev: MouseEvent) => {
      const d = drag.current;
      if (!d || !box.current) return;
      const b = box.current.getBoundingClientRect();
      const [lon, lat] = fromOverview(
        (ev.clientX - b.left) / b.width,
        (ev.clientY - b.top) / b.height,
      );
      const lat0 = d.start[1];
      if (d.kind === "left")
        onEdges({ ...d.e, left: Math.min(lon, d.e.right - 10) });
      else if (d.kind === "right")
        onEdges({ ...d.e, right: Math.max(lon, d.e.left + 10) });
      else onEdges({ ...d.e, mid: d.e.mid + (lat - lat0) });
    };
    const up = () => {
      if (drag.current) onCommit();
      drag.current = null;
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
    return () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
  }, [onEdges, onCommit]);

  const start = (kind: "left" | "right" | "move", ev: React.MouseEvent) => {
    ev.preventDefault();
    const b = box.current!.getBoundingClientRect();
    drag.current = {
      kind,
      start: fromOverview(
        (ev.clientX - b.left) / b.width,
        (ev.clientY - b.top) / b.height,
      ),
      e,
    };
  };
  const handle = (
    kind: "left" | "right" | "move",
    lon: number,
    lat: number,
    tip: string,
    cursor: string,
  ) => {
    const [x, y] = at(lon, lat);
    return (
      <div
        title={tip}
        onMouseDown={(ev) => start(kind, ev)}
        className="absolute z-10 flex h-7 w-7 -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full border-2 border-accent bg-black/70 text-[11px] font-bold text-accent shadow"
        style={{ left: `${x * 100}%`, top: `${y * 100}%`, cursor }}
      >
        {kind === "move" ? "↕" : "↔"}
      </div>
    );
  };
  return (
    <div>
      <div className="mb-1 text-xs text-muted">{t.framing.overviewHelp}</div>
      <div
        ref={box}
        className="relative select-none overflow-hidden rounded-xl bg-black"
        style={{ aspectRatio: String(overviewAspect()) }}
      >
        {img ? (
          <img
            src={img}
            className="absolute inset-0 h-full w-full opacity-80"
            draggable={false}
          />
        ) : (
          <div className="absolute inset-0 grid place-items-center">
            <Spinner />
          </div>
        )}
        <svg
          className="pointer-events-none absolute inset-0 h-full w-full"
          viewBox="0 0 100 100"
          preserveAspectRatio="none"
        >
          {geo.outline.map((o, i) => (
            <polygon
              key={i}
              points={o.map(toPct).join(" ")}
              fill="rgba(34,197,94,0.12)"
              stroke="#22c55e"
              strokeWidth={0.25}
            />
          ))}
          <polygon
            points={border}
            fill="none"
            stroke="var(--accent)"
            strokeWidth={0.45}
          />
        </svg>
        {handle("left", e.left, e.mid, t.framing.dragLeft, "ew-resize")}
        {handle("right", e.right, e.mid, t.framing.dragRight, "ew-resize")}
        {handle(
          "move",
          (e.left + e.right) / 2,
          edges(frame)[3],
          t.framing.dragTop,
          "ns-resize",
        )}
        {handle(
          "move",
          (e.left + e.right) / 2,
          edges(frame)[2],
          t.framing.dragBottom,
          "ns-resize",
        )}
      </div>
    </div>
  );
}

/** Small preview of one projection option. */
function OptionCard({
  matchId,
  opt,
  selected,
  best,
  onPick,
}: {
  matchId: string;
  opt: ProjectionOption;
  selected: boolean;
  best: boolean;
  onPick: () => void;
}) {
  const [img, setImg] = useState<string | null>(null);
  useEffect(() => {
    const pose: Pose = {
      yaw: opt.frame.yaw,
      pitch: 0,
      fov: 20,
      fill: true,
      frame: opt.frame,
    };
    api
      .stitchedFrame({ id: matchId, t: null, view: "full", width: 640, pose })
      .then((f) => setImg(f.image))
      .catch(() => setImg(null));
  }, [matchId, opt.frame]);
  return (
    <button
      onClick={onPick}
      className={`overflow-hidden rounded-xl border text-left transition ${selected ? "border-accent ring-1 ring-accent" : "border-line hover:border-muted"}`}
    >
      <div className="aspect-[32/9] bg-black">
        {img ? <img src={img} className="h-full w-full object-cover" /> : null}
      </div>
      <div className="flex items-center justify-between px-3 py-2 text-xs">
        <span className="font-medium text-ink">
          {PROJ_LABEL(opt.frame.projection)}{" "}
          {best && <span className="chip ml-1">{t.framing.best}</span>}
        </span>
        <span className="text-muted">
          {t.framing.stretch.replace("{g}", opt.edge_growth.toFixed(1))} ·{" "}
          {t.framing.filled.replace("{p}", (opt.empty * 100).toFixed(0))}
        </span>
      </div>
    </button>
  );
}

function AdjustSlider({
  label,
  value,
  min,
  max,
  step,
  onChange,
  fmt,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  onChange: (v: number) => void;
  fmt?: (v: number) => string;
}) {
  return (
    <label className="block text-xs text-muted">
      <span className="flex justify-between">
        <span>{label}</span>
        <span className="tabular-nums">
          {fmt ? fmt(value) : value.toFixed(2)}
        </span>
      </span>
      <input
        type="range"
        className="w-full accent-[var(--accent)]"
        min={min}
        max={max}
        step={step}
        value={value}
        onChange={(e) => onChange(Number(e.target.value))}
        onDoubleClick={() => onChange(0)}
      />
    </label>
  );
}

export default function FramingPanel({
  matchId,
  venue,
  onChange,
  start,
}: {
  matchId: string;
  venue: Venue;
  onChange: (v: Venue) => void;
  start: number;
}) {
  useStepTour("framing");
  const s = t.framing;
  const current = venue.full_pitch_views.find(([k]) => k === "3840x1080")?.[1];
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [version, setVersion] = useState(0);
  const [geo, setGeo] = useState<FramingGeometry | null>(null);
  const [opts, setOpts] = useState<ProjectionOption[] | null>(null);
  const [advanced, setAdvanced] = useState(false);
  const [adjust, setAdjust] = useState<[CameraAdjust, CameraAdjust]>(
    venue.adjust ?? [NO_ADJUST, NO_ADJUST],
  );
  const [seam, setSeam] = useState(venue.seam_offset ?? 0);
  const [blend, setBlend] = useState<number>(venue.blend ?? 0.1);
  const isManual = venue.framing === "manual";
  const projChoice: "auto" | Projection = venue.projection ?? "auto";
  const panini = venue.panini ?? 1;

  // Manual frame being edited (from the saved manual frame, else the current view).
  const baseFrame: Frame | null = venue.manual_frame ?? current?.frame ?? null;
  const [edit, setEdit] = useState<Frame | null>(baseFrame);
  useEffect(
    () => setEdit(venue.manual_frame ?? current?.frame ?? null),
    [venue.manual_frame, current?.frame],
  );

  useEffect(() => {
    api
      .framingGeometry(venue.id)
      .then(setGeo)
      .catch(() => setGeo(null));
  }, [venue.id, venue.updated]);
  useEffect(() => {
    setOpts(null);
    api
      .projectionOptions(venue.id)
      .then(setOpts)
      .catch(() => setOpts([]));
  }, [
    venue.id,
    venue.field_roi,
    panini,
    JSON.stringify(venue.adjust?.map((a) => a.roll_deg)),
  ]);

  const apply = async (
    patch: Partial<Parameters<typeof api.setVenueFraming>[0]>,
    confirmed = false,
  ) => {
    setBusy(true);
    setError(null);
    try {
      const v = await api.setVenueFraming({
        venue_id: venue.id,
        framing: venue.framing,
        cylindrical: venue.cylindrical,
        manual: null,
        confirmed,
        ...patch,
      });
      onChange(v);
      setVersion((x) => x + 1);
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };

  const setEdges = (e: { left: number; right: number; mid: number }) => {
    const p =
      edit?.projection ?? (projChoice === "auto" ? "panini" : projChoice);
    const f = fromEdges(
      p,
      panini,
      geo?.centre_yaw ?? edit?.yaw ?? 0,
      e.left,
      e.right,
      e.mid,
      ASPECT,
    );
    if (f) setEdit(f);
  };
  const editEdges = edit
    ? { left: edges(edit)[0], right: edges(edit)[1], mid: midLat(edit) }
    : null;
  const saveManual = (f: Frame | null = edit) =>
    f && apply({ framing: "manual", manual_frame: f });

  // Per-camera adjustments: save shortly after the last change.
  const firstAdjust = useRef(true);
  useEffect(() => {
    if (firstAdjust.current) {
      firstAdjust.current = false;
      return;
    }
    const h = setTimeout(
      () => apply({ adjust, seam_offset: seam, blend }),
      500,
    );
    return () => clearTimeout(h);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [JSON.stringify(adjust), seam, blend]);

  const previewPose: Pose | null = useMemo(
    () =>
      isManual && edit
        ? { yaw: edit.yaw, pitch: 0, fov: 20, fill: true, frame: edit }
        : null,
    [isManual, edit],
  );
  const bestProj = opts?.[0]?.frame.projection;
  const cornerText =
    geo?.corner_warnings.map((c) =>
      c === "left" ? s.cornerLeft : s.cornerRight,
    ) ?? [];

  const setAdj = (i: 0 | 1, k: keyof CameraAdjust, v: number) =>
    setAdjust((a) => {
      const n: [CameraAdjust, CameraAdjust] = [{ ...a[0] }, { ...a[1] }];
      n[i][k] = v;
      return n;
    });

  return (
    <Section title={s.title} right={busy ? <Spinner /> : null}>
      {/* Mode + projection */}
      <div className="mb-3 flex flex-wrap items-center gap-6 text-sm">
        <div className="flex items-center gap-2" title={s.framingTip}>
          <span className="label mb-0">{s.framing}</span>
          {(
            [
              ["fit_pitch", s.fit],
              ["no_empty", s.noEmpty],
              ["manual", s.manual],
            ] as [Framing, string][]
          ).map(([k, label]) => (
            <button
              key={k}
              disabled={busy}
              className={`btn btn-sm ${venue.framing === k ? "btn-primary" : ""}`}
              onClick={() =>
                k === "manual"
                  ? saveManual(edit ?? baseFrame ?? opts?.[0]?.frame ?? null)
                  : apply({ framing: k })
              }
            >
              {label}
            </button>
          ))}
        </div>
        <div className="flex items-center gap-2" title={s.projectionTip}>
          <span className="label mb-0">{s.projection}</span>
          {(["auto", "panini", "curved", "flat"] as const).map((p) => (
            <button
              key={p}
              disabled={busy}
              className={`btn btn-sm ${projChoice === p ? "btn-primary" : ""}`}
              onClick={() => {
                if (isManual && edit && p !== "auto" && editEdges) {
                  const f = fromEdges(
                    p,
                    panini,
                    edit.yaw,
                    editEdges.left,
                    editEdges.right,
                    editEdges.mid,
                    ASPECT,
                  );
                  apply({ projection: p, manual_frame: f });
                } else apply({ projection: p });
              }}
            >
              {p === "auto"
                ? `${s.auto}${bestProj ? ` (${PROJ_LABEL(bestProj)})` : ""}`
                : PROJ_LABEL(p)}
            </button>
          ))}
        </div>
        {(projChoice === "panini" ||
          (projChoice === "auto" && bestProj === "panini")) && (
          <label
            className="flex w-56 items-center gap-2 text-xs text-muted"
            title={s.paniniTip}
          >
            {s.strength}
            <input
              type="range"
              min={0}
              max={1}
              step={0.05}
              defaultValue={panini}
              className="flex-1 accent-[var(--accent)]"
              onMouseUp={(e) =>
                apply({ panini: Number((e.target as HTMLInputElement).value) })
              }
            />
            <span className="w-8 tabular-nums">{panini.toFixed(2)}</span>
          </label>
        )}
        <button
          className="btn btn-sm ml-auto"
          disabled={busy}
          onClick={() => apply({ reset: true })}
          title={s.resetTip}
        >
          {s.reset}
        </button>
      </div>
      <p className="mb-3 text-xs text-muted">
        {venue.framing === "fit_pitch"
          ? s.fitHelp
          : venue.framing === "no_empty"
            ? s.noEmptyHelp
            : s.manualHelp}
      </p>

      {/* Projection comparison */}
      {venue.framing !== "no_empty" && (
        <div className="mb-4" data-tour="framing-compare">
          <div className="mb-1 text-xs font-medium text-muted">{s.compare}</div>
          {opts === null ? (
            <Spinner />
          ) : opts.length ? (
            <div className="grid grid-cols-3 gap-3">
              {opts.map((o, i) => (
                <OptionCard
                  key={o.frame.projection}
                  matchId={matchId}
                  opt={o}
                  best={i === 0}
                  selected={
                    projChoice === o.frame.projection ||
                    (projChoice === "auto" && i === 0)
                  }
                  onPick={() =>
                    apply({
                      projection: o.frame.projection,
                      framing: isManual ? "manual" : "fit_pitch",
                      manual_frame: isManual ? o.frame : undefined,
                    })
                  }
                />
              ))}
            </div>
          ) : (
            <div className="text-xs text-muted">{s.needOutline}</div>
          )}
        </div>
      )}

      {/* Manual: overview with draggable edges + convenience sliders */}
      {isManual && edit && geo && editEdges && (
        <div className="mb-4 space-y-3">
          <Overview
            matchId={matchId}
            geo={geo}
            frame={edit}
            onEdges={setEdges}
            onCommit={() => saveManual()}
          />
          <div className="grid grid-cols-3 gap-4">
            <AdjustSlider
              label={s.pan}
              value={(editEdges.left + editEdges.right) / 2}
              min={-60}
              max={60}
              step={0.5}
              fmt={(v) => `${v.toFixed(1)}°`}
              onChange={(v) => {
                const c = (editEdges.left + editEdges.right) / 2;
                setEdges({
                  ...editEdges,
                  left: editEdges.left + v - c,
                  right: editEdges.right + v - c,
                });
              }}
            />
            <AdjustSlider
              label={s.tilt}
              value={editEdges.mid}
              min={-45}
              max={20}
              step={0.5}
              fmt={(v) => `${v.toFixed(1)}°`}
              onChange={(v) => setEdges({ ...editEdges, mid: v })}
            />
            <AdjustSlider
              label={s.zoomWidth}
              value={editEdges.right - editEdges.left}
              min={40}
              max={200}
              step={1}
              fmt={(v) => `${v.toFixed(0)}°`}
              onChange={(v) => {
                const c = (editEdges.left + editEdges.right) / 2;
                setEdges({ ...editEdges, left: c - v / 2, right: c + v / 2 });
              }}
            />
          </div>
          <div className="flex items-center gap-3 text-xs text-muted">
            <span>
              {s.edgesNow
                .replace("{l}", editEdges.left.toFixed(1))
                .replace("{r}", editEdges.right.toFixed(1))}
            </span>
            <button
              className="btn btn-sm ml-auto"
              disabled={busy}
              onClick={() => saveManual()}
            >
              {s.saveManual}
            </button>
          </div>
        </div>
      )}

      {/* Fill style */}
      <div
        className="mb-3 flex flex-wrap items-center gap-2 text-sm"
        title={s.fillTip}
        data-tour="framing-fill"
      >
        <span className="label mb-0">{s.fill}</span>
        {(["smart", "blur", "solid", "crop"] as FillStyle[]).map((k) => (
          <button
            key={k}
            disabled={busy}
            className={`btn btn-sm ${(venue.fill_style ?? "smart") === k ? "btn-primary" : ""}`}
            onClick={() => apply({ fill_style: k })}
          >
            {s.fillStyles[k]}
          </button>
        ))}
        {(venue.fill_style ?? "smart") === "solid" && (
          <input
            type="color"
            className="h-7 w-10 cursor-pointer rounded border border-line bg-transparent"
            defaultValue={toHex(
              venue.fill_color ?? [16 / 255, 15 / 255, 8 / 255],
            )}
            onBlur={(e) => apply({ fill_color: fromHex(e.target.value) })}
          />
        )}
        <span className="text-xs text-muted">
          {s.fillHelp[venue.fill_style ?? "smart"]}
        </span>
      </div>

      {/* Warnings */}
      <div data-tour="framing-warnings">
        {cornerText.map((c) => (
          <div
            key={c}
            className="mb-2 rounded-lg border border-warn/40 bg-warn/10 px-3 py-2 text-xs text-warn"
          >
            {c}
          </div>
        ))}
        {geo && geo.outline_outside > 0.02 && (
          <div className="mb-2 rounded-lg border border-warn/40 bg-warn/10 px-3 py-2 text-xs text-warn">
            {s.outsideFrame.replace(
              "{p}",
              (geo.outline_outside * 100).toFixed(0),
            )}
          </div>
        )}
      </div>

      <StitchedPreview
        id={matchId}
        start={start}
        version={version}
        outline
        hideViewToggle
        pose={previewPose}
      />
      {error && <ErrorBox message={error} onClose={() => setError(null)} />}

      {/* Advanced per-camera adjustments */}
      <div className="mt-3 rounded-xl border border-line">
        <button
          className="flex w-full items-center justify-between px-3 py-2 text-sm"
          onClick={() => setAdvanced((a) => !a)}
        >
          <span className="font-medium">{s.advanced}</span>
          <span className="text-muted">{advanced ? "▲" : "▼"}</span>
        </button>
        {advanced && (
          <div className="space-y-4 border-t border-line p-3">
            <div className="grid grid-cols-2 gap-6">
              {([0, 1] as const).map((i) => (
                <div key={i} className="space-y-2">
                  <div className="text-sm font-medium">
                    {i === 0 ? t.files.left : t.files.right}
                  </div>
                  <AdjustSlider
                    label={s.roll}
                    value={adjust[i].roll_deg}
                    min={-3}
                    max={3}
                    step={0.05}
                    fmt={(v) => `${v.toFixed(2)}°`}
                    onChange={(v) => setAdj(i, "roll_deg", v)}
                  />
                  <AdjustSlider
                    label={s.exposure}
                    value={adjust[i].exposure}
                    min={-1.5}
                    max={1.5}
                    step={0.05}
                    fmt={(v) => `${v > 0 ? "+" : ""}${v.toFixed(2)} EV`}
                    onChange={(v) => setAdj(i, "exposure", v)}
                  />
                  <AdjustSlider
                    label={s.brightness}
                    value={adjust[i].brightness}
                    min={-0.15}
                    max={0.15}
                    step={0.005}
                    onChange={(v) => setAdj(i, "brightness", v)}
                  />
                  <AdjustSlider
                    label={s.contrast}
                    value={adjust[i].contrast}
                    min={-0.4}
                    max={0.4}
                    step={0.01}
                    onChange={(v) => setAdj(i, "contrast", v)}
                  />
                  <AdjustSlider
                    label={s.saturation}
                    value={adjust[i].saturation}
                    min={-0.8}
                    max={0.8}
                    step={0.01}
                    onChange={(v) => setAdj(i, "saturation", v)}
                  />
                  <AdjustSlider
                    label={s.temperature}
                    value={adjust[i].temperature}
                    min={-1}
                    max={1}
                    step={0.02}
                    onChange={(v) => setAdj(i, "temperature", v)}
                  />
                  <AdjustSlider
                    label={s.tint}
                    value={adjust[i].tint}
                    min={-1}
                    max={1}
                    step={0.02}
                    onChange={(v) => setAdj(i, "tint", v)}
                  />
                </div>
              ))}
            </div>
            <div className="grid grid-cols-2 gap-6 border-t border-line pt-3">
              <AdjustSlider
                label={s.seam}
                value={seam}
                min={0}
                max={0.4}
                step={0.005}
                fmt={(v) => `${(v * 100).toFixed(1)} %`}
                onChange={setSeam}
              />
              <AdjustSlider
                label={s.blend}
                value={blend}
                min={0.02}
                max={0.4}
                step={0.005}
                fmt={(v) => `${(v * 100).toFixed(1)} %`}
                onChange={setBlend}
              />
            </div>
            <p className="text-xs text-muted">{s.advancedHelp}</p>
          </div>
        )}
      </div>

      <div
        className="mt-3 flex flex-wrap items-center gap-3 rounded-lg bg-panel2 p-3 text-sm"
        data-tour="framing-confirm"
      >
        <span className="font-medium">{s.question}</span>
        {venue.framing_confirmed && <span className="chip">{s.confirmed}</span>}
        <span className="ml-auto flex gap-2">
          <button
            className="btn btn-sm"
            disabled={busy || isManual}
            onClick={() =>
              saveManual(edit ?? baseFrame ?? opts?.[0]?.frame ?? null)
            }
          >
            {s.no}
          </button>
          <button
            className="btn btn-sm btn-primary"
            disabled={busy}
            onClick={() => apply({}, true)}
          >
            {s.yes}
          </button>
        </span>
      </div>
    </Section>
  );
}

function toHex(c: [number, number, number]) {
  return (
    "#" +
    c
      .map((v) =>
        Math.round(v * 255)
          .toString(16)
          .padStart(2, "0"),
      )
      .join("")
  );
}

function fromHex(h: string): [number, number, number] {
  const n = parseInt(h.slice(1), 16);
  return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
}
