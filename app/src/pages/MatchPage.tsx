import { useCallback, useEffect, useState } from "react";
import { api, errText, type MatchProject } from "../api";
import { t } from "../strings";
import { useStore } from "../store";
import { AudioLines, Check, Download, Film, MapPin, Scissors } from "lucide-react";
import { ErrorBox, GazelleLoader, ProgressBar, Spinner } from "../components/ui";
import StepVideos from "../steps/StepVideos";
import PrepareProgress from "../components/PrepareProgress";
import StepSync from "../steps/StepSync";
import StepVenue from "../steps/StepVenue";
import StepTrim from "../steps/StepTrim";
import StepExport from "../steps/StepExport";

export default function MatchPage({ id, initialStep }: { id: string; initialStep?: number }) {
  const { jobs, jobsVersion, go } = useStore();
  const [m, setM] = useState<MatchProject | null>(null);
  const [step, setStep] = useState(initialStep ?? 0);
  const [error, setError] = useState<string | null>(null);

  const reload = useCallback(async () => {
    try {
      setM(await api.getMatch(id));
    } catch (e) {
      setError(errText(e));
    }
  }, [id]);

  useEffect(() => {
    reload();
  }, [reload, jobsVersion]);

  useEffect(() => {
    if (initialStep !== undefined) setStep(initialStep);
  }, [initialStep]);

  const myJobs = jobs.filter((j) => j.match_id === id);
  const running = myJobs.find((j) => (j.status === "running" || j.status === "queued") && j.kind !== "export");
  // Only the latest non-export job counts: an older failure that was retried successfully is history.
  const lastJob = [...myJobs].reverse().find((j) => j.kind !== "export");
  const failed = lastJob?.status === "failed" ? lastJob : undefined;

  if (!m) return error ? <ErrorBox message={error} /> : <Spinner />;

  // Sync can be opened while preparing runs (the job keeps going, its progress shows above).
  const preparing = running?.kind === "prepare";
  const ready = [true, !!m.sync || preparing, !!m.venue_id, !!m.venue_id, !!m.venue_id];

  return (
    <div className="space-y-5">
      <div className="flex items-start justify-between">
        <div>
          <button className="text-xs text-muted hover:text-ink" onClick={() => go({ page: "library" })}>
            ← {t.nav.library}
          </button>
          <h1 className="text-2xl font-semibold">{m.name}</h1>
          <div className="text-sm text-muted">
            {m.date}
            {m.home ? ` · ${m.home} vs ${m.away}` : ""}
          </div>
        </div>
      </div>

      <div className="flex items-center gap-1">
        {t.steps.map((s, i) => {
          const Icon = [Film, AudioLines, MapPin, Scissors, Download][i];
          const doneStep = i < step && ready[i];
          return (
            <div key={s} className="flex flex-1 items-center gap-1">
              <button
                disabled={!ready[i]}
                onClick={() => setStep(i)}
                className={`flex flex-1 items-center gap-3 rounded-xl border px-3 py-2.5 text-left text-sm font-medium transition disabled:opacity-40 ${
                  step === i ? "border-accent bg-accent/10 text-ink" : "border-line bg-panel text-muted hover:text-ink"
                }`}
              >
                <span
                  className={`inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-full ${
                    step === i ? "bg-accent text-accent-text" : doneStep ? "bg-success/20 text-success" : "bg-panel2"
                  }`}
                >
                  {doneStep ? <Check size={16} /> : <Icon size={16} />}
                </span>
                <span className="truncate">
                  <span className="block text-[10px] uppercase tracking-wider text-muted">{t.match.step.replace("{n}", String(i + 1))}</span>
                  {s}
                </span>
              </button>
              {i < t.steps.length - 1 && <span className="hidden h-px w-3 bg-line xl:block" />}
            </div>
          );
        })}
      </div>

      {running && (
        <div className="card">
          <div className="mb-2 flex items-center justify-between text-sm">
            <GazelleLoader label={running.title} size={28} />
            {running.kind !== "prepare" && <span className="text-muted">{running.stage}</span>}
          </div>
          {running.kind === "prepare" && running.steps?.length ? <PrepareProgress job={running} /> : <ProgressBar value={running.progress} />}
          <div className="mt-2 text-xs text-muted">{t.sync.preparing}</div>
        </div>
      )}
      {failed && !running && <ErrorBox message={failed.error ?? t.common.error} details={failed.details} />}
      {m.work_missing && !running && (
        <div className="card flex items-center justify-between gap-4 text-sm">
          <span className="text-muted">{t.settings.workGone}</span>
          <button className="btn btn-sm" onClick={() => api.startReprepare(m.id).catch((e) => setError(errText(e)))}>
            {t.settings.recreate}
          </button>
        </div>
      )}

      {m.prepared && !m.work_missing && !running && step === 0 && (
        <div className="card flex items-center justify-between gap-4 text-sm">
          <span className="text-muted">{t.settings.reprepareHint}</span>
          <button className="btn btn-sm" onClick={() => api.startReprepare(m.id, true).catch((e) => setError(errText(e)))}>
            {t.settings.reprepare}
          </button>
        </div>
      )}

      {step === 0 && <StepVideos m={m} onNext={() => setStep(1)} onRetry={async () => { await api.startAnalysis(m.id); }} busy={!!running} />}
      {step === 1 && <StepSync m={m} onChange={setM} onNext={() => setStep(2)} onBack={() => setStep(0)} busy={!!running} />}
      {step === 2 && <StepVenue m={m} onChange={setM} onNext={() => setStep(3)} busy={!!running} />}
      {step === 3 && <StepTrim m={m} onChange={setM} onNext={() => setStep(4)} />}
      {step === 4 && <StepExport m={m} />}
    </div>
  );
}
