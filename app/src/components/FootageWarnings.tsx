import { useEffect, useState } from "react";
import { api, type FootageWarning, type VideoInfo } from "../api";
import { t } from "../strings";
import { useStore } from "../store";

/** Friendly, never-blocking notes about the recordings. */
export default function FootageWarnings({ left = [], right = [], id }: { left?: VideoInfo[]; right?: VideoInfo[]; id?: string }) {
  const { go } = useStore();
  const [items, setItems] = useState<FootageWarning[]>([]);
  useEffect(() => {
    if (!id && (!left.length || !right.length)) return setItems([]);
    api
      .footageWarnings(left, right, id ?? null)
      .then(setItems)
      .catch(() => setItems([]));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, left.map((l) => l.path).join("|"), right.map((r) => r.path).join("|")]);
  if (!items.length) return null;
  return (
    <div className="card border-warn/40 bg-warn/5" data-tour="footage-notes">
      <div className="mb-2 flex items-center justify-between">
        <div className="font-semibold">{t.warnings.title}</div>
        <button className="text-xs text-accent hover:underline" onClick={() => go({ page: "tips" })}>
          {t.tips.link}
        </button>
      </div>
      <p className="mb-3 text-xs text-muted">{t.warnings.intro}</p>
      <ul className="space-y-3">
        {items.map((w) => (
          <li key={w.code + w.detail} className="text-sm">
            <span className="font-medium text-warn">{w.title}.</span> {w.detail}
            <div className="text-xs text-muted">{w.why}</div>
          </li>
        ))}
      </ul>
    </div>
  );
}
