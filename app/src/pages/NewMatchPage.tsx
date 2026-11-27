import FootageWarnings from "../components/FootageWarnings";
import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { api, errText, fmtBytes, fmtTime, type VideoInfo } from "../api";
import { t } from "../strings";
import { useStore, useStepTour } from "../store";
import { ErrorBox, Spinner } from "../components/ui";

const VIDEO_EXT = ["mp4", "mov", "m4v", "mkv", "MP4", "MOV"];

function dirOf(p: string) {
  const i = Math.max(p.lastIndexOf("/"), p.lastIndexOf("\\"));
  return i > 0 ? p.slice(0, i) : p;
}

function SideBox({
  title,
  files,
  infos,
  setFiles,
  boxRef,
  hover,
  lastDir,
  dirKey,
}: {
  title: string;
  files: string[];
  infos: VideoInfo[];
  setFiles: (f: string[]) => void;
  boxRef: React.RefObject<HTMLDivElement | null>;
  hover: boolean;
  lastDir?: string;
  dirKey: string;
}) {
  const total = infos.reduce((a, i) => a + i.duration, 0);
  return (
    <div
      ref={boxRef}
      className={`card flex min-h-56 flex-col transition ${hover ? "border-accent bg-accent/5" : ""}`}
    >
      <div className="mb-3 flex items-center justify-between">
        <h3 className="font-semibold">{title}</h3>
        {files.length > 0 && (
          <button className="btn btn-sm" onClick={() => setFiles([])}>
            {t.venue.clear}
          </button>
        )}
      </div>
      {files.length === 0 ? (
        <div className="flex flex-1 flex-col items-center justify-center rounded-lg border-2 border-dashed border-line p-6 text-sm text-muted">
          <div>{t.files.drop}</div>
          <button
            className="btn btn-sm mt-2"
            onClick={async () => {
              const sel = await open({
                multiple: true,
                defaultPath: lastDir,
                filters: [{ name: "Videos", extensions: VIDEO_EXT }],
              });
              const arr = Array.isArray(sel) ? sel : sel ? [sel] : [];
              if (arr.length) {
                setFiles(arr);
                api.rememberDir(dirKey, dirOf(arr[0])).catch(() => {});
              }
            }}
          >
            {t.files.pick}
          </button>
        </div>
      ) : (
        <div className="space-y-2">
          {(infos.length ? infos.map((i) => i.path) : files).map((f, idx) => {
            const i = infos[idx];
            return (
              <div key={f} className="rounded-lg bg-panel2 px-3 py-2 text-sm">
                <div className="truncate font-medium" title={f}>
                  {f.split(/[\\/]/).pop()}
                </div>
                {i && (
                  <div className="text-xs text-muted">
                    {fmtTime(i.duration)} · {i.width}x{i.height} ·{" "}
                    {(i.fps_num / i.fps_den).toFixed(2)} fps · {i.codec}
                    {i.rotation ? ` · rotated ${i.rotation}°` : ""} ·{" "}
                    {fmtBytes(i.size_bytes)}
                    {i.model ? ` · ${i.model}` : ""}
                  </div>
                )}
              </div>
            );
          })}
          {infos.length > 1 && (
            <div className="text-xs text-muted">
              {infos.length} files, joined in this order: {fmtTime(total)} in
              total
            </div>
          )}
        </div>
      )}
    </div>
  );
}

