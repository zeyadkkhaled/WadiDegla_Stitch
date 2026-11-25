import { useState } from "react";
import { api, errText, type UpdateInfo } from "../api";
import { ErrorBox, Spinner } from "./ui";

/** "What's new" dialog shown when an update is available. */
export default function UpdateDialog({ info, onClose }: { info: UpdateInfo; onClose: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60">
      <div className="card w-[520px] max-w-[90vw]">
        <h2 className="mb-1 text-lg font-semibold">Update available: version {info.version}</h2>
        <div className="mb-3 text-xs text-muted">{info.date?.slice(0, 10)}</div>
        <div className="mb-4 max-h-64 overflow-auto whitespace-pre-wrap rounded-lg bg-bg p-3 text-sm">
          {info.notes || "Bug fixes and improvements."}
        </div>
        {error && <ErrorBox message={error} />}
        <div className="mt-4 flex justify-end gap-2">
          <button className="btn" onClick={onClose} disabled={busy}>
            Later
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
            {busy ? <Spinner /> : null} Install and restart
          </button>
        </div>
      </div>
    </div>
  );
}
