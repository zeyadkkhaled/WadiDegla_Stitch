import { useEffect, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { ArrowRight, CheckCircle2, CircleDot, HardDrive, Lightbulb, Plus, RefreshCw } from "lucide-react";
import { api, fmtBytes, fmtTime, type DiskStatus, type MatchProject, type UpdateInfo } from "../api";
import { t } from "../strings";
import { useStore } from "../store";
import { theme } from "../theme";
import { EmptyState } from "../components/ui";
import crest from "../../assets/club-crest.png";
import gazelle from "../../assets/gazelle-gold-trim.png";

/** Where a match stands, for its card. */
export function matchStatus(m: MatchProject): { label: string; done: boolean } {
  if (!m.prepared) return { label: t.home.status.preparing, done: false };
  if (!m.sync) return { label: t.home.status.sync, done: false };
  if (!m.venue_id) return { label: t.home.status.venue, done: false };
  if (m.exports.length) return { label: t.home.status.exported.replace("{n}", String(m.exports.length)), done: true };
  return { label: t.home.status.ready, done: false };
}

function DiskRow({ label, path, free }: { label: string; path: string; free: number | null }) {
  const low = free != null && free < 30e9;
  return (
    <div className="text-sm" title={path}>
      <div className="flex justify-between gap-3">
        <span className="text-muted">{label}</span>
        <span className={`font-medium tabular-nums ${low ? "text-warn" : ""}`}>{free != null ? `${fmtBytes(free)} ${t.home.free}` : "-"}</span>
      </div>
      <div className="truncate text-xs text-muted/80">{path}</div>
    </div>
  );
}

export default function HomePage() {
  const { go, jobsVersion, settings } = useStore();
  const [matches, setMatches] = useState<MatchProject[] | null>(null);
  const [disk, setDisk] = useState<DiskStatus | null>(null);
  const [version, setVersion] = useState<string | null>(null);
  const [update, setUpdate] = useState<UpdateInfo | null | "offline">(null);
  useEffect(() => {
    api.listMatches().then(setMatches).catch(() => setMatches([]));
    api.diskStatus().then(setDisk).catch(() => {});
  }, [jobsVersion]);
  useEffect(() => {
    api.appInfo().then((i) => setVersion(i.version)).catch(() => {});
    if (settings?.check_updates !== false) api.checkUpdate().then(setUpdate).catch(() => setUpdate("offline"));
  }, [settings?.check_updates]);
  const recent = (matches ?? []).slice(0, 6);
  const opponent = (m: MatchProject) => (m.away && m.home ? `${m.home} vs ${m.away}` : m.name);

  return (
    <div className="space-y-8">
      <img src={gazelle} alt="" className="gazelle-watermark" />

      {/* Hero */}
      <div className="card relative overflow-hidden p-8">
        <div className="flex flex-wrap items-center gap-8">
          <img src={crest} alt="Wadi Degla SC" className="h-28 w-auto drop-shadow-xl" />
          <div className="min-w-[260px] flex-1">
            <div className="text-xs font-semibold uppercase tracking-widest text-accent">{theme.club}</div>
            <h1 className="mt-1 text-4xl font-semibold">{theme.appName}</h1>
            <p className="mt-2 max-w-xl text-sm text-muted">{t.home.newHelp}</p>
          </div>
          <button data-tour="home-new-match" className="btn btn-primary px-7 py-4 text-base" onClick={() => go({ page: "new" })}>
            <Plus size={20} strokeWidth={2.5} /> {t.nav.newMatch}
          </button>
        </div>
      </div>

      {/* Recent matches */}
      <div data-tour="home-recent">
        <div className="mb-3 flex items-center justify-between">
          <h2 className="text-lg font-semibold">{t.home.recent}</h2>
          {(matches?.length ?? 0) > recent.length && (
            <button className="btn btn-ghost btn-sm" onClick={() => go({ page: "library" })}>
              {t.home.all} <ArrowRight size={14} />
            </button>
          )}
        </div>
        {matches && recent.length === 0 ? (
          <EmptyState title={t.home.emptyTitle} text={t.home.empty} action={<button className="btn btn-primary" onClick={() => go({ page: "new" })}><Plus size={16} /> {t.nav.newMatch}</button>} />
        ) : (
          <div className="grid grid-cols-2 gap-5 xl:grid-cols-3">
            {recent.map((m) => {
              const len = m.segments.reduce((a, s) => a + (s.end - s.start), 0);
              const st = matchStatus(m);
              return (
                <button key={m.id} className="card group overflow-hidden p-0 text-left hover:border-accent/60" onClick={() => go({ page: "match", id: m.id })}>
                  <div className="relative aspect-[32/9] w-full overflow-hidden bg-black">
                    {m.thumbnail && <img src={convertFileSrc(m.thumbnail)} className="h-full w-full object-cover transition duration-300 group-hover:scale-[1.03]" />}
                    <span className={`chip absolute right-2 top-2 border-transparent backdrop-blur ${st.done ? "bg-success/90 text-white" : "bg-black/60 text-white"}`}>
                      {st.done ? <CheckCircle2 size={12} /> : <CircleDot size={12} />} {st.label}
                    </span>
                  </div>
                  <div className="p-4">
                    <div className="truncate font-display text-base font-semibold">{opponent(m)}</div>
                    <div className="mt-0.5 text-xs text-muted">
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

      {/* Status row */}
      <div className="grid grid-cols-1 gap-5 lg:grid-cols-3">
        <div className="card space-y-3" data-tour="home-disk">
          <div className="flex items-center gap-2 font-semibold">
            <HardDrive size={18} className="text-accent" /> {t.home.disk}
          </div>
          {disk && (
            <>
              <DiskRow label={t.home.videos} path={disk.output_dir} free={disk.output_free} />
              <DiskRow label={t.home.working} path={disk.library_dir} free={disk.library_free} />
              {disk.work_bytes > 1e9 && (
                <button className="text-xs text-accent hover:underline" onClick={() => go({ page: "library" })}>
                  {t.home.workUsed.replace("{size}", fmtBytes(disk.work_bytes))}
                </button>
              )}
            </>
          )}
        </div>
        <div className="card space-y-2" data-tour="home-updates">
          <div className="flex items-center gap-2 font-semibold">
            <RefreshCw size={18} className="text-accent" /> {t.home.updates}
          </div>
          <div className="text-sm text-muted">{t.home.version.replace("{v}", version ?? "-")}</div>
          <div className="text-sm">
            {update === null
              ? t.home.checking
              : update === "offline"
                ? t.home.offline
                : update.available
                  ? t.home.updateAvailable.replace("{v}", update.version ?? "")
                  : t.home.upToDate}
          </div>
        </div>
        <div className="card flex flex-col justify-between gap-3">
          <div>
            <div className="flex items-center gap-2 font-semibold">
              <Lightbulb size={18} className="text-accent" /> {t.tips.title}
            </div>
            <div className="mt-1 text-sm text-muted">{t.home.tipsHelp}</div>
          </div>
          <button className="btn self-start" onClick={() => go({ page: "tips" })}>
            {t.tips.open}
          </button>
        </div>
      </div>
    </div>
  );
}
