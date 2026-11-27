import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { t } from "../strings";
import crest from "../../assets/club-crest.png";
import gazelle from "../../assets/gazelle-gold-trim.png";

/** One spotlight. `target` is a `data-tour` value; none = a centred welcome card. */
export interface TourStep {
  target?: string;
  title: string;
  text: string;
  /** Let the user click the highlighted element ("try it"). */
  tryIt?: boolean;
  /** Show the crest + gazelle (welcome card). */
  welcome?: boolean;
}

type Rect = { x: number; y: number; w: number; h: number };
const PAD = 8;
const GAP = 14;
const CARD_W = 340;

function findTarget(name?: string): HTMLElement | null {
  if (!name) return null;
  const els = [...document.querySelectorAll<HTMLElement>(`[data-tour="${name}"]`)];
  // The visible one (some screens render a target twice, e.g. responsive variants).
  return els.find((e) => e.offsetParent !== null && e.getBoundingClientRect().width > 0) ?? null;
}

/** Wait up to `ms` for a target to appear (after navigation / loading). */
async function waitFor(name: string | undefined, ms = 2500): Promise<HTMLElement | null> {
  if (!name) return null;
  const t0 = performance.now();
  for (;;) {
    const el = findTarget(name);
    if (el) return el;
    if (performance.now() - t0 > ms) return null;
    await new Promise((r) => setTimeout(r, 100));
  }
}

/**
 * Spotlight walkthrough: a dimmed window with a rounded hole around the
 * current element (yellow ring), and a card with the explanation.
 * Keyboard: Right / Enter = next, Left = back, Esc = skip (asks first).
 */
