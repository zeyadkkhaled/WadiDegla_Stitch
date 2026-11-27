// Minimal Chrome DevTools Protocol driver for the running app (WebView2).
// Start the app with WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222
// then:  node app/e2e/cdp.mjs <command> [args]
//   eval "<js expression>"         evaluate in the page (awaits promises), print JSON
//   shot <file.png> [w h]          screenshot of the window (optionally at an emulated size)
//   click "<button text>"          click the first visible button containing the text
//   invoke <cmd> '<json args>'     call a Tauri command, print JSON result
//   size <w> <h>                   emulate a window size (0 0 resets)
//   drag x1,y1 x2,y2 [mods]        mouse drag (CSS px; mods 1 Alt, 2 Ctrl, 8 Shift)
//   key <key> [mods]               key press, e.g. "key z 2" = Ctrl+Z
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
    // shot <file> [w h]: optional emulated window size (CSS px) for this capture
    // (emulation only lasts as long as the DevTools session, so it is set here).
    const w = Number(a2 || 0);
    const h = Number(process.argv[5] || 0);
    if (w > 0 && h > 0) {
      await c.send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false });
      await new Promise((r) => setTimeout(r, 1200));
    }
    const r = await c.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(a1, Buffer.from(r.data, "base64"));
    console.log("saved", a1);
  } else if (cmd === "size") {
    // Emulate a window size (CSS px), e.g. size 1366 768; "size 0 0" resets.
    const [w, h] = [Number(a1), Number(a2)];
    if (w > 0) await c.send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false });
    else await c.send("Emulation.clearDeviceMetricsOverride");
    console.log("size", w, h);
  } else if (cmd === "drag") {
    // drag x1,y1 x2,y2 [modifiers bitmask: 1 Alt, 2 Ctrl, 8 Shift] - CSS px
    const [x1, y1] = a1.split(",").map(Number);
    const [x2, y2] = a2.split(",").map(Number);
    const modifiers = Number(process.argv[5] || 0);
    const ev = (type, x, y) => c.send("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mouseReleased" ? 0 : 1, clickCount: 1, modifiers });
    await ev("mouseMoved", x1, y1);
    await ev("mousePressed", x1, y1);
    for (let i = 1; i <= 8; i++) await ev("mouseMoved", x1 + ((x2 - x1) * i) / 8, y1 + ((y2 - y1) * i) / 8);
    await ev("mouseReleased", x2, y2);
    console.log("dragged");
  } else if (cmd === "key") {
    // key <key> [modifiers]  e.g. key z 2  (Ctrl+Z), key Delete
    const modifiers = Number(a2 || 0);
    const code = a1.length === 1 ? "Key" + a1.toUpperCase() : a1;
    for (const type of ["keyDown", "keyUp"]) {
      await c.send("Input.dispatchKeyEvent", { type, key: a1, code, modifiers, windowsVirtualKeyCode: a1.length === 1 ? a1.toUpperCase().charCodeAt(0) : { Delete: 46, Backspace: 8, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40 }[a1] });
    }
    console.log("key", a1, modifiers);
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
