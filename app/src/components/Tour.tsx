import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { t } from "../strings";
import crest from "../../assets/club-crest.png";
import gazelle from "../../assets/gazelle-gold-trim.png";
import { GazelleLoader } from "./ui";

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
/** After this long without a ready target the user may go on or skip. */
const SLOW_MS = 30000;
/** A target that isn't on the page at all while nothing loads: skip the step. */
const ABSENT_MS = 2500;

const visible = (e: HTMLElement) => {
  const r = e.getBoundingClientRect();
  return e.offsetParent !== null && r.width > 0 && r.height > 0;
};

/** Async parts mark themselves data-tour-ready="false" until their first real
 *  render (preview picture, outline image, comparison strip, framing panel). */
const isReady = (e: HTMLElement) =>
  !e.closest('[data-tour-ready="false"]') && !e.querySelector('[data-tour-ready="false"]');

/** Something on the page is still loading. */
const pageLoading = () => !!document.querySelector('[data-tour-ready="false"]');

function findTarget(name?: string): HTMLElement | null {
  if (!name) return null;
  const els = [...document.querySelectorAll<HTMLElement>(`[data-tour="${name}"]`)];
  // The visible one (some screens render a target twice, e.g. responsive variants).
  return els.find(visible) ?? null;
}

/** The element of a step: present, visible, non-zero size and ready. */
function readyTarget(name?: string): HTMLElement | null {
  const el = findTarget(name);
  return el && isReady(el) ? el : null;
}

/**
 * Spotlight walkthrough: a dimmed window with a rounded hole around the
 * current element (yellow ring), and a card with the explanation.
 * A step waits for its element to be ready (no dimming meanwhile, a small
 * "Loading the preview..." card); after 30 s the user may go on or skip it.
 * Keyboard: Right / Enter = next, Left = back, Esc = skip (asks first).
 */
export default function Tour({ steps, onDone }: { steps: TourStep[]; onDone: (finished: boolean) => void }) {
  const [i, setI] = useState(0);
  const [rect, setRect] = useState<Rect | null>(null);
  const [ready, setReady] = useState(false);
  const [waiting, setWaiting] = useState(false);
  const [slow, setSlow] = useState(false);
  const forced = useRef(false);
  const [confirmSkip, setConfirmSkip] = useState(false);
  const [view, setView] = useState({ w: window.innerWidth, h: window.innerHeight });
  const dir = useRef(1);
  const card = useRef<HTMLDivElement>(null);
  const [cardSize, setCardSize] = useState({ w: CARD_W, h: 200 });
  const step = steps[i];
  const last = i === steps.length - 1;

  const measure = useCallback(() => {
    setView({ w: window.innerWidth, h: window.innerHeight });
    const el = forced.current ? findTarget(step?.target) : readyTarget(step?.target);
    if (!el) return setRect(null);
    const r = el.getBoundingClientRect();
    setRect({ x: r.left - PAD, y: r.top - PAD, w: r.width + 2 * PAD, h: r.height + 2 * PAD });
  }, [step?.target]);

  const skipStep = useCallback(() => {
    // Skip in the direction we were going.
    const n = i + dir.current;
    if (n >= 0 && n < steps.length) setI(n);
    else onDone(n >= steps.length);
  }, [i, steps.length, onDone]);

  // Go to a step: wait until its element is there, visible and ready (the
  // preview may take a while), scroll it into view - or skip a step whose
  // element isn't on this screen at all.
  useEffect(() => {
    let alive = true;
    setReady(false);
    setWaiting(false);
    setSlow(false);
    forced.current = false;
    (async () => {
      if (!step) return;
      if (step.target) {
        const t0 = performance.now();
        let el: HTMLElement | null = null;
        for (;;) {
          if (!alive) return;
          el = forced.current ? findTarget(step.target) : readyTarget(step.target);
          if (el) break;
          const dt = performance.now() - t0;
          const present = !!findTarget(step.target);
          if ((!present && !pageLoading() && dt > ABSENT_MS) || (forced.current && !present)) {
            skipStep();
            return;
          }
          if (dt > 300) setWaiting(true);
          if (dt > SLOW_MS) setSlow(true);
          await new Promise((r) => setTimeout(r, 150));
        }
        setWaiting(false);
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

  // Follow the element on resize, scroll, theme / design / direction changes,
  // and re-attach when React replaces it (MutationObserver) or it changes size
  // (ResizeObserver).
  useEffect(() => {
    let raf = 0;
    let watched: HTMLElement | null = null;
    const ro = new ResizeObserver(() => on());
    function on() {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => {
        measure();
        const el = findTarget(step?.target);
        if (el !== watched) {
          if (watched) ro.unobserve(watched);
          if (el) ro.observe(el);
          watched = el;
        }
      });
    }
    window.addEventListener("resize", on);
    window.addEventListener("scroll", on, true);
    const mo = new MutationObserver(on);
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "data-design", "dir"] });
    const body = new MutationObserver(on);
    body.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ["data-tour", "data-tour-ready"] });
    const iv = setInterval(on, 500); // layout shifts (images loading)
    on();
    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener("resize", on);
      window.removeEventListener("scroll", on, true);
      mo.disconnect();
      body.disconnect();
      ro.disconnect();
      clearInterval(iv);
    };
  }, [measure, step?.target]);

  useLayoutEffect(() => {
    if (card.current) setCardSize({ w: card.current.offsetWidth, h: card.current.offsetHeight });
  }, [i, ready, confirmSkip, view.w, view.h, waiting, slow]);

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
      if (!ready) {
        // Waiting for the screen: only Esc (skip the tour) does anything.
        if (e.key !== "Escape") return;
        setConfirmSkip(true);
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
  const { w: vw, h: vh } = view;

  // Waiting for a slow part of the screen: no dimming, a small centred card.
  if (waiting && !ready && !confirmSkip) {
    return (
      <div className="tour pointer-events-none fixed inset-0 z-[200] grid place-items-center" role="status" aria-live="polite" data-tour-waiting="true">
        <div ref={card} className="tour-card pointer-events-auto rounded-2xl border border-line bg-panel p-5 text-ink shadow-2xl" style={{ width: Math.min(CARD_W, vw - 24) }}>
          <div className="font-display text-base font-semibold">{step.title}</div>
          <div className="mt-3">
            <GazelleLoader label={t.tour.loading} size={30} />
          </div>
          {slow && (
            <>
              <p className="mt-3 text-sm text-muted">{t.tour.loadingSlow}</p>
              <div className="mt-4 flex flex-wrap items-center gap-2">
                <button className="btn btn-ghost btn-sm" onClick={() => setConfirmSkip(true)}>
                  {t.tour.skip}
                </button>
                <span className="flex-1" />
                <button className="btn btn-sm" onClick={skipStep}>
                  {t.tour.skipStep}
                </button>
                <button
                  className="btn btn-sm btn-primary"
                  onClick={() => {
                    forced.current = true;
                  }}
                >
                  {t.tour.continueAnyway}
                </button>
              </div>
            </>
          )}
        </div>
      </div>
    );
  }

  // ---- card placement: below, above, after, before - whichever fits, then clamp.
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
    <div className="tour fixed inset-0 z-[200]" role="dialog" aria-modal="true" aria-label={step.title} data-tour-step={step.target ?? "welcome"}>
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
        style={{ left: cx, top: cy, width: Math.min(CARD_W, vw - 24), opacity: ready || confirmSkip ? 1 : 0 }}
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
