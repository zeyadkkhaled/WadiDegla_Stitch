import { useEffect, useState } from "react";
import {
  CircleHelp,
  Home,
  Images,
  Info,
  Lightbulb,
  ListChecks,
  Plus,
  RotateCcw,
  Settings as Cog,
  Sparkles,
} from "lucide-react";
import Tour from "./components/Tour";
import { tourSteps } from "./tours";
import { applyTheme, theme, type Design } from "./theme";
import crest from "../assets/club-crest.png";
import gazelle from "../assets/gazelle-gold-trim.png";
import { t } from "./strings";
import { useStore, type Route } from "./store";
import { api, errText, fmtTime, type CheckItem, type UpdateInfo } from "./api";
import { ProgressBar } from "./components/ui";
import LibraryPage from "./pages/LibraryPage";
import NewMatchPage from "./pages/NewMatchPage";
import MatchPage from "./pages/MatchPage";
import JobsPage from "./pages/JobsPage";
import SettingsPage from "./pages/SettingsPage";
import AboutPage from "./pages/AboutPage";
import HomePage from "./pages/HomePage";
import TipsPage from "./pages/TipsPage";
import UpdateDialog from "./components/UpdateDialog";
import AppPrompts from "./components/AppPrompts";

function NavItem({
  label,
  active,
  onClick,
  badge,
  icon,
  tour,
}: {
  label: string;
  active: boolean;
  onClick: () => void;
  badge?: number;
  icon: React.ReactNode;
  tour?: string;
}) {
  return (
    <button
      data-tour={tour}
      onClick={onClick}
      className={`nav-item flex w-full items-center gap-3 rounded-xl px-3 py-2.5 text-left text-sm font-medium transition ${
        active
          ? "active bg-panel2 text-ink"
          : "text-muted hover:bg-panel2/60 hover:text-ink"
      }`}
    >
      <span className="opacity-90">{icon}</span>
      <span className="flex-1">{label}</span>
      {badge ? (
        <span className="rounded-full bg-accent px-2 text-xs font-semibold text-accent-text">
          {badge}
        </span>
      ) : null}
    </button>
  );
}

