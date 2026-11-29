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
  type ProjectionWarning,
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

/** Pose that renders a projection option's view (fitted frame or classic flat). */
function optionPose(o: ProjectionOption): Pose {
  const v = o.view;
  if (v && !v.frame)
    return { yaw: v.yaw, pitch: v.pitch, fov: v.fov, cylindrical: false, fill: true, frame: null };
  return { yaw: o.frame.yaw, pitch: 0, fov: 20, fill: true, frame: v?.frame ?? o.frame };
}

/** Small preview of one projection option, rendered with the venue's current
 *  settings (colour, seam, fill style) like the main preview. */
function OptionCard({
  matchId,
  opt,
  stamp,
  selected,
  onPick,
}: {
  matchId: string;
  opt: ProjectionOption;
  stamp: string;
  selected: boolean;
  onPick: () => void;
}) {
  const [img, setImg] = useState<string | null>(null);
  const aspect = opt.view?.aspect ?? ASPECT;
  useEffect(() => {
    api
      .stitchedFrame({ id: matchId, t: null, view: "full", width: 640, pose: optionPose(opt), aspect })
      .then((f) => setImg(f.image))
      .catch(() => setImg(null));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [matchId, JSON.stringify(opt.frame), JSON.stringify(opt.view), stamp]);
  return (
    <button
      onClick={onPick}
      data-option={opt.frame.projection}
      className={`overflow-hidden rounded-xl border text-left transition ${selected ? "border-accent ring-1 ring-accent" : "border-line hover:border-muted"}`}
    >
      <div className="flex aspect-[32/9] items-center justify-center bg-black">
        {img ? <img src={img} className="max-h-full max-w-full object-contain" /> : <Spinner />}
      </div>
      <div className="px-3 py-2 text-xs">
        <div className="font-medium text-ink">
          {PROJ_LABEL(opt.frame.projection)}{" "}
          {opt.recommended && <span className="chip ml-1">{t.framing.recommended}</span>}
        </div>
        <div className="text-muted">
          {t.framing.stretch.replace("{g}", opt.edge_growth.toFixed(1))} ·{" "}
          {t.framing.filled.replace("{p}", (opt.empty * 100).toFixed(0))}
          {opt.outside > 0.005 && <> · {t.framing.cutOff.replace("{p}", (opt.outside * 100).toFixed(0))}</>}
        </div>
      </div>
    </button>
  );
}

/** Specific text for a projection alert. */
function warnText(w: ProjectionWarning): string {
  const s = t.framing.warn;
  const p = (w.value * 100).toFixed(0);
  switch (w.kind) {
    case "cut":
      return s.cut.replace("{p}", p);
    case "stretch":
      return s.stretch.replace("{g}", w.value.toFixed(1));
    case "fill":
      return s.fill.replace("{p}", p);
    case "bend":
      return s.bend;
    default:
      return s.worse;
  }
}

const DEG = 180 / Math.PI;
/** Edge growth of a flat picture: 1 / cos^2 of half the horizontal angle. */
function flatGrowth(fovDeg: number, aspect: number) {
  const half = Math.atan(aspect * Math.tan(fovDeg / 2 / DEG));
  return 1 / Math.cos(half) ** 2;
}
const hfovOf = (fovDeg: number, aspect: number) => 2 * Math.atan(aspect * Math.tan(fovDeg / 2 / DEG)) * DEG;
const vfovOf = (hfovDeg: number, aspect: number) => 2 * Math.atan(Math.tan(hfovDeg / 2 / DEG) / aspect) * DEG;

type Patch = Partial<Parameters<typeof api.setVenueFraming>[0]>;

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
  // The framing tips wait until the looks are worked out (no busy screen).
  const [optsReady, setOptsReady] = useState(false);
  useStepTour("framing", optsReady);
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
  const panini = venue.panini ?? 1;
  const curve = venue.curve ?? 0;
  const flatAspect = venue.flat_aspect ?? ASPECT;

  // One projection setting for every mode (the old Curved / Flat switch of
  // "No empty areas" is folded in). `look` is what is actually shown.
  const effective: "auto" | Projection =
    venue.projection ??
    (venue.framing === "fit_pitch" ? "auto" : venue.cylindrical ? "curved" : "flat");
  const mode: Framing =
    effective === "flat" && venue.framing === "fit_pitch" ? "no_empty" : venue.framing;
  const isManual = mode === "manual";
  let choice: "auto" | Projection = effective;
  if (mode === "no_empty" && (choice === "auto" || choice === "panini")) choice = "curved";
  if (mode === "manual" && choice === "auto") choice = current?.frame?.projection ?? "panini";
  const optFor = (p: Projection) => opts?.find((o) => o.frame.projection === p);
  const fitBest = opts
    ?.filter((o) => o.frame.projection !== "flat")
    .sort((a, b) => a.score - b.score)[0]?.frame.projection;
  const autoPick: Projection =
    (mode === "fit_pitch" ? current?.frame?.projection : undefined) ?? fitBest ?? "panini";
  const look: Projection = choice === "auto" ? autoPick : choice;

  // Edge-based frame (Panini / Curved) being edited.
  const [edit, setEdit] = useState<Frame | null>(venue.manual_frame ?? current?.frame ?? null);
  const [editDirty, setEditDirty] = useState(false);
  // Flat (cropped) pose being edited: [yaw rad, pitch rad, vertical fov deg].
  const [flatEdit, setFlatEdit] = useState<[number, number, number] | null>(null);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => {
    if (timer.current !== undefined) return; // still editing: keep the local values
    setEdit(venue.manual_frame ?? current?.frame ?? null);
    setEditDirty(false);
    setFlatEdit(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [venue.updated]);

  useEffect(() => {
    api
      .framingGeometry(venue.id)
      .then(setGeo)
      .catch(() => setGeo(null));
  }, [venue.id, venue.updated]);
  const optsKey = JSON.stringify([
    venue.field_roi,
    panini,
    curve,
    venue.flat_aspect,
    venue.fill_style,
    venue.adjust?.map((a) => a.roll_deg),
  ]);
  useEffect(() => {
    let alive = true;
    api
      .projectionOptions(venue.id)
      .then((o) => alive && setOpts(o))
      .catch(() => alive && setOpts([]))
      .finally(() => alive && setOptsReady(true));
    return () => {
      alive = false;
    };
  }, [venue.id, optsKey]);

  const apply = async (patch: Patch, confirmed = false) => {
    setBusy(true);
    setError(null);
    try {
      const v = await api.setVenueFraming({
        venue_id: venue.id,
        framing: mode,
        cylindrical: look !== "flat",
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
  /** Save shortly after the last slider change. */
  const later = (patch: Patch) => {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      timer.current = undefined;
      apply(patch);
    }, 400);
  };

  // ---- Panini / Curved: edges
  const paramFor = (p: Projection) => (p === "curved" ? curve : panini);
  const editEdges = edit ? { left: edges(edit)[0], right: edges(edit)[1], mid: midLat(edit) } : null;
  const setEdges = (e: Edges, save = true) => {
    const p: Projection = look === "flat" ? "panini" : look;
    const f = fromEdges(p, paramFor(p), geo?.centre_yaw ?? edit?.yaw ?? 0, e.left, e.right, e.mid, ASPECT);
    if (!f) return;
    setEdit(f);
    setEditDirty(true);
    if (save) later({ framing: "manual", projection: p, manual_frame: f });
  };
  const saveManual = (f: Frame | null | undefined) =>
    f && apply({ framing: "manual", projection: f.projection, manual_frame: f });

  // ---- Flat (cropped): pan / tilt / zoom
  const flatView = optFor("flat")?.view;
  const flatNow: [number, number, number] | null =
    flatEdit ??
    (venue.manual && isManual
      ? venue.manual
      : current && !current.frame
        ? [current.yaw, current.pitch, current.fov]
        : flatView
          ? [flatView.yaw, flatView.pitch, flatView.fov]
          : null);
  const setFlat = (pose: [number, number, number]) => {
    setFlatEdit(pose);
    later({ framing: "manual", projection: "flat", manual: pose });
  };
  const centre = geo?.centre_yaw ?? current?.yaw ?? 0;

  /** "Manual" / "No, adjust by hand": keep the current look, set it by hand. */
  const goManual = () => {
    if (look === "flat") {
      if (flatNow) apply({ framing: "manual", projection: "flat", manual: flatNow });
    } else saveManual(edit?.projection === look ? edit : (current?.frame ?? optFor(look)?.frame));
  };

  const pickProjection = (p: "auto" | Projection) => {
    if (mode !== "manual" || p === "auto") return apply({ projection: p });
    if (p === "flat") return apply({ projection: "flat", manual: flatNow });
    const f =
      editEdges && edit && look !== "flat"
        ? fromEdges(p, paramFor(p), edit.yaw, editEdges.left, editEdges.right, editEdges.mid, ASPECT)
        : optFor(p)?.frame;
    return apply({ projection: p, manual_frame: f ?? null });
  };
  const disabledWhy = (p: "auto" | Projection): string | null => {
    if (mode === "fit_pitch" && p === "flat") return s.disabled.flatFit;
    if (mode === "no_empty" && p === "panini") return s.disabled.paniniNoEmpty;
    if (mode === "no_empty" && p === "auto") return s.disabled.autoNoEmpty;
    if (mode === "manual" && p === "auto") return s.disabled.autoManual;
    return null;
  };

  // Per-camera adjustments: save shortly after the last change.
  const firstAdjust = useRef(true);
  useEffect(() => {
    if (firstAdjust.current) {
      firstAdjust.current = false;
      return;
    }
    const h = setTimeout(() => apply({ adjust, seam_offset: seam, blend }), 500);
    return () => clearTimeout(h);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [JSON.stringify(adjust), seam, blend]);

  const previewPose: Pose | null = useMemo(() => {
    if (look === "flat")
      return flatEdit
        ? { yaw: flatEdit[0], pitch: flatEdit[1], fov: flatEdit[2], cylindrical: false, fill: true, frame: null }
        : null;
    return (isManual || editDirty) && edit ? { yaw: edit.yaw, pitch: 0, fov: 20, fill: true, frame: edit } : null;
  }, [look, flatEdit, isManual, editDirty, edit]);

  // Alert for a poor Flat (cropped) / Curved choice (Panini never warns).
  const warning = look === "panini" ? null : (optFor(look)?.warning ?? null);
  const dismissed =
    !!warning &&
    !!venue.alert_dismissed &&
    venue.alert_dismissed[0] === look &&
    warning.severity <= venue.alert_dismissed[1] + 0.05;
  const showAlert = !!warning && !dismissed;
  const manualFlatG = look === "flat" && isManual && flatNow ? flatGrowth(flatNow[2], flatAspect) : 1;
  const note =
    choice === "auto"
      ? s.note.auto.replace("{p}", PROJ_LABEL(autoPick))
      : look === "panini"
        ? optFor("panini")?.recommended
          ? s.note.paniniBest
          : s.note.panini
        : s.note[look];
  const cornerText = geo?.corner_warnings.map((c) => (c === "left" ? s.cornerLeft : s.cornerRight)) ?? [];

  const setAdj = (i: 0 | 1, k: keyof CameraAdjust, v: number) =>
    setAdjust((a) => {
      const n: [CameraAdjust, CameraAdjust] = [{ ...a[0] }, { ...a[1] }];
      n[i][k] = v;
      return n;
    });

  return (
    <Section title={s.title} right={busy ? <Spinner /> : null} ready={opts !== null}>
      {/* Mode + projection */}
      <div className="mb-2 flex flex-wrap items-center gap-6 text-sm">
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
              data-mode={k}
              className={`btn btn-sm ${mode === k ? "btn-primary" : ""}`}
              onClick={() =>
                k === "manual"
                  ? goManual()
                  : k === "fit_pitch"
                    ? apply({ framing: k, projection: look === "flat" ? "auto" : undefined })
                    : apply({ framing: k, projection: look === "curved" ? "curved" : "flat" })
              }
            >
              {label}
            </button>
          ))}
        </div>
        <div className="flex items-center gap-2" title={s.projectionTip} data-tour="framing-projection">
          <span className="label mb-0">{s.projection}</span>
          {(["auto", "panini", "curved", "flat"] as const).map((p) => {
            const why = disabledWhy(p);
            const rec = p !== "auto" && optFor(p)?.recommended;
            return (
              <button
                key={p}
                disabled={busy || !!why}
                title={why ?? undefined}
                data-projection={p}
                className={`btn btn-sm ${choice === p ? "btn-primary" : ""} ${why ? "cursor-not-allowed opacity-40" : ""}`}
                onClick={() => pickProjection(p)}
              >
                {p === "auto" ? `${s.auto}${mode === "fit_pitch" ? ` (${PROJ_LABEL(autoPick)})` : ""}` : PROJ_LABEL(p)}
                {rec && <span className="chip ml-1.5 py-0 text-[10px]">{s.recommended}</span>}
              </button>
            );
          })}
        </div>
        <button className="btn btn-sm ml-auto" disabled={busy} onClick={() => apply({ reset: true })} title={s.resetTip}>
          {s.reset}
        </button>
      </div>

      {/* What the chosen look does; an alert only when it is actually poor here */}
      <div data-tour="framing-warnings" className="mb-3 space-y-2">
        {showAlert && warning ? (
          <div
            role="status"
            data-alert={look}
            className="flex items-start gap-3 rounded-lg border border-warn/50 bg-warn/10 px-3 py-2 text-xs text-ink"
          >
            <span aria-hidden className="mt-px text-base leading-none text-warn">
              ⚠
            </span>
            <div className="flex-1 space-y-1">
              <div className="font-medium text-warn">{warnText(warning)}</div>
              <div className="text-muted">{s.note[look as "flat" | "curved"]}</div>
              <div>
                <span className="font-medium">{s.improveLabel}</span> {s.improve[look as "flat" | "curved"]}
              </div>
            </div>
            <button
              className="btn btn-sm shrink-0"
              disabled={busy}
              onClick={() =>
                apply({
                  projection: "panini",
                  framing: mode === "no_empty" ? "fit_pitch" : mode,
                  manual_frame: mode === "manual" ? optFor("panini")?.frame : undefined,
                })
              }
            >
              {s.switchPanini}
            </button>
            <button
              className="shrink-0 rounded px-1 text-base leading-none text-muted hover:text-ink"
              title={s.closeAlert}
              aria-label={s.closeAlert}
              onClick={() => apply({ dismiss_alert: warning.severity })}
            >
              ×
            </button>
          </div>
        ) : (
          <p className="text-xs text-muted" data-note={look}>
            {note}{" "}
            <span className="opacity-80">
              {mode === "fit_pitch" ? s.fitHelp : mode === "no_empty" ? s.noEmptyHelp : s.manualHelp}
            </span>
          </p>
        )}
        {manualFlatG > 3 && (
          <div className="rounded-lg border border-danger/50 bg-danger/10 px-3 py-2 text-xs text-danger">
            {s.manualFlatStretch.replace("{g}", manualFlatG.toFixed(1))}
          </div>
        )}
        {cornerText.map((c) => (
          <div key={c} className="rounded-lg border border-warn/40 bg-warn/10 px-3 py-2 text-xs text-warn">
            {c}
          </div>
        ))}
        {geo && look !== "flat" && geo.outline_outside > 0.02 && (
          <div className="rounded-lg border border-warn/40 bg-warn/10 px-3 py-2 text-xs text-warn">
            {s.outsideFrame.replace("{p}", (geo.outline_outside * 100).toFixed(0))}
          </div>
        )}
      </div>

      {/* The three looks */}
      <div className="mb-4" data-tour="framing-compare" data-tour-ready={opts !== null ? "true" : "false"}>
        <div className="mb-1 text-xs font-medium text-muted">{s.compare}</div>
        {opts === null ? (
          <Spinner />
        ) : opts.length ? (
          <div className="grid grid-cols-3 gap-3">
            {opts.map((o) => (
              <OptionCard
                key={o.frame.projection}
                matchId={matchId}
                opt={o}
                stamp={venue.updated}
                selected={look === o.frame.projection}
                onPick={() =>
                  apply(
                    o.frame.projection === "flat"
                      ? { projection: "flat", framing: "no_empty" }
                      : { projection: o.frame.projection, framing: "fit_pitch" },
                  )
                }
              />
            ))}
          </div>
        ) : (
          <div className="text-xs text-muted">{s.needOutline}</div>
        )}
      </div>

      {/* Fill style */}
      <div className="mb-3 flex flex-wrap items-center gap-2 text-sm" title={s.fillTip} data-tour="framing-fill">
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
            defaultValue={toHex(venue.fill_color ?? [16 / 255, 15 / 255, 8 / 255])}
            onBlur={(e) => apply({ fill_color: fromHex(e.target.value) })}
          />
        )}
        <span className="text-xs text-muted">{s.fillHelp[venue.fill_style ?? "smart"]}</span>
      </div>

      <StitchedPreview
        id={matchId}
        start={start}
        version={version}
        outline
        hideViewToggle
        pose={previewPose}
        aspect={look === "flat" ? flatAspect : ASPECT}
        updating={busy}
      />
      {error && <ErrorBox message={error} onClose={() => setError(null)} />}

      {/* Adjustments for the chosen look */}
      <div className="mt-3 rounded-xl border border-line p-3" data-adjust={look}>
        <div className="mb-2 flex flex-wrap items-center gap-3 text-sm">
          <span className="font-medium">{s.adjustTitle.replace("{p}", PROJ_LABEL(look))}</span>
          {!isManual && <span className="text-xs text-muted">{s.adjustSwitchesManual}</span>}
          {look !== "flat" && !isManual && (
            <button className="btn btn-sm ml-auto" disabled={busy} title={s.edgesByHandTip} onClick={goManual}>
              {s.edgesByHand}
            </button>
          )}
        </div>
        {look === "flat" && flatNow && (
          <div className="space-y-3">
            <div className="grid grid-cols-3 gap-4">
              <AdjustSlider
                label={s.pan}
                value={(centre - flatNow[0]) * DEG}
                min={-40}
                max={40}
                step={0.5}
                fmt={(v) => `${v.toFixed(1)}°`}
                onChange={(v) => setFlat([centre - v / DEG, flatNow[1], flatNow[2]])}
              />
              <AdjustSlider
                label={s.tilt}
                value={flatNow[1] * DEG}
                min={-30}
                max={15}
                step={0.25}
                fmt={(v) => `${v.toFixed(1)}°`}
                onChange={(v) => setFlat([flatNow[0], v / DEG, flatNow[2]])}
              />
              <AdjustSlider
                label={s.zoom}
                value={hfovOf(flatNow[2], flatAspect)}
                min={40}
                max={150}
                step={1}
                fmt={(v) => `${v.toFixed(0)}°`}
                onChange={(v) => setFlat([flatNow[0], flatNow[1], vfovOf(v, flatAspect)])}
              />
            </div>
            <div className="flex flex-wrap items-center gap-2 text-sm" title={s.aspectTip}>
              <span className="label mb-0">{s.aspect}</span>
              {(
                [
                  [0, s.aspects.export],
                  [21 / 9, s.aspects.a21],
                  [16 / 9, s.aspects.a16],
                ] as [number, string][]
              ).map(([a, label]) => {
                const cur = venue.flat_aspect ?? 0;
                const on = a === 0 ? cur === 0 : Math.abs(cur - a) < 0.01;
                return (
                  <button
                    key={label}
                    disabled={busy}
                    className={`btn btn-sm ${on ? "btn-primary" : ""}`}
                    onClick={() => apply({ flat_aspect: a })}
                  >
                    {label}
                  </button>
                );
              })}
            </div>
          </div>
        )}
        {look !== "flat" && (
          <div className="space-y-3">
            <div className="grid grid-cols-3 gap-4">
              {look === "panini" ? (
                <div title={s.paniniTip}>
                  <AdjustSlider
                    label={s.strength}
                    value={panini}
                    min={0}
                    max={1}
                    step={0.05}
                    onChange={(v) => {
                      if (isManual && editEdges && edit) {
                        const f = fromEdges("panini", v, edit.yaw, editEdges.left, editEdges.right, editEdges.mid, ASPECT);
                        later({ panini: v, manual_frame: f });
                      } else later({ panini: v });
                      onChange({ ...venue, panini: v });
                    }}
                  />
                </div>
              ) : (
                <div title={s.curvatureTip}>
                  <AdjustSlider
                    label={s.curvature}
                    value={1 - curve / 0.6}
                    min={0}
                    max={1}
                    step={0.05}
                    fmt={(v) => `${(v * 100).toFixed(0)} %`}
                    onChange={(v) => {
                      const k = Math.round((1 - v) * 0.6 * 1000) / 1000;
                      if (isManual && editEdges && edit) {
                        const f = fromEdges("curved", k, edit.yaw, editEdges.left, editEdges.right, editEdges.mid, ASPECT);
                        later({ curve: k, manual_frame: f });
                      } else later({ curve: k });
                      onChange({ ...venue, curve: k });
                    }}
                  />
                </div>
              )}
              {editEdges && (
                <>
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
                </>
              )}
            </div>
            {isManual && edit && geo && editEdges && (
              <>
                <Overview
                  matchId={matchId}
                  geo={geo}
                  frame={edit}
                  onEdges={(e) => setEdges(e, false)}
                  onCommit={() => saveManual(edit)}
                />
                <div className="grid grid-cols-3 items-end gap-4 text-xs text-muted">
                  <AdjustSlider
                    label={s.pan}
                    value={(editEdges.left + editEdges.right) / 2}
                    min={-60}
                    max={60}
                    step={0.5}
                    fmt={(v) => `${v.toFixed(1)}°`}
                    onChange={(v) => {
                      const c = (editEdges.left + editEdges.right) / 2;
                      setEdges({ ...editEdges, left: editEdges.left + v - c, right: editEdges.right + v - c });
                    }}
                  />
                  <span className="col-span-2">
                    {s.edgesNow.replace("{l}", editEdges.left.toFixed(1)).replace("{r}", editEdges.right.toFixed(1))}
                  </span>
                </div>
              </>
            )}
          </div>
        )}
      </div>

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
            onClick={goManual}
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
