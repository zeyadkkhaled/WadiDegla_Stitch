import { createContext, useCallback, useContext, useEffect, useState, type ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, type JobInfo, type Settings } from "./api";
import { STEP_TOURS, type TourName } from "./tours";

export type Route =
  | { page: "home" }
  | { page: "tips" }
  | { page: "library" }
  | { page: "new" }
  | { page: "match"; id: string; step?: number }
  | { page: "jobs" }
  | { page: "settings" }
  | { page: "about" };

type Store = {
  route: Route;
  go: (r: Route) => void;
  jobs: JobInfo[];
  settings: Settings | null;
  reloadSettings: () => Promise<void>;
  /** Bumps when any job finishes, so pages can reload their data. */
  jobsVersion: number;
  /** Guided tour running now. */
  tour: TourName | null;
  startTour: (name: TourName) => void;
  /** Tour finished or skipped: remember it. */
  endTour: () => Promise<void>;
  /** Start a step tour the first time its screen is shown. */
  maybeStepTour: (name: TourName) => void;
  /** Let the step tours show again. */
  resetStepTours: () => Promise<void>;
};

const Ctx = createContext<Store | null>(null);

export function StoreProvider({ children }: { children: ReactNode }) {
  const [route, setRoute] = useState<Route>({ page: "home" });
  const [jobs, setJobs] = useState<JobInfo[]>([]);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [jobsVersion, setJobsVersion] = useState(0);

  const reloadSettings = useCallback(async () => {
    setSettings(await api.getSettings());
  }, []);
  const [tour, setTour] = useState<TourName | null>(null);
  const startTour = useCallback((name: TourName) => setTour(name), []);
  const markSeen = useCallback(async (names: string[], add: boolean) => {
    const s = await api.getSettings();
    const seen = new Set(s.tours_seen ?? []);
    names.forEach((n) => (add ? seen.add(n) : seen.delete(n)));
    await api.saveSettings({ ...s, tours_seen: [...seen] });
    setSettings(await api.getSettings());
  }, []);
  const endTour = useCallback(async () => {
    const name = tour;
    setTour(null);
    if (name) await markSeen([name], true);
  }, [tour, markSeen]);
  const maybeStepTour = useCallback(
    (name: TourName) => {
      if (!settings || tour) return;
      if (!(settings.tours_seen ?? []).includes("main")) return; // the main tour comes first
      if ((settings.tours_seen ?? []).includes(name)) return;
      setTour(name);
    },
    [settings, tour],
  );
  const resetStepTours = useCallback(() => markSeen(STEP_TOURS, false), [markSeen]);

  useEffect(() => {
    reloadSettings();
    api.listJobs().then(setJobs);
    const un = listen<JobInfo>("job-update", (e) => {
      const j = e.payload;
      setJobs((prev) => {
        const i = prev.findIndex((p) => p.id === j.id);
        if (i < 0) return [...prev, j];
        const next = prev.slice();
        next[i] = j;
        return next;
      });
      if (j.status === "done" || j.status === "failed" || j.status === "cancelled") setJobsVersion((v) => v + 1);
    });
    return () => {
      un.then((f) => f());
    };
  }, [reloadSettings]);

  return (
    <Ctx.Provider value={{ route, go: setRoute, jobs, settings, reloadSettings, jobsVersion, tour, startTour, endTour, maybeStepTour, resetStepTours }}>
      {children}
    </Ctx.Provider>
  );
}

export function useStore(): Store {
  const s = useContext(Ctx);
  if (!s) throw new Error("store missing");
  return s;
}

/** Show a step tour the first time this screen is reached (once the main tour was seen). */
export function useStepTour(name: TourName, enabled = true) {
  const { maybeStepTour } = useStore();
  useEffect(() => {
    if (!enabled) return;
    const h = setTimeout(() => maybeStepTour(name), 800);
    return () => clearTimeout(h);
  }, [maybeStepTour, name, enabled]);
}
