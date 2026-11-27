// Minimal Chrome DevTools Protocol driver for the running app (WebView2).
// Start the app with WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222
// then:  node app/e2e/cdp.mjs <command> [args]
//   eval "<js expression>"         evaluate in the page (awaits promises), print JSON
//   shot <file.png>                screenshot of the window
//   click "<button text>"          click the first visible button containing the text
//   invoke <cmd> '<json args>'     call a Tauri command, print JSON result
//   size <w> <h>                   emulate a window size (0 0 resets)
import { writeFileSync } from "node:fs";

const port = process.env.CDP_PORT || 9222;

async function connect() {
  const list = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
  const page = list.find((p) => p.type === "page");
  if (!page) throw new Error("no page target");
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r, j) => {
    ws.onopen = r;
    ws.onerror = j;
  });
  let id = 0;
  const pending = new Map();
  ws.onmessage = (ev) => {
    const m = JSON.parse(ev.data);
    if (m.id && pending.has(m.id)) {
      pending.get(m.id)(m);
      pending.delete(m.id);
    }
  };
  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const i = ++id;
      pending.set(i, (m) => (m.error ? reject(new Error(JSON.stringify(m.error))) : resolve(m.result)));
      ws.send(JSON.stringify({ id: i, method, params }));
    });
  return { send, close: () => ws.close() };
}

async function evaluate(c, expr) {
  const r = await c.send("Runtime.evaluate", { expression: expr, awaitPromise: true, returnByValue: true });
  if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
  return r.result.value;
}

const [cmd, a1, a2] = process.argv.slice(2);
const c = await connect();
try {
  if (cmd === "eval") {
    console.log(JSON.stringify(await evaluate(c, a1), null, 2));
  } else if (cmd === "shot") {
    const r = await c.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(a1, Buffer.from(r.data, "base64"));
    console.log("saved", a1);
  } else if (cmd === "size") {
    // Emulate a window size (CSS px), e.g. size 1366 768; "size 0 0" resets.
    const [w, h] = [Number(a1), Number(a2)];
    if (w > 0) await c.send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false });
    else await c.send("Emulation.clearDeviceMetricsOverride");
    console.log("size", w, h);
  } else if (cmd === "click") {
    const ok = await evaluate(
      c,
      `(() => { const b = [...document.querySelectorAll('button')].find(b => b.offsetParent && !b.disabled && b.innerText.includes(${JSON.stringify(a1)})); if (!b) return false; b.click(); return true; })()`,
    );
    console.log(ok ? "clicked" : "NOT FOUND", a1);
    if (!ok) process.exitCode = 1;
  } else if (cmd === "invoke") {
    const v = await evaluate(c, `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(a1)}, ${a2 || "{}"})`);
    console.log(JSON.stringify(v, null, 2));
  } else {
    console.error("usage: cdp.mjs eval|shot|click|invoke ...");
    process.exitCode = 2;
  }
} finally {
  c.close();
}
