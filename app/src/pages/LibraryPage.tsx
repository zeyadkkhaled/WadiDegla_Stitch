import { useEffect, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { api, errText, fmtTime, type MatchProject } from "../api";
import { t } from "../strings";
import { useStore } from "../store";
import { ErrorBox } from "../components/ui";

export default function LibraryPage() {
  const { go, jobsVersion } = useStore();
  const [matches, setMatches] = useState<MatchProject[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<MatchProject | null>(null);
  const [alsoExports, setAlsoExports] = useState(false);

  const load = () => api.listMatches().then(setMatches).catch((e) => setError(errText(e)));
  useEffect(() => {
    load();
  }, [jobsVersion]);

  return (
    <div className="space-y-5">
      <h1 className="text-2xl font-semibold">{t.library.title}</h1>
      {error && <ErrorBox message={error} onClose={() => setError(null)} />}
      {matches && matches.length === 0 && (
        <div className="card text-center text-muted">
          <p className="mb-4">{t.library.empty}</p>
          <button className="btn btn-primary" onClick={() => go({ page: "new" })}>
            + {t.nav.newMatch}
          </button>
        </div>
      )}
      <div className="grid grid-cols-3 gap-4">
        {matches?.map((m) => {
          const len = m.segments.reduce((a, s) => a + (s.end - s.start), 0);
          return (
            <div key={m.id} className="card flex flex-col p-0">
              <button className="aspect-[32/9] w-full overflow-hidden rounded-t-xl bg-black" onClick={() => go({ page: "match", id: m.id })}>
                {m.thumbnail ? <img src={convertFileSrc(m.thumbnail)} className="h-full w-full object-cover" /> : null}
              </button>
              <div className="flex flex-1 flex-col p-4">
                <div className="font-semibold">{m.name}</div>
                <div className="text-xs text-muted">
                  {m.date}
                  {len ? ` · ${fmtTime(len)}` : ""} · {m.exports.length} export(s)
                </div>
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
