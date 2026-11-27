import { createContext, useCallback, useContext, useEffect, useState, type ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, type JobInfo, type Settings } from "./api";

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
    <Ctx.Provider value={{ route, go: setRoute, jobs, settings, reloadSettings, jobsVersion }}>{children}</Ctx.Provider>
  );
}

export function useStore(): Store {
  const s = useContext(Ctx);
  if (!s) throw new Error("store missing");
  return s;
}
