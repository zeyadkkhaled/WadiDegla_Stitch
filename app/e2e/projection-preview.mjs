// End-to-end check: every projection / mode change updates the framing
// preview, quickly. Run against a test copy of the app on the framing screen
// (Venue step of a calibrated match), started with CDP enabled:
//   CDP_PORT=9333 node app/e2e/projection-preview.mjs
// Exits 1 if a change did not change the preview picture within the limit.
const port = process.env.CDP_PORT || 9222;
const LIMIT_MS = Number(process.env.LIMIT_MS || 3000);

const list = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
const page = list.find((p) => p.type === "page");
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r, j) => ((ws.onopen = r), (ws.onerror = j)));
let id = 0;
const pending = new Map();
ws.onmessage = (ev) => {
  const m = JSON.parse(ev.data);
  if (m.id && pending.has(m.id)) pending.get(m.id)(m), pending.delete(m.id);
};
const evaluate = (expr) =>
  new Promise((resolve, reject) => {
    const i = ++id;
    pending.set(i, (m) => (m.error || m.result.exceptionDetails ? reject(new Error(JSON.stringify(m.error || m.result.exceptionDetails))) : resolve(m.result.result.value)));
    ws.send(JSON.stringify({ id: i, method: "Runtime.evaluate", params: { expression: expr, awaitPromise: true, returnByValue: true } }));
  });

// In the page: click a control, then wait until the preview picture changed
// and the "Updating preview..." badge is gone.
const step = (selector) => `(async () => {
  // The main preview: the container whose picture is its direct child.
  const box = () => [...document.querySelectorAll('div[data-tour-ready]')].find(d => d.querySelector(':scope > img'));
  const src = () => box()?.querySelector(':scope > img')?.src ?? null;
  const before = src();
  const el = document.querySelector(${JSON.stringify(selector)});
  if (!el) return { selector: ${JSON.stringify(selector)}, error: "control not found" };
  if (el.disabled) return { selector: ${JSON.stringify(selector)}, error: "control disabled", title: el.title };
  const wasActive = el.classList.contains('btn-primary');
  const t0 = performance.now();
  el.click();
  let changedAt = null;
  for (;;) {
    await new Promise(r => setTimeout(r, 25));
    const dt = performance.now() - t0;
    if (changedAt === null && src() !== before) changedAt = dt;
    if (changedAt !== null && !box()?.hasAttribute('data-preview-busy')) break;
    if (dt > (wasActive ? 1500 : ${LIMIT_MS} + 7000)) break;
  }
  return {
    selector: ${JSON.stringify(selector)},
    wasActive,
    changed: changedAt !== null,
    ms: changedAt === null ? null : Math.round(changedAt),
    alert: document.querySelector('[data-alert]')?.getAttribute('data-alert') ?? null,
    adjust: document.querySelector('[data-adjust]')?.getAttribute('data-adjust') ?? null,
  };
})()`;

const plan = [
  '[data-mode="fit_pitch"]',
  '[data-projection="panini"]',
  '[data-projection="curved"]',
  '[data-projection="auto"]',
  '[data-mode="no_empty"]',
  '[data-projection="curved"]',
  '[data-projection="flat"]',
  '[data-mode="manual"]',
  '[data-projection="curved"]',
  '[data-projection="panini"]',
  '[data-mode="fit_pitch"]',
];
let ok = true;
for (const sel of plan) {
  const r = await evaluate(step(sel));
  // Clicking what is already chosen, or switching to Manual (which keeps the
  // current picture to adjust by hand), may legitimately change nothing.
  const same = r.wasActive || sel === '[data-mode="manual"]';
  const pass = !r.error && (r.changed ? r.ms <= LIMIT_MS : same);
  ok = ok && pass;
  console.log(`${pass ? "PASS" : "FAIL"} ${sel}: ${JSON.stringify(r)}`);
  await new Promise((res) => setTimeout(res, 300));
}
ws.close();
console.log(ok ? "all changes updated the preview" : "some changes did not update the preview");
process.exit(ok ? 0 : 1);
