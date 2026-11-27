// Branding lives here and only here. Change the name, the accent colour and
// the logo, rebuild, done.
//
// Club yellow: #E6E23C = median of ~3,900 yellow pixels sampled from the Wadi
// Degla advertising boards in the full-match footage (docs/quality/
// full_v02_standard_hevc.jpg, rows 50-62 %). The match clock uses the same value
// (core-ext/src/clock.rs).

type Palette = {
  accent: string;
  accentText: string;
  bg: string;
  panel: string;
  panel2: string;
  border: string;
  text: string;
  muted: string;
  danger: string;
  warn: string;
};

const dark: Palette = {
  accent: "#E6E23C",
  accentText: "#0e0e0e",
  bg: "#0b0b0b",
  panel: "#151515",
  panel2: "#1f1f1f",
  border: "#2e2e2e",
  text: "#f2f2f2",
  muted: "#9a9a9a",
  danger: "#ef4444",
  warn: "#f59e0b",
};

const light: Palette = {
  // Darker yellow-olive accent so text on white keeps enough contrast;
  // buttons still use the club yellow fill.
  accent: "#E6E23C",
  accentText: "#0e0e0e",
  bg: "#f5f5f2",
  panel: "#ffffff",
  panel2: "#ecebe4",
  border: "#d6d4c8",
  text: "#151515",
  muted: "#5f5f5a",
  danger: "#c62828",
  warn: "#b45309",
};

export const theme = {
  appName: "Panorama Studio",
  club: "for Wadi Degla SC",
  tagline: "Two phones in, one full pitch out.",
  // Short logo text (fallback when the logo image is missing).
  logo: "PS",
  ...dark,
};

/** Push the palette into CSS variables used by index.css / Tailwind. */
export function applyTheme(mode: "dark" | "light" = "dark") {
  const p = mode === "light" ? light : dark;
  const r = document.documentElement.style;
  r.setProperty("--accent", p.accent);
  r.setProperty("--accent-text", p.accentText);
  r.setProperty("--bg", p.bg);
  r.setProperty("--panel", p.panel);
  r.setProperty("--panel2", p.panel2);
  r.setProperty("--border", p.border);
  r.setProperty("--text", p.text);
  r.setProperty("--muted", p.muted);
  r.setProperty("--danger", p.danger);
  r.setProperty("--warn", p.warn);
  // Links / highlights on light backgrounds: a darker shade of the club yellow.
  r.setProperty("--accent-ink", mode === "light" ? "#7a7600" : p.accent);
  document.documentElement.dataset.theme = mode;
  document.title = theme.appName;
}
