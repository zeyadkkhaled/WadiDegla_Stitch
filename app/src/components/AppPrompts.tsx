import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { isPermissionGranted, requestPermission } from "@tauri-apps/plugin-notification";
import { api } from "../api";
import { useStore } from "../store";
import { t } from "../strings";

const isMac = /Mac/i.test(navigator.userAgent);

function Dialog({ title, body, yes, no, onYes, onNo }: { title: string; body: string; yes: string; no: string; onYes: () => void; onNo: () => void }) {
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50">
      <div className="card w-[440px] space-y-3">
        <div className="text-lg font-semibold">{title}</div>
        <p className="text-sm text-muted">{body}</p>
        <div className="flex justify-end gap-2">
          <button className="btn" onClick={onNo}>{no}</button>
          <button className="btn btn-primary" onClick={onYes}>{yes}</button>
        </div>
      </div>
    </div>
  );
}

/**
 * App-wide prompts: open the match a clicked notification points at, and the Mac
 * notification-permission explanation (first long job).
 */
export default function AppPrompts() {
  const { go, jobs, settings, reloadSettings } = useStore();
  const [ask, setAsk] = useState<"notify" | null>(null);

  // Notification clicked: go to that match.
  useEffect(() => {
    const pick = () =>
      api.takePendingOpen().then((p) => {
        if (p?.kind === "match") go({ page: "match", id: p.id, step: p.step });
      });
    pick();
    const un = listen("pending-open", pick);
    return () => {
      un.then((f) => f());
    };
  }, [go]);

  const save = async (patch: Partial<NonNullable<typeof settings>>) => {
    const s = await api.getSettings();
    await api.saveSettings({ ...s, ...patch });
    await reloadSettings();
  };

  useEffect(() => {
    if (!settings || ask) return;
    // Mac: explain before macOS asks for notification permission (first long job).
    const long = jobs.some((j) => (j.kind === "prepare" || j.kind === "export") && (j.status === "running" || j.status === "queued"));
    if (isMac && long && settings.notify_done !== false && !settings.notify_asked) {
      isPermissionGranted().then((g) => (g ? save({ notify_asked: true }) : setAsk("notify")));
    }
  }, [jobs, settings]);

  if (ask === "notify")
    return (
      <Dialog
        title={t.notify.macTitle}
        body={t.notify.macBody}
        yes={t.notify.allow}
        no={t.notify.notNow}
        onYes={async () => {
          setAsk(null);
          await requestPermission().catch(() => "denied");
          await save({ notify_asked: true });
        }}
        onNo={async () => {
          setAsk(null);
          await save({ notify_asked: true, notify_done: false });
        }}
      />
    );
  return null;
}