export default function Tour({ steps, onDone }: { steps: TourStep[]; onDone: (finished: boolean) => void }) {
  const [i, setI] = useState(0);
  const [rect, setRect] = useState<Rect | null>(null);
  const [ready, setReady] = useState(false);
  const [confirmSkip, setConfirmSkip] = useState(false);
  const [view, setView] = useState({ w: window.innerWidth, h: window.innerHeight });
  const dir = useRef(1);
  const card = useRef<HTMLDivElement>(null);
  const [cardSize, setCardSize] = useState({ w: CARD_W, h: 200 });
  const step = steps[i];
  const last = i === steps.length - 1;

  const measure = useCallback(() => {
    setView({ w: window.innerWidth, h: window.innerHeight });
    const el = findTarget(step?.target);
    if (!el) return setRect(null);
    const r = el.getBoundingClientRect();
    setRect({ x: r.left - PAD, y: r.top - PAD, w: r.width + 2 * PAD, h: r.height + 2 * PAD });
  }, [step?.target]);

  // Go to a step: wait for its element, scroll it into view, or skip it.
  useEffect(() => {
    let alive = true;
    setReady(false);
    (async () => {
      if (!step) return;
      if (step.target) {
        const el = await waitFor(step.target);
        if (!alive) return;
        if (!el) {
          // Missing on this screen: skip in the direction we were going.
          const n = i + dir.current;
          if (n >= 0 && n < steps.length) setI(n);
          else onDone(n >= steps.length);
          return;
        }
        el.scrollIntoView({ block: "center", inline: "nearest", behavior: "auto" });
        await new Promise((r) => setTimeout(r, 60));
      }
      if (!alive) return;
      measure();
      setReady(true);
    })();
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [i]);

  // Follow the element on resize, scroll, theme / design / direction changes.
  useEffect(() => {
    const on = () => measure();
    window.addEventListener("resize", on);
    window.addEventListener("scroll", on, true);
    const mo = new MutationObserver(on);
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "data-design", "dir"] });
    const iv = setInterval(on, 500); // layout shifts (images loading)
    return () => {
      window.removeEventListener("resize", on);
      window.removeEventListener("scroll", on, true);
      mo.disconnect();
      clearInterval(iv);
    };
  }, [measure]);

  useLayoutEffect(() => {
    if (card.current) setCardSize({ w: card.current.offsetWidth, h: card.current.offsetHeight });
  }, [i, ready, confirmSkip, view.w, view.h]);

  const next = () => {
    dir.current = 1;
    if (last) onDone(true);
    else setI(i + 1);
  };
  const back = () => {
    dir.current = -1;
    if (i > 0) setI(i - 1);
  };

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (confirmSkip) {
        if (e.key === "Escape") setConfirmSkip(false);
        if (e.key === "Enter") onDone(false);
        e.preventDefault();
        e.stopPropagation();
        return;
      }
      const rtl = document.documentElement.dir === "rtl";
      if (e.key === "Enter" || e.key === (rtl ? "ArrowLeft" : "ArrowRight")) next();
      else if (e.key === (rtl ? "ArrowRight" : "ArrowLeft")) back();
      else if (e.key === "Escape") setConfirmSkip(true);
      else return;
      e.preventDefault();
      e.stopPropagation();
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  });

  if (!step) return null;

  // ---- card placement: below, above, after, before - whichever fits, then clamp.
  const { w: vw, h: vh } = view;
  const cw = Math.min(cardSize.w, vw - 24);
  const ch = cardSize.h;
  let cx = (vw - cw) / 2;
  let cy = (vh - ch) / 2;
  if (rect) {
    const rtl = document.documentElement.dir === "rtl";
    const below = rect.y + rect.h + GAP;
    const above = rect.y - GAP - ch;
    const after = rtl ? rect.x - GAP - cw : rect.x + rect.w + GAP;
    const before = rtl ? rect.x + rect.w + GAP : rect.x - GAP - cw;
    const midX = rect.x + rect.w / 2 - cw / 2;
    const midY = rect.y + rect.h / 2 - ch / 2;
    const fitsX = (x: number) => x >= 12 && x + cw <= vw - 12;
    const fitsY = (y: number) => y >= 12 && y + ch <= vh - 12;
    if (fitsY(below)) [cx, cy] = [midX, below];
    else if (fitsY(above)) [cx, cy] = [midX, above];
    else if (fitsX(after)) [cx, cy] = [after, midY];
    else if (fitsX(before)) [cx, cy] = [before, midY];
    else [cx, cy] = [midX, vh - ch - 12]; // big element: card over its lower edge
    cx = Math.max(12, Math.min(vw - cw - 12, cx));
    cy = Math.max(12, Math.min(vh - ch - 12, cy));
  }
  const hole: Rect = rect ?? { x: vw / 2, y: vh / 2, w: 0, h: 0 };
  const passThrough = !!(step.tryIt && rect);

  return (
    <div className="tour fixed inset-0 z-[200]" role="dialog" aria-modal="true" aria-label={step.title}>
      {/* Dim layer with a hole: a huge shadow around the highlight box. */}
      <div
        className="tour-hole pointer-events-none fixed rounded-2xl"
        style={{
          left: hole.x,
          top: hole.y,
          width: hole.w,
          height: hole.h,
          boxShadow: `0 0 0 9999px rgba(8, 7, 4, 0.7)${rect ? ", 0 0 0 2px #FAD900, 0 0 24px 4px rgba(250, 217, 0, 0.35)" : ""}`,
        }}
      />
      {/* Click blockers: the whole window, or everything around the hole for "try it" steps. */}
      {passThrough && rect ? (
        <>
          <div className="fixed left-0 right-0 top-0" style={{ height: Math.max(0, rect.y) }} />
          <div className="fixed bottom-0 left-0 right-0" style={{ top: rect.y + rect.h }} />
          <div className="fixed left-0" style={{ top: rect.y, height: rect.h, width: Math.max(0, rect.x) }} />
          <div className="fixed right-0" style={{ top: rect.y, height: rect.h, left: rect.x + rect.w }} />
        </>
      ) : (
        <div className="fixed inset-0" />
      )}

      <div
        ref={card}
        className="tour-card fixed rounded-2xl border border-line bg-panel p-5 text-ink shadow-2xl"
        style={{ left: cx, top: cy, width: Math.min(CARD_W, vw - 24), opacity: ready ? 1 : 0 }}
      >
        {confirmSkip ? (
          <>
            <div className="font-display text-base font-semibold">{t.tour.skipTitle}</div>
            <p className="mt-1 text-sm text-muted">{t.tour.skipText}</p>
            <div className="mt-4 flex justify-end gap-2">
              <button className="btn btn-sm" onClick={() => setConfirmSkip(false)}>
                {t.tour.keepGoing}
              </button>
              <button className="btn btn-sm btn-primary" onClick={() => onDone(false)} autoFocus>
                {t.tour.skipYes}
              </button>
            </div>
          </>
        ) : (
          <>
            {step.welcome && (
              <div className="mb-3 flex items-center gap-3">
                <img src={crest} alt="" className="h-14 w-auto" />
                <img src={gazelle} alt="" className="h-10 opacity-90" />
              </div>
            )}
            <div className="font-display text-base font-semibold">{step.title}</div>
            <p className="mt-1 text-sm leading-relaxed text-muted">{step.text}</p>
            <div className="mt-4 flex items-center gap-2">
              <span className="text-xs tabular-nums text-muted">{t.tour.progress.replace("{i}", String(i + 1)).replace("{n}", String(steps.length))}</span>
              <span className="flex gap-1" aria-hidden>
                {steps.map((_, k) => (
                  <span key={k} className={`h-1.5 rounded-full ${k === i ? "w-4 bg-accent" : "w-1.5 bg-line"}`} />
                ))}
              </span>
            </div>
            <div className="mt-4 flex items-center gap-2">
              <button className="btn btn-ghost btn-sm" onClick={() => setConfirmSkip(true)}>
                {t.tour.skip}
              </button>
              <span className="flex-1" />
              {i > 0 && (
                <button className="btn btn-sm" onClick={back}>
                  {t.tour.back}
                </button>
              )}
              <button className="btn btn-sm btn-primary" onClick={next} autoFocus>
                {last ? t.tour.finish : t.tour.next}
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
