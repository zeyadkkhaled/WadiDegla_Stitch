// Branding lives here and only here.
//
// Wadi Degla colours sampled from the official crest (app/assets/club-crest.png):
//   yellow #FAD900, near-black #100F08.
// (v0.2 used #E6E23C, sampled from the advertising boards in the footage.)
//
// Contrast (WCAG AA): text on yellow is always near-black; yellow is never used
// for text on light backgrounds - `--accent-ink` (#6B5A00, 6.9:1 on white) is.

/** Yellow scale derived from #FAD900 (500). */
export const yellow = {
  50: "#FFFBE0",
  100: "#FFF5B3",
  200: "#FFEC80",
  300: "#FFE34D",
  400: "#FDDC26",
  500: "#FAD900",
  600: "#D9BB00",
  700: "#A88F00",
  800: "#6B5A00",
  900: "#3F3500",
};

/** Warm neutrals around the crest's near-black #100F08. */
export const neutral = {
  950: "#0B0A06",
  900: "#100F08",
  850: "#16150F",
  800: "#1C1B15",
  750: "#23221B",
  700: "#2C2B23",
  600: "#3D3B32",
  500: "#5E5B50",
  400: "#8C887C",
  300: "#B7B3A6",
  200: "#D9D6CB",
  100: "#ECEAE2",
  50: "#F7F6F1",
  0: "#FFFFFF",
};

/** Semantic colours that sit well next to yellow (no yellow-ish warning). */
export const semantic = {
  success: "#2FBF71",
  warning: "#F08A24",
  error: "#E5484D",
  info: "#3B9EFF",
};

type Palette = {
  accent: string;
  accentText: string;
  accentInk: string;
  bg: string;
  bg2: string;
  panel: string;
  panel2: string;
  border: string;
  text: string;
  muted: string;
  danger: string;
  warn: string;
  success: string;
  shadow: string;
};

const dark: Palette = {
  accent: yellow[500],
  accentText: neutral[900],
  accentInk: yellow[400],
  bg: neutral[950],
  bg2: neutral[850],
  panel: neutral[800],
  panel2: neutral[750],
  border: "rgba(255,255,255,0.08)",
  text: neutral[50],
  muted: neutral[400],
  danger: semantic.error,
  warn: semantic.warning,
  success: semantic.success,
  shadow: "0 1px 2px rgba(0,0,0,0.4), 0 8px 24px rgba(0,0,0,0.25)",
};

const light: Palette = {
  accent: yellow[500],
  accentText: neutral[900],
  accentInk: yellow[800],
  bg: neutral[50],
  bg2: neutral[100],
  panel: neutral[0],
  panel2: neutral[100],
  border: "rgba(16,15,8,0.10)",
  text: neutral[900],
  muted: neutral[500],
  danger: "#C62828",
  warn: "#B45309",
  success: "#15803D",
  shadow: "0 1px 2px rgba(16,15,8,0.06), 0 8px 24px rgba(16,15,8,0.08)",
};

/** The three visual directions (see docs/design/options). */
export type Design = "floodlight" | "matchday" | "pitchside";
export const DESIGNS: Design[] = ["floodlight", "matchday", "pitchside"];

export const theme = {
  appName: "Panorama Studio",
  club: "for Wadi Degla SC",
  tagline: "Two phones in, one full pitch out.",
  logo: "PS",
  ...dark,
};

/** Push palette + design into CSS variables / data attributes. */
export function applyTheme(mode: "dark" | "light" = "dark", design: Design = "floodlight") {
  const p = mode === "light" ? light : dark;
  const r = document.documentElement.style;
  r.setProperty("--accent", p.accent);
  r.setProperty("--accent-text", p.accentText);
  r.setProperty("--accent-ink", p.accentInk);
  r.setProperty("--bg", p.bg);
  r.setProperty("--bg2", p.bg2);
  r.setProperty("--panel", p.panel);
  r.setProperty("--panel2", p.panel2);
  r.setProperty("--border", p.border);
  r.setProperty("--text", p.text);
  r.setProperty("--muted", p.muted);
  r.setProperty("--danger", p.danger);
  r.setProperty("--warn", p.warn);
  r.setProperty("--success", p.success);
  r.setProperty("--shadow", p.shadow);
  document.documentElement.dataset.theme = mode;
  document.documentElement.dataset.design = design;
  document.title = theme.appName;
}
