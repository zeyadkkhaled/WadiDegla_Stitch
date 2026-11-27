import FootageWarnings from "../components/FootageWarnings";
import { t } from "../strings";
import { fmtTime, type MatchProject } from "../api";
import { Section } from "../components/ui";

export default function StepVideos({ m, onNext, onRetry, busy }: { m: MatchProject; onNext: () => void; onRetry: () => void; busy: boolean }) {
  const p = m.prepared;
  return (
    <div className="space-y-4">
      <div className="grid grid-cols-2 gap-4">
        {(["left", "right"] as const).map((side) => {
          const files = side === "left" ? m.left_files : m.right_files;
          const prep = p ? (side === "left" ? p.left : p.right) : null;
          return (
            <Section key={side} title={side === "left" ? t.files.left : t.files.right}>
              <ul className="space-y-1 text-sm">
                {files.map((f) => (
                  <li key={f} className="truncate" title={f}>
                    {f.split(/[\\/]/).pop()}
                  </li>
                ))}
              </ul>
              {prep && (
                <div className="mt-3 text-xs text-muted">
                  Ready: {prep.info.width}x{prep.info.height}, {(prep.info.fps_num / prep.info.fps_den).toFixed(2)} fps, {fmtTime(prep.info.duration)}
                  {prep.joined ? " · joined" : ""}
                  {prep.reencoded ? " · converted" : ""}
                </div>
              )}
            </Section>
          );
        })}
      </div>
      {m.sync && <FootageWarnings id={m.id} />}
      {p && p.notes.length > 0 && (
        <Section title="What we did">
          <ul className="list-disc pl-5 text-sm text-muted">
            {p.notes.map((n) => (
              <li key={n}>{n}</li>
            ))}
          </ul>
        </Section>
      )}
      <div className="flex justify-end gap-2">
        {!busy && !m.sync && (
          <button className="btn" onClick={onRetry}>
            Prepare again
          </button>
        )}
        <button className="btn btn-primary" disabled={!m.sync} onClick={onNext}>
          Continue
        </button>
      </div>
    </div>
  );
}
