import { useEffect, useState } from "react";
import { theme } from "./theme";
import { t } from "./strings";
import { useStore, type Route } from "./store";
import { api, type CheckItem, type UpdateInfo } from "./api";
import LibraryPage from "./pages/LibraryPage";
import NewMatchPage from "./pages/NewMatchPage";
import MatchPage from "./pages/MatchPage";
import JobsPage from "./pages/JobsPage";
import SettingsPage from "./pages/SettingsPage";
import AboutPage from "./pages/AboutPage";
import UpdateDialog from "./components/UpdateDialog";

function NavItem({ label, active, onClick, badge }: { label: string; active: boolean; onClick: () => void; badge?: number }) {
  return (
    <button
      onClick={onClick}
      className={`flex w-full items-center justify-between rounded-lg px-3 py-2 text-left text-sm transition ${
        active ? "bg-panel2 text-ink" : "text-muted hover:bg-panel2/60 hover:text-ink"
      }`}
    >
      <span>{label}</span>
      {badge ? <span className="rounded-full bg-accent px-2 text-xs font-semibold text-accent-text">{badge}</span> : null}
    </button>
  );
}

export default function App() {
  const { route, go, jobs, settings } = useStore();
  const [problems, setProblems] = useState<CheckItem[]>([]);
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const active = jobs.filter((j) => j.status === "running" || j.status === "queued").length;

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
      <aside className="flex w-56 shrink-0 flex-col border-r border-line bg-panel p-3">
        <div className="mb-6 flex items-center gap-2 px-2 pt-2">
          <div className="flex h-9 w-9 items-center justify-center rounded-lg bg-accent font-bold text-accent-text">{theme.logo}</div>
          <div className="text-sm font-semibold leading-tight">{theme.appName}</div>
        </div>
        <button className="btn btn-primary mb-4 w-full" onClick={() => go({ page: "new" })}>
          + {t.nav.newMatch}
        </button>
        <nav className="space-y-1">
          <NavItem label={t.nav.library} active={is("library") || is("match")} onClick={() => go({ page: "library" })} />
          <NavItem label={t.nav.jobs} active={is("jobs")} onClick={() => go({ page: "jobs" })} badge={active} />
          <NavItem label={t.nav.settings} active={is("settings")} onClick={() => go({ page: "settings" })} />
          <NavItem label={t.nav.about} active={is("about")} onClick={() => go({ page: "about" })} />
        </nav>
        <div className="mt-auto px-2 text-xs text-muted">{theme.tagline}</div>
      </aside>
      <main className="flex-1 overflow-auto">
        {problems.length > 0 && (
          <div className="border-b border-warn/40 bg-warn/10 px-6 py-3 text-sm">
            {problems.map((p) => (
              <div key={p.name} className="flex gap-2">
                <span className={p.level === "error" ? "text-danger" : "text-warn"}>{p.name}:</span>
                <span className="text-ink">{p.advice ?? p.detail}</span>
              </div>
            ))}
            <button className="btn btn-sm mt-2" onClick={() => setProblems([])}>
              {t.common.close}
            </button>
          </div>
        )}
        <div className="mx-auto max-w-6xl p-6">
          {route.page === "library" && <LibraryPage />}
          {route.page === "new" && <NewMatchPage />}
          {route.page === "match" && <MatchPage id={route.id} initialStep={route.step} />}
          {route.page === "jobs" && <JobsPage />}
          {route.page === "settings" && <SettingsPage />}
          {route.page === "about" && <AboutPage />}
        </div>
      </main>
      {update && <UpdateDialog info={update} onClose={() => setUpdate(null)} />}
    </div>
  );
}
