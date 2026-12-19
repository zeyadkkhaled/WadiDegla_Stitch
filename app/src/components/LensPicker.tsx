import { useEffect, useMemo, useState } from "react";
import { api, type LensChoice, type LensEntry } from "../api";
import { useStore } from "../store";
import { t } from "../strings";
import { Spinner } from "./ui";

let cache: { key: string; list: LensEntry[] } | null = null;

const brandKey = (b: string) => b.toLowerCase();
const kindOrder = { main: 0, ultra: 1, tele: 2, other: 3 };
export const lensLabel = (e: LensEntry) => `${t.venue.kinds[e.kind]}${e.candidate.lens.trim() ? ` · ${e.candidate.lens.trim()}` : ""}`;

/** Brand -> Model -> Lens, with a search box and "Recently used". Covers the whole lens database. */
export default function LensPicker({ width, height, onPick }: { width: number; height: number; onPick: (c: LensChoice) => void }) {
  const { settings } = useStore();
  const key = `${width}x${height}`;
  const [list, setList] = useState<LensEntry[] | null>(cache?.key === key ? cache.list : null);
  const [q, setQ] = useState("");
  const [brand, setBrand] = useState("");
  const [model, setModel] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (list) return;
    api.lensCatalog(width, height).then((l) => {
      cache = { key, list: l };
      setList(l);
    });
  }, [key]);

  const brands = useMemo(() => {
    const m = new Map<string, string>();
    (list ?? []).forEach((e) => m.has(brandKey(e.brand)) || m.set(brandKey(e.brand), e.brand));
    return [...m.entries()].sort((a, b) => a[1].localeCompare(b[1]));
  }, [list]);
  const models = useMemo(
    () => [...new Set((list ?? []).filter((e) => brandKey(e.brand) === brand).map((e) => e.model))].sort((a, b) => a.localeCompare(b, undefined, { numeric: true })),
    [list, brand],
  );
  const lenses = (list ?? [])
    .filter((e) => brandKey(e.brand) === brand && e.model === model)
    .sort((a, b) => kindOrder[a.kind] - kindOrder[b.kind]);
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  const hits = words.length
    ? (list ?? []).filter((e) => words.every((w) => `${e.brand} ${e.model} ${e.candidate.lens} ${t.venue.kinds[e.kind]}`.toLowerCase().includes(w))).slice(0, 60)
    : [];
  const recent = (settings?.recent_lenses ?? [])
    .map((k) => (list ?? []).find((e) => `${e.candidate.camera}|${e.candidate.lens}` === k))
    .filter((e): e is LensEntry => !!e);

  const pick = async (e: LensEntry) => {
    setBusy(true);
    try {
      onPick(await api.lensChoose(e.candidate, width, height));
    } finally {
      setBusy(false);
    }
  };
  const Row = ({ e, full }: { e: LensEntry; full?: boolean }) => (
    <button className="block w-full rounded px-2 py-1.5 text-left text-sm hover:bg-panel2" onClick={() => pick(e)}>
      {full && <span className="font-medium">{e.brand} {e.model} </span>}
      <span className={full ? "text-muted" : ""}>{lensLabel(e)}</span>
    </button>
  );

  if (!list) return <Spinner />;
  return (
    <div className="space-y-2 rounded-lg border border-line bg-panel p-3">
      <input autoFocus className="input" placeholder={t.venue.search} value={q} onChange={(e) => setQ(e.target.value)} />
      {busy && <Spinner />}
      {words.length ? (
        <div className="max-h-64 overflow-auto">
          {hits.map((e) => <Row key={e.candidate.camera + e.candidate.lens} e={e} full />)}
          {!hits.length && <div className="p-2 text-sm text-muted">No profiles found.</div>}
        </div>
      ) : (
        <>
          {recent.length > 0 && (
            <div>
              <div className="label">{t.venue.recent}</div>
              {recent.map((e) => <Row key={e.candidate.camera + e.candidate.lens} e={e} full />)}
            </div>
          )}
          <div className="grid grid-cols-2 gap-2">
            <div>
              <label className="label">{t.venue.brand}</label>
              <select className="input" value={brand} onChange={(e) => { setBrand(e.target.value); setModel(""); }}>
                <option value="">-</option>
                {brands.map(([k, b]) => <option key={k} value={k}>{b}</option>)}
              </select>
            </div>
            <div>
              <label className="label">{t.venue.model}</label>
              <select className="input" value={model} disabled={!brand} onChange={(e) => setModel(e.target.value)}>
                <option value="">-</option>
                {models.map((m) => <option key={m} value={m}>{m || "-"}</option>)}
              </select>
            </div>
          </div>
          {model !== "" && (
            <div>
              <div className="label">{t.venue.lens}</div>
              <div className="max-h-48 overflow-auto">{lenses.map((e) => <Row key={e.candidate.lens} e={e} />)}</div>
            </div>
          )}
        </>
      )}
    </div>
  );
}
