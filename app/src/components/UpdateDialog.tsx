import { useState } from "react";
import { api, errText, type UpdateInfo } from "../api";
import { ErrorBox, Spinner } from "./ui";
import { t } from "../strings";

/** Release notes are Markdown: render "- " items as a list and **bold**. */
function Notes({ text }: { text: string }) {
  const items: string[] = [];
  for (const line of text.split(/\r?\n/)) {
    if (/^\s*[-*] /.test(line)) items.push(line.replace(/^\s*[-*] /, ""));
    else if (line.trim() && items.length) items[items.length - 1] += " " + line.trim();
    else if (line.trim()) items.push(line.trim());
  }
  const bold = (s: string) =>
    s.split(/(\*\*[^*]+\*\*)/).map((p, i) => (p.startsWith("**") ? <strong key={i} className="text-ink">{p.slice(2, -2)}</strong> : <span key={i}>{p}</span>));
  return (
    <ul className="space-y-2">
      {items.map((it, i) => (
        <li key={i} className="flex gap-2">
          <span className="mt-2 h-1.5 w-1.5 shrink-0 rounded-full bg-accent" />
          <span className="text-muted">{bold(it)}</span>
        </li>
      ))}
    </ul>
  );
}

/** "What's new" dialog shown when an update is available. */
export default function UpdateDialog({ info, onClose }: { info: UpdateInfo; onClose: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60">
      <div className="card w-[520px] max-w-[90vw]">
        <h2 className="mb-1 text-lg font-semibold">{t.update.title.replace("{v}", info.version ?? "")}</h2>
        <div className="mb-3 text-xs text-muted">{info.date?.slice(0, 10)}</div>
        <div className="mb-4 max-h-72 overflow-auto rounded-xl bg-bg p-4 text-sm">
          {info.notes ? <Notes text={info.notes} /> : t.update.default}
        </div>
        {error && <ErrorBox message={error} />}
        <div className="mt-4 flex justify-end gap-2">
          <button className="btn" onClick={onClose} disabled={busy}>
            {t.update.later}
          </button>
          <button
            className="btn btn-primary"
            disabled={busy}
            onClick={async () => {
              setBusy(true);
              setError(null);
              try {
                await api.installUpdate();
              } catch (e) {
                setError(errText(e));
                setBusy(false);
              }
            }}
          >
            {busy ? <Spinner /> : null} {t.update.install}
          </button>
        </div>
      </div>
    </div>
  );
}