export default function NewMatchPage() {
  useStepTour("videos");
  const { go, settings } = useStore();
  const [left, setLeft] = useState<string[]>([]);
  const [right, setRight] = useState<string[]>([]);
  const [leftInfo, setLeftInfo] = useState<VideoInfo[]>([]);
  const [rightInfo, setRightInfo] = useState<VideoInfo[]>([]);
  const [name, setName] = useState("");
  const [date, setDate] = useState(new Date().toISOString().slice(0, 10));
  const [home, setHome] = useState("");
  const [away, setAway] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<{ m: string; d?: string } | null>(null);
  const [hover, setHover] = useState<"left" | "right" | null>(null);
  const leftRef = useRef<HTMLDivElement>(null);
  const rightRef = useRef<HTMLDivElement>(null);

  // Probe + order files whenever a side changes.
  useEffect(() => {
    if (!left.length) return setLeftInfo([]);
    api
      .probeFiles(left)
      .then(setLeftInfo)
      .catch((e) =>
        setError({ m: "Could not read the left video(s).", d: errText(e) }),
      );
  }, [left]);
  useEffect(() => {
    if (!right.length) return setRightInfo([]);
    api
      .probeFiles(right)
      .then(setRightInfo)
      .catch((e) =>
        setError({ m: "Could not read the right video(s).", d: errText(e) }),
      );
  }, [right]);

  // Drag and drop from Explorer / Finder: drop onto a side.
  useEffect(() => {
    const which = (x: number, y: number): "left" | "right" | null => {
      const dpr = window.devicePixelRatio || 1;
      const px = x / dpr;
      const py = y / dpr;
      for (const [k, r] of [
        ["left", leftRef],
        ["right", rightRef],
      ] as const) {
        const b = r.current?.getBoundingClientRect();
        if (b && px >= b.left && px <= b.right && py >= b.top && py <= b.bottom)
          return k;
      }
      return null;
    };
    const un = getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === "over") setHover(which(p.position.x, p.position.y));
      else if (p.type === "drop") {
        setHover(null);
        const side = which(p.position.x, p.position.y);
        const vids = p.paths.filter((f) =>
          VIDEO_EXT.some((x) => f.endsWith("." + x)),
        );
        if (side === "left") setLeft((prev) => [...prev, ...vids]);
        if (side === "right") setRight((prev) => [...prev, ...vids]);
      } else setHover(null);
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  const create = async () => {
    setError(null);
    if (!left.length || !right.length) return setError({ m: t.files.needBoth });
    setBusy(true);
    try {
      const id = await api.createMatch({
        name,
        date,
        home,
        away,
        left_files: leftInfo.length ? leftInfo.map((i) => i.path) : left,
        right_files: rightInfo.length ? rightInfo.map((i) => i.path) : right,
      });
      await api.startAnalysis(id);
      go({ page: "match", id, step: 1 });
    } catch (e) {
      setError({ m: "Could not create the match.", d: errText(e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-5">
      <div>
        <h1 className="text-2xl font-semibold">{t.files.title}</h1>
        <p className="mt-1 max-w-3xl text-sm text-muted">
          {t.files.intro}{" "}
          <button
            className="text-accent hover:underline"
            onClick={() => go({ page: "tips" })}
          >
            {t.tips.link}
          </button>
        </p>
      </div>
      <div className="grid grid-cols-2 gap-4">
        <div data-tour="videos-left">
          <SideBox
            title={t.files.left}
            files={left}
            infos={leftInfo}
            setFiles={setLeft}
            boxRef={leftRef}
            hover={hover === "left"}
            lastDir={settings?.last_dirs?.left}
            dirKey="left"
          />
        </div>
        <div data-tour="videos-right">
          <SideBox
            title={t.files.right}
            files={right}
            infos={rightInfo}
            setFiles={setRight}
            boxRef={rightRef}
            hover={hover === "right"}
            lastDir={settings?.last_dirs?.right ?? settings?.last_dirs?.left}
            dirKey="right"
          />
        </div>
      </div>
      <div className="card grid grid-cols-4 gap-4" data-tour="videos-details">
        <div>
          <label className="label">{t.files.home}</label>
          <input
            className="input"
            value={home}
            onChange={(e) => setHome(e.target.value)}
            placeholder="Wadi Degla"
          />
        </div>
        <div>
          <label className="label">{t.files.away}</label>
          <input
            className="input"
            value={away}
            onChange={(e) => setAway(e.target.value)}
            placeholder="Opponent"
          />
        </div>
        <div>
          <label className="label">{t.files.date}</label>
          <input
            className="input"
            type="date"
            value={date}
            onChange={(e) => setDate(e.target.value)}
          />
        </div>
        <div>
          <label className="label">{t.files.name}</label>
          <input
            className="input"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder={home && away ? `${home} vs ${away}` : "optional"}
          />
        </div>
      </div>
      <FootageWarnings left={leftInfo} right={rightInfo} />
      {error && (
        <ErrorBox
          message={error.m}
          details={error.d}
          onClose={() => setError(null)}
        />
      )}
      <div className="flex justify-end">
        <button
          className="btn btn-primary"
          disabled={busy || !left.length || !right.length}
          onClick={create}
        >
          {busy && <Spinner />} {t.files.next}
        </button>
      </div>
    </div>
  );
}
