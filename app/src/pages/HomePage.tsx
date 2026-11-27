import { useEffect, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { api, fmtBytes, fmtTime, type DiskStatus, type MatchProject } from "../api";
import { t } from "../strings";
import { useStore } from "../store";
import { theme } from "../theme";
import clubLogo from "../../assets/club-logo.svg";

function DiskBar({ label, path, free }: { label: string; path: string; free: number | null }) {
  const low = free != null && free < 30e9;
  return (
    <div className="text-sm" title={path}>
      <div className="flex justify-between">
        <span className="text-muted">{label}</span>
        <span className={low ? "text-warn" : ""}>{free != null ? `${fmtBytes(free)} ${t.home.free}` : "-"}</span>
      </div>
      <div className="truncate text-xs text-muted">{path}</div>
    </div>
  );
}

export default function HomePage() {
  const { go, jobsVersion } = useStore();
  const [matches, setMatches] = useState<MatchProject[]>([]);
  const [disk, setDisk] = useState<DiskStatus | null>(null);
  useEffect(() => {
    api.listMatches().then(setMatches).catch(() => {});
    api.diskStatus().then(setDisk).catch(() => {});
  }, [jobsVersion]);
  const recent = matches.slice(0, 4);

  return (
    <div className="space-y-6">
      <div className="flex items-center gap-4">
        <img src={clubLogo} alt="" className="h-16 w-16" />
        <div>
          <h1 className="text-3xl font-semibold">{theme.appName}</h1>
          <div className="text-sm text-muted">{theme.club}</div>
        </div>
      </div>

      <div className="grid grid-cols-1 gap-4 lg:grid-cols-3">
        <button
          className="card flex flex-col items-start justify-center gap-2 border-accent bg-accent/10 text-left transition hover:bg-accent/20 lg:col-span-2"
          onClick={() => go({ page: "new" })}
        >
          <span className="text-2xl font-semibold">+ {t.nav.newMatch}</span>
          <span className="text-sm text-muted">{t.home.newHelp}</span>
        </button>
        <div className="card space-y-3">
          <div className="font-semibold">{t.home.disk}</div>
          {disk && (
            <>
              <DiskBar label={t.home.videos} path={disk.output_dir} free={disk.output_free} />
              <DiskBar label={t.home.working} path={disk.library_dir} free={disk.library_free} />
              {disk.work_bytes > 1e9 && (
                <button className="text-xs text-accent hover:underline" onClick={() => go({ page: "library" })}>
                  {t.home.workUsed.replace("{size}", fmtBytes(disk.work_bytes))}
                </button>
              )}
            </>
          )}
        </div>
      </div>

      <div>
        <div className="mb-2 flex items-center justify-between">
          <h2 className="font-semibold">{t.home.recent}</h2>
          {matches.length > recent.length && (
            <button className="text-sm text-accent hover:underline" onClick={() => go({ page: "library" })}>
              {t.home.all}
            </button>
          )}
        </div>
        {recent.length === 0 ? (
          <div className="card text-sm text-muted">{t.home.empty}</div>
        ) : (
          <div className="grid grid-cols-2 gap-4 xl:grid-cols-4">
            {recent.map((m) => {
              const len = m.segments.reduce((a, s) => a + (s.end - s.start), 0);
              return (
                <button key={m.id} className="card p-0 text-left transition hover:border-accent" onClick={() => go({ page: "match", id: m.id })}>
                  <div className="aspect-[32/9] w-full overflow-hidden rounded-t-xl bg-black">
                    {m.thumbnail && <img src={convertFileSrc(m.thumbnail)} className="h-full w-full object-cover" />}
                  </div>
                  <div className="p-3">
                    <div className="truncate font-medium">{m.name}</div>
                    <div className="text-xs text-muted">
                      {m.date}
                      {len ? ` · ${fmtTime(len)}` : ""}
                    </div>
                  </div>
                </button>
              );
            })}
          </div>
        )}
      </div>

      <div className="card flex items-center justify-between gap-4">
        <div>
          <div className="font-semibold">{t.tips.title}</div>
          <div className="text-sm text-muted">{t.home.tipsHelp}</div>
        </div>
        <button className="btn" onClick={() => go({ page: "tips" })}>
          {t.tips.open}
        </button>
      </div>
    </div>
  );
}
