import { useEffect, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { api, errText, fmtBytes, fmtTime, type MatchProject } from "../api";
import { t } from "../strings";
import { useStore } from "../store";
import { EmptyState, ErrorBox } from "../components/ui";
import { matchStatus } from "./HomePage";

export default function LibraryPage() {
  const { go, jobsVersion } = useStore();
  const [matches, setMatches] = useState<MatchProject[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<MatchProject | null>(null);
  const [alsoExports, setAlsoExports] = useState(false);
  const [space, setSpace] = useState<Record<string, { work_bytes: number; export_bytes: number }>>({});
  const [cleaning, setCleaning] = useState<string | null>(null);

  const load = () =>
    api
      .listMatches()
      .then(async (ms) => {
        setMatches(ms);
        const entries = await Promise.all(ms.map(async (m) => [m.id, await api.matchSpace(m.id).catch(() => ({ work_bytes: 0, export_bytes: 0 }))] as const));
        setSpace(Object.fromEntries(entries));
      })
      .catch((e) => setError(errText(e)));
  const totalWork = Object.values(space).reduce((a, s) => a + s.work_bytes, 0);
  useEffect(() => {
    load();
  }, [jobsVersion]);

  return (
    <div className="space-y-5">
      <div className="flex items-baseline justify-between">
        <h1 className="text-3xl font-semibold">{t.library.title}</h1>
        {totalWork > 0 && <span className="text-sm text-muted">{t.library.workTotal.replace("{size}", fmtBytes(totalWork))}</span>}
      </div>
      {error && <ErrorBox message={error} onClose={() => setError(null)} />}
      {matches && matches.length === 0 && (
        <EmptyState
          title={t.home.emptyTitle}
          text={t.library.empty}
          action={
            <button className="btn btn-primary" onClick={() => go({ page: "new" })}>
              + {t.nav.newMatch}
            </button>
          }
        />
      )}
      <div className="grid grid-cols-2 gap-5 xl:grid-cols-3">
        {matches?.map((m) => {
          const len = m.segments.reduce((a, s) => a + (s.end - s.start), 0);
          return (
            <div key={m.id} className="card flex flex-col p-0">
              <button className="relative aspect-[32/9] w-full overflow-hidden rounded-t-2xl bg-black" onClick={() => go({ page: "match", id: m.id })}>
                {m.thumbnail ? <img src={convertFileSrc(m.thumbnail)} className="h-full w-full object-cover" /> : null}
                <span className="chip absolute right-2 top-2 border-transparent bg-black/60 text-white backdrop-blur">{matchStatus(m).label}</span>
              </button>
              <div className="flex flex-1 flex-col p-4">
                <div className="font-display text-base font-semibold">{m.name}</div>
                <div className="text-xs text-muted">
                  {m.date}
                  {len ? ` · ${fmtTime(len)}` : ""} · {m.exports.length} export(s)
                </div>
                {space[m.id] && (
                  <div className="mt-1 flex items-center gap-2 text-xs text-muted" title={t.library.spaceHelp}>
                    <span>
                      {t.library.working} {fmtBytes(space[m.id].work_bytes)} · {t.library.videos} {fmtBytes(space[m.id].export_bytes)}
                    </span>
                    {space[m.id].work_bytes > 50e6 && (
                      <button
                        className="btn btn-sm ml-auto"
                        disabled={cleaning === m.id}
                        title={t.library.cleanHelp}
                        onClick={async () => {
                          setCleaning(m.id);
                          try {
                            await api.cleanMatch(m.id);
                          } catch (e) {
                            setError(errText(e));
                          }
                          setCleaning(null);
                          load();
                        }}
                      >
                        {t.library.clean}
                      </button>
                    )}
                  </div>
                )}
                <div className="mt-3 flex gap-2">
                  <button className="btn btn-sm btn-primary" onClick={() => go({ page: "match", id: m.id })}>
                    {t.library.open}
                  </button>
                  <button className="btn btn-sm" disabled={!m.venue_id} onClick={() => go({ page: "match", id: m.id, step: 4 })}>
                    {t.library.reexport}
                  </button>
                  <button className="btn btn-sm ml-auto" onClick={() => setConfirm(m)}>
                    {t.library.delete}
                  </button>
                </div>
              </div>
            </div>
          );
        })}
      </div>
      {confirm && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60">
          <div className="card w-[460px]">
            <h2 className="mb-2 font-semibold">{confirm.name}</h2>
            <p className="text-sm text-muted">{t.library.confirmDelete}</p>
            <label className="mt-3 flex items-center gap-2 text-sm">
              <input type="checkbox" checked={alsoExports} onChange={(e) => setAlsoExports(e.target.checked)} /> {t.library.alsoExports}
            </label>
            <div className="mt-4 flex justify-end gap-2">
              <button className="btn" onClick={() => setConfirm(null)}>
                {t.common.back}
              </button>
              <button
                className="btn btn-danger"
                onClick={async () => {
                  try {
                    await api.deleteMatch(confirm.id, alsoExports);
                  } catch (e) {
                    setError(errText(e));
                  }
                  setConfirm(null);
                  load();
                }}
              >
                {t.library.delete}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