export default function App() {
  const {
    route,
    go,
    jobs,
    settings,
    reloadSettings,
    tour,
    startTour,
    endTour,
    resetStepTours,
  } = useStore();
  const [helpOpen, setHelpOpen] = useState(false);
  const [splash, setSplash] = useState(true);
  useEffect(() => {
    const id = setTimeout(() => setSplash(false), 1200);
    return () => clearTimeout(id);
  }, []);

  // Theme + text direction (RTL-ready: Arabic would flip the layout).
  useEffect(() => {
    applyTheme(
      settings?.theme === "light" ? "light" : "dark",
      (settings?.design as Design) ?? "floodlight",
    );
    document.documentElement.dir = settings?.language === "ar" ? "rtl" : "ltr";
  }, [settings?.theme, settings?.language, settings?.design]);

  // First launch: the guided tour after the splash, then the recording tips
  // (a full page of advice reads better than nine more spotlight cards).
  useEffect(() => {
    if (splash || !settings || tour) return;
    if (!(settings.tours_seen ?? []).includes("main")) {
      go({ page: "home" });
      startTour("main");
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [splash, settings?.tours_seen]);
  const tourDone = async () => {
    const wasMain = tour === "main";
    await endTour();
    if (wasMain && settings && !settings.tips_seen) {
      go({ page: "tips" });
      const s = await api.getSettings();
      await api.saveSettings({ ...s, tips_seen: true });
      await reloadSettings();
    }
  };
  const [problems, setProblems] = useState<CheckItem[]>([]);
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  // macOS: app run from Downloads / the disk image (App Translocation) can't update.
  const [moveApp, setMoveApp] = useState<{ needs_move: boolean; app_path: string | null } | null>(null);
  const [moveFailed, setMoveFailed] = useState<string | null>(null);
  useEffect(() => {
    api.installLocation().then(setMoveApp).catch(() => {});
  }, []);
  const active = jobs.filter(
    (j) => j.status === "running" || j.status === "queued",
  ).length;
  // The running job, shown on every page (sync/prepare keeps going while you move around).
  const runningJob = jobs.find((j) => j.status === "running");

  // Startup self-check: show only problems.
  useEffect(() => {
    api
      .selfCheck()
      .then((items) => setProblems(items.filter((i) => i.level !== "ok")))
      .catch(() => {});
  }, []);

  // Check for updates on launch.
  useEffect(() => {
    if (!settings?.check_updates) return;
    api
      .checkUpdate()
      .then((u) => u.available && setUpdate(u))
      .catch(() => {}); // offline is fine
  }, [settings?.check_updates]);

  const is = (p: Route["page"]) => route.page === p;

  return (
    <div className="flex h-full">
      <aside className="sidebar relative z-10 flex w-60 shrink-0 flex-col border-r border-line bg-bg2 p-4">
        <div className="mb-8 flex items-center gap-3 px-1 pt-1">
          <img
            src={crest}
            alt="Wadi Degla SC"
            className="h-11 w-auto drop-shadow"
          />
          <div className="leading-tight">
            <div className="font-display text-[15px] font-semibold">
              {theme.appName}
            </div>
            <div className="text-[11px] text-muted">{theme.club}</div>
          </div>
        </div>
        {/* Secondary here: each screen has its own single primary action. */}
        <button
          className="btn sidebar-new mb-6 w-full py-2.5"
          onClick={() => go({ page: "new" })}
        >
          <Plus size={16} strokeWidth={2.5} className="text-accent" />{" "}
          {t.nav.newMatch}
        </button>
        <nav className="space-y-1">
          <NavItem
            icon={<Home size={18} />}
            label={t.nav.home}
            active={is("home")}
            onClick={() => go({ page: "home" })}
          />
          <NavItem
            tour="nav-library"
            icon={<Images size={18} />}
            label={t.nav.library}
            active={is("library") || is("match")}
            onClick={() => go({ page: "library" })}
          />
          <NavItem
            tour="nav-jobs"
            icon={<ListChecks size={18} />}
            label={t.nav.jobs}
            active={is("jobs")}
            onClick={() => go({ page: "jobs" })}
            badge={active}
          />
          <NavItem
            tour="nav-tips"
            icon={<Lightbulb size={18} />}
            label={t.nav.tips}
            active={is("tips")}
            onClick={() => go({ page: "tips" })}
          />
          <NavItem
            tour="nav-settings"
            icon={<Cog size={18} />}
            label={t.nav.settings}
            active={is("settings")}
            onClick={() => go({ page: "settings" })}
          />
          <NavItem
            icon={<Info size={18} />}
            label={t.nav.about}
            active={is("about")}
            onClick={() => go({ page: "about" })}
          />
          <div className="relative">
            <NavItem
              tour="nav-help"
              icon={<CircleHelp size={18} />}
              label={t.nav.help}
              active={helpOpen}
              onClick={() => setHelpOpen((o) => !o)}
            />
            {helpOpen && (
              <div
                className="absolute bottom-full start-0 z-30 mb-2 w-60 rounded-xl border border-line bg-panel p-1.5 shadow-2xl"
                onMouseLeave={() => setHelpOpen(false)}
              >
                <button
                  className="nav-item flex w-full items-center gap-2 rounded-lg px-3 py-2 text-start text-sm hover:bg-panel2"
                  onClick={() => {
                    setHelpOpen(false);
                    go({ page: "home" });
                    startTour("main");
                  }}
                >
                  <Sparkles size={16} className="text-accent" />{" "}
                  {t.help.takeTour}
                </button>
                <button
                  className="nav-item flex w-full items-center gap-2 rounded-lg px-3 py-2 text-start text-sm hover:bg-panel2"
                  onClick={async () => {
                    setHelpOpen(false);
                    await resetStepTours();
                  }}
                >
                  <RotateCcw size={16} className="text-accent" />{" "}
                  {t.help.showStepTours}
                </button>
                <button
                  className="nav-item flex w-full items-center gap-2 rounded-lg px-3 py-2 text-start text-sm hover:bg-panel2"
                  onClick={() => {
                    setHelpOpen(false);
                    go({ page: "tips" });
                  }}
                >
                  <Lightbulb size={16} className="text-accent" /> {t.nav.tips}
                </button>
              </div>
            )}
          </div>
        </nav>
        {runningJob && !(route.page === "match" && route.id === runningJob.match_id) && (
          <button
            className="mt-4 w-full rounded-lg border border-line p-2 text-left text-xs hover:border-muted"
            onClick={() => go({ page: "match", id: runningJob.match_id })}
          >
            <div className="truncate font-medium">{runningJob.title}</div>
            <div className="mb-1 truncate text-muted">{runningJob.stage}</div>
            <ProgressBar value={runningJob.progress} />
            {runningJob.eta_secs != null && <div className="mt-1 text-muted">{t.prepare.total.replace("{t}", fmtTime(runningJob.eta_secs))}</div>}
          </button>
        )}
        <div className="mt-auto px-1 text-xs text-muted">{theme.tagline}</div>
      </aside>
      <main className="relative flex-1 overflow-auto">
        {moveApp?.needs_move && (
          <div className="m-4 rounded-lg border border-warn/40 bg-warn/10 p-4 text-sm">
            <div className="flex items-center justify-between gap-4">
              <span>{t.mac.moveTitle}</span>
              <div className="flex shrink-0 gap-2">
                <button
                  className="btn btn-sm btn-primary"
                  onClick={() => api.moveToApplications().catch((e) => setMoveFailed(errText(e)))}
                >
                  {t.mac.moveButton}
                </button>
                <button className="btn btn-sm" onClick={() => setMoveApp(null)}>
                  {t.mac.later}
                </button>
              </div>
            </div>
            {moveFailed && (
              <div className="mt-3 text-muted">
                <div className="mb-1">{t.mac.moveFailed} ({moveFailed})</div>
                <ol className="list-decimal space-y-0.5 pl-5">
                  {t.mac.steps.map((x) => (
                    <li key={x}>{x}</li>
                  ))}
                </ol>
              </div>
            )}
          </div>
        )}
        {problems.length > 0 && (
          <div className="border-b border-warn/40 bg-warn/10 px-6 py-3 text-sm">
            {problems.map((p) => (
              <div key={p.name} className="flex gap-2">
                <span
                  className={p.level === "error" ? "text-danger" : "text-warn"}
                >
                  {p.name}:
                </span>
                <span className="text-ink">{p.advice ?? p.detail}</span>
              </div>
            ))}
            <button className="btn btn-sm mt-2" onClick={() => setProblems([])}>
              {t.common.close}
            </button>
          </div>
        )}
        <div className="relative z-[1] mx-auto max-w-[1400px] p-8">
          {route.page === "home" && <HomePage />}
          {route.page === "tips" && <TipsPage />}
          {route.page === "library" && <LibraryPage />}
          {route.page === "new" && <NewMatchPage />}
          {route.page === "match" && (
            <MatchPage id={route.id} initialStep={route.step} />
          )}
          {route.page === "jobs" && <JobsPage />}
          {route.page === "settings" && <SettingsPage />}
          {route.page === "about" && <AboutPage />}
        </div>
      </main>
      {update && !tour && (
        <UpdateDialog info={update} onClose={() => setUpdate(null)} />
      )}
      <AppPrompts />
      {tour && !splash && (
        <Tour key={tour} steps={tourSteps(tour)} onDone={tourDone} />
      )}
      {splash && (
        <div
          className="fixed inset-0 z-[100] flex flex-col items-center justify-center gap-4 overflow-hidden bg-bg"
          onClick={() => setSplash(false)}
        >
          <img src={gazelle} alt="" className="gazelle-watermark" />
          <img
            src={crest}
            alt="Wadi Degla SC"
            className="h-32 w-auto drop-shadow-xl"
          />
          <div className="font-display text-3xl font-semibold">
            {theme.appName}
          </div>
          <div className="text-sm text-muted">{theme.club}</div>
        </div>
      )}
    </div>
  );
}
