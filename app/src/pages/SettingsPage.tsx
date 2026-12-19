import { useEffect, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, errText, type CheckItem, type Settings } from "../api";
import { t } from "../strings";
import { useStore } from "../store";
import { ErrorBox, Section, Spinner } from "../components/ui";
import UpdateDialog from "../components/UpdateDialog";

export default function SettingsPage() {
  const { settings, reloadSettings, go, startTour, resetStepTours } = useStore();
  const [s, setS] = useState<Settings | null>(settings);
  const [msg, setMsg] = useState<string | null>(null);

  const [error, setError] = useState<string | null>(null);
  const [checks, setChecks] = useState<CheckItem[] | null>(null);
  const [checking, setChecking] = useState(false);
  const [update, setUpdate] = useState<{ version: string | null; notes: string | null; date: string | null; available: boolean } | null>(null);

  useEffect(() => setS(settings), [settings]);
  // This launch's automatic check (cached: no second request).
  useEffect(() => {
    if (settings?.check_updates) api.checkUpdate().catch(() => setMsg(t.settings.updateOffline));
  }, [settings?.check_updates]);
  if (!s) return <Spinner />;

  const pickDir = async (key: "output_dir" | "library_dir") => {
    const d = await open({ directory: true, defaultPath: s[key] });
    if (typeof d === "string") setS({ ...s, [key]: d });
  };

  return (
    <div className="space-y-5">
      <h1 className="text-2xl font-semibold">{t.settings.title}</h1>
      <Section title="Folders">
        {(["output_dir", "library_dir"] as const).map((k) => (
          <div key={k} className="mb-3">
            <label className="label">{k === "output_dir" ? t.settings.output : t.settings.library}</label>
            <div className="flex gap-2">
              <input className="input" value={s[k]} onChange={(e) => setS({ ...s, [k]: e.target.value })} />
              <button className="btn" onClick={() => pickDir(k)}>
                {t.settings.change}
              </button>
            </div>
          </div>
        ))}
      </Section>
      <Section title={t.help.title}>
        <div className="flex flex-wrap items-center gap-3">
          <button className="btn" onClick={() => (go({ page: "home" }), startTour("main"))}>
            {t.help.takeTour}
          </button>
          <button className="btn" onClick={() => resetStepTours()}>
            {t.help.showStepTours}
          </button>
          <span className="text-xs text-muted">{t.help.settingsHelp}</span>
        </div>
      </Section>
      <Section title="Video">
        <div className="grid grid-cols-3 gap-4">
          <div>
            <label className="label">{t.settings.quality}</label>
            <select className="input" value={s.default_quality} onChange={(e) => setS({ ...s, default_quality: e.target.value })}>
              <option value="draft">{t.export.draft}</option>
              <option value="standard">{t.export.standard}</option>
              <option value="high">{t.export.high}</option>
              <option value="archive">{t.export.archive}</option>
            </select>
          </div>
          <div>
            <label className="label">{t.settings.encoder}</label>
            <select className="input" value={s.encoder} onChange={(e) => setS({ ...s, encoder: e.target.value })}>
              <option value="">{t.settings.auto}</option>
              <option value="h264_nvenc">NVIDIA (h264_nvenc)</option>
              <option value="h264_qsv">Intel (h264_qsv)</option>
              <option value="h264_amf">AMD (h264_amf)</option>
              <option value="h264_videotoolbox">Apple (h264_videotoolbox)</option>
              <option value="libx264">Software (libx264, slow)</option>
            </select>
          </div>
          <div>
            <label className="label">{t.settings.language}</label>
            <select className="input" value={s.language} onChange={(e) => setS({ ...s, language: e.target.value })}>
              <option value="en">English</option>
            </select>
          </div>
          <div>
            <label className="label">{t.settings.design}</label>
            <select className="input mb-3" value={s.design ?? "floodlight"} onChange={(e) => setS({ ...s, design: e.target.value as "floodlight" | "matchday" | "pitchside" })}>
              <option value="floodlight">{t.settings.designs.floodlight}</option>
              <option value="matchday">{t.settings.designs.matchday}</option>
              <option value="pitchside">{t.settings.designs.pitchside}</option>
            </select>
            <label className="label">{t.settings.theme}</label>
            <select className="input" value={s.theme} onChange={(e) => setS({ ...s, theme: e.target.value as "dark" | "light" })}>
              <option value="dark">{t.settings.dark}</option>
              <option value="light">{t.settings.light}</option>
            </select>
          </div>
        </div>
        <label className="mt-4 flex items-start gap-3 text-sm" title={t.settings.keepWorkHelp}>
          <input
            type="checkbox"
            className="mt-1"
            checked={s.keep_intermediates}
            onChange={(e) => setS({ ...s, keep_intermediates: e.target.checked })}
          />
          <span>
            {t.settings.keepWork}
            <span className="block text-xs text-muted">{t.settings.keepWorkHelp}</span>
          </span>
        </label>
      </Section>
      <Section title={t.notify.title}>
        <div className="space-y-2 text-sm">
          <label className="flex items-center gap-2">
            <input type="checkbox" checked={s.notify_done !== false} onChange={(e) => setS({ ...s, notify_done: e.target.checked })} />
            {t.notify.done}
          </label>
          <label className="flex items-center gap-2 pl-6">
            <input type="checkbox" disabled={s.notify_done === false} checked={s.notify_sound !== false} onChange={(e) => setS({ ...s, notify_sound: e.target.checked })} />
            {t.notify.sound}
          </label>
        </div>
      </Section>
      <Section title="Updates">
        <div className="flex items-end gap-4">
          <div className="w-48">
            <label className="label">{t.settings.channel}</label>
            <select className="input" value={s.update_channel} onChange={(e) => setS({ ...s, update_channel: e.target.value })}>
              <option value="stable">{t.settings.stable}</option>
              <option value="beta">{t.settings.beta}</option>
            </select>
          </div>
          <label className="flex items-center gap-2 pb-2 text-sm">
            <input type="checkbox" checked={s.check_updates} onChange={(e) => setS({ ...s, check_updates: e.target.checked })} />
            {t.settings.checkUpdates}
          </label>
          <button
            className="btn ml-auto"
            onClick={async () => {
              setMsg(null);
              try {
                const u = await api.checkUpdate(true);
                if (u.available) setUpdate(u);
                else setMsg("You have the latest version.");
              } catch {
                setMsg(t.settings.updateOffline);
              }
            }}
          >
            {t.settings.checkNow}
          </button>
        </div>
      </Section>
      <Section
        title={t.settings.selfCheck}
        right={
          <button
            className="btn btn-sm"
            onClick={async () => {
              setChecking(true);
              setChecks(await api.selfCheck().catch(() => []));
              setChecking(false);
            }}
          >
            {checking ? <Spinner /> : "Run"}
          </button>
        }
      >
        {checks ? (
          <ul className="space-y-1 text-sm">
            {checks.map((c) => (
              <li key={c.name} className="flex gap-2">
                <span className={c.level === "ok" ? "text-accent" : c.level === "warn" ? "text-warn" : "text-danger"}>●</span>
                <span className="w-56 shrink-0">{c.name}</span>
                <span className="text-muted">
                  {c.detail}
                  {c.advice ? ` - ${c.advice}` : ""}
                </span>
              </li>
            ))}
          </ul>
        ) : (
          <div className="text-sm text-muted">Graphics card, video encoder, free disk space and AI model.</div>
        )}
      </Section>
      <Section title={t.settings.diagnostics}>
        <p className="mb-3 text-sm text-muted">{t.settings.diagnosticsHelp}</p>
        <button
          className="btn"
          onClick={async () => {
            const dest = await save({
              defaultPath: `panorama-studio-diagnostics-${new Date().toISOString().slice(0, 10)}.zip`,
              filters: [{ name: "Zip", extensions: ["zip"] }],
            });
            if (!dest) return;
            try {
              const p = await api.exportDiagnostics(dest);
              await revealItemInDir(p);
            } catch (e) {
              setError(errText(e));
            }
          }}
        >
          {t.settings.diagnostics}
        </button>
      </Section>
      {error && <ErrorBox message={error} onClose={() => setError(null)} />}
      <div className="flex items-center justify-end gap-3">
        {msg && <span className="text-sm text-muted">{msg}</span>}
        <button
          className="btn btn-primary"
          onClick={async () => {
            try {
              await api.saveSettings(s);
              await reloadSettings();
              setMsg(t.settings.saved);
            } catch (e) {
              setError(errText(e));
            }
          }}
        >
          {t.settings.save}
        </button>
      </div>
      {update && <UpdateDialog info={update} onClose={() => setUpdate(null)} />}
    </div>
  );
}
