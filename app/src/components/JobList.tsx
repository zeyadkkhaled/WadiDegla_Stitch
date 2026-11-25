import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, fmtTime, type JobInfo } from "../api";
import { t } from "../strings";
import { ErrorBox, ProgressBar } from "./ui";

export default function JobList({ jobs }: { jobs: JobInfo[] }) {
  if (!jobs.length) return <div className="text-sm text-muted">{t.jobs.empty}</div>;
  return (
    <div className="space-y-3">
      {[...jobs].reverse().map((j) => (
        <div key={j.id} className="rounded-lg border border-line bg-panel2/40 p-3">
          <div className="mb-2 flex items-center justify-between gap-3 text-sm">
            <div className="min-w-0">
              <div className="truncate font-medium">{j.title}</div>
              <div className="text-xs text-muted">
                {j.status === "running" ? j.stage : j.status === "queued" ? "Waiting" : j.status}
                {j.status === "running" && j.fps ? ` · ${j.fps.toFixed(0)} fps` : ""}
                {j.status === "running" && j.eta_secs ? ` · ${fmtTime(j.eta_secs)} ${t.jobs.eta}` : ""}
              </div>
            </div>
            <div className="flex shrink-0 gap-2">
              {(j.status === "running" || j.status === "queued") && (
                <button className="btn btn-sm" onClick={() => api.cancelJob(j.id)}>
                  {t.jobs.cancel}
                </button>
              )}
              {j.status === "done" && j.outputs[0] && (
                <button className="btn btn-sm btn-primary" onClick={() => revealItemInDir(j.outputs[0])}>
                  {t.jobs.open}
                </button>
              )}
            </div>
          </div>
          {(j.status === "running" || j.status === "queued" || j.status === "done") && <ProgressBar value={j.progress} />}
          {j.status === "failed" && <ErrorBox message={j.error ?? t.common.error} details={j.details} />}
        </div>
      ))}
    </div>
  );
}
