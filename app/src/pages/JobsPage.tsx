import { api } from "../api";
import { t } from "../strings";
import { useStore } from "../store";
import JobList from "../components/JobList";

export default function JobsPage() {
  const { jobs } = useStore();
  return (
    <div className="space-y-5">
      <div className="flex items-center justify-between">
        <h1 className="text-2xl font-semibold">{t.jobs.title}</h1>
        <button className="btn btn-sm" onClick={() => api.clearFinishedJobs().then(() => window.location.reload())}>
          {t.jobs.clear}
        </button>
      </div>
      <p className="text-sm text-muted">Jobs keep running when the window is minimised. You get a notification when an export is ready.</p>
      <div className="card">
        <JobList jobs={jobs} />
      </div>
    </div>
  );
}
