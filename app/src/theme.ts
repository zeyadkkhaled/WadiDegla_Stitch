// Branding lives here and only here. Change the name, the accent colour and
// the logo text, rebuild, done.

export const theme = {
  appName: "Panorama Studio",
  tagline: "Two phones in, one full pitch out.",
  // One accent colour drives buttons, highlights and progress bars.
  accent: "#22c55e",
  accentText: "#04130a",
  // Dark neutral palette.
  bg: "#0b0f14",
  panel: "#121820",
  panel2: "#1a222d",
  border: "#253041",
  text: "#e6edf3",
  muted: "#8b98a8",
  danger: "#ef4444",
  warn: "#f59e0b",
  // Short logo text shown in the sidebar.
  logo: "PS",
};

/** Push the theme into CSS variables used by index.css / Tailwind. */
export function applyTheme() {
  const r = document.documentElement.style;
  r.setProperty("--accent", theme.accent);
  r.setProperty("--accent-text", theme.accentText);
  r.setProperty("--bg", theme.bg);
  r.setProperty("--panel", theme.panel);
  r.setProperty("--panel2", theme.panel2);
  r.setProperty("--border", theme.border);
  r.setProperty("--text", theme.text);
  r.setProperty("--muted", theme.muted);
  r.setProperty("--danger", theme.danger);
  r.setProperty("--warn", theme.warn);
  document.title = theme.appName;
}
