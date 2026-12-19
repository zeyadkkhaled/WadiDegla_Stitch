import { useState } from "react";
import { Check } from "lucide-react";
import { fmtTime, type JobInfo } from "../api";
import { t } from "../strings";
import { ProgressBar } from "./ui";

/** "fps:60:30" | "hdr:left" | "size" | "join:left:3" -> one plain line. */
export function whyText(why: string | null | undefined): string | null {
  const first = why?.split("|")[0];
  if (!first) return null;
  const [k, a, b] = first.split(":");
  const w = t.prepare.why;
  if (k === "fps") return w.fps.replace("{a}", a).replace("{b}", b);
  if (k === "hdr") return a === "both" ? w.hdrBoth : w.hdrOne;
  if (k === "size") return w.size;
  if (k === "join") return w.join.replace("{n}", b).replace("{side}", a);
  return null;
}

/** Prepare/Sync job: plain steps with progress and time left, plus one "why" line. */
export default function PrepareProgress({ job }: { job: JobInfo }) {
  const [tips, setTips] = useState(false);
  const steps = job.steps ?? [];
  const now = steps.find((s) => s.state === "now");
  const why = whyText(job.why);
  // "...|slower:convert": a new, slower step raised the time left.
  const slower = job.why?.split("|").find((x) => x.startsWith("slower:"))?.slice(7);
  const slow = now && (now.label === "convert" || (now.label === "read" && why));
  return (
    <div className="space-y-2">
      <div className="grid grid-cols-4 gap-2">
        {steps.map((s) => (
          <div key={s.label} className={`rounded-lg border p-2 text-xs ${s.state === "now" ? "border-accent bg-accent/10" : "border-line"} ${s.state === "skipped" ? "opacity-50" : ""}`}>
            <div className="mb-1 flex items-center gap-1 font-medium">
              {s.state === "done" && <Check size={12} className="text-success" />}
              {t.prepare.steps[s.label] ?? s.label}
            </div>
            <ProgressBar value={s.state === "done" ? 1 : s.state === "now" ? s.progress : 0} />
            <div className="mt-1 text-muted">{s.state === "skipped" ? t.prepare.skipped : "\u00a0"}</div>
          </div>
        ))}
      </div>
      {/* One time left for the whole job, plus the current step's name. */}
      <div className="text-sm">
        {now && <span className="font-medium">{t.prepare.steps[now.label] ?? now.label}</span>}
        {now && job.eta_secs != null && " · "}
        {job.eta_secs != null && t.prepare.total.replace("{t}", fmtTime(job.eta_secs))}
      </div>
      {slower && t.prepare.slower[slower] && <div className="text-xs text-muted">{t.prepare.slower[slower]}</div>}
      {slow && why && (
        <div className="text-xs text-muted">
          {why}{" "}
          <button className="underline hover:text-ink" onClick={() => setTips((v) => !v)}>
            {t.prepare.faster}
          </button>
          {tips && (
            <ul className="mt-1 list-disc pl-5">
              {t.prepare.tips.map((x) => (
                <li key={x}>{x}</li>
              ))}
            </ul>
          )}
        </div>
      )}
    </div>
  );
}
