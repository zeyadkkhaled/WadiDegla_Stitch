import { t } from "../strings";
import { useStore } from "../store";

/** Recording tips: shown on first launch, from Home and from New match. */
export default function TipsPage() {
  const { go } = useStore();
  return (
    <div className="space-y-5">
      <div>
        <h1 className="text-2xl font-semibold">{t.tips.title}</h1>
        <p className="mt-1 max-w-3xl text-sm text-muted">{t.tips.intro}</p>
      </div>
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
        {t.tips.items.map((it, i) => (
          <div key={it.title} className="card">
            <div className="mb-1 flex items-center gap-2 font-semibold">
              <span className="flex h-6 w-6 items-center justify-center rounded-full bg-accent text-xs text-accent-text">{i + 1}</span>
              {it.title}
            </div>
            <p className="text-sm text-muted">{it.text}</p>
          </div>
        ))}
      </div>
      <div className="flex justify-end gap-2">
        <button className="btn" onClick={() => go({ page: "home" })}>
          {t.tips.home}
        </button>
        <button className="btn btn-primary" onClick={() => go({ page: "new" })}>
          {t.tips.start}
        </button>
      </div>
    </div>
  );
}
