import { useEffect, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, type AppInfo } from "../api";
import { theme } from "../theme";
import crest from "../../assets/club-crest.png";
import gazelle from "../../assets/gazelle-gold-trim.png";
import { Section } from "../components/ui";

const NOTICES = [
  {
    name: "reco video-stitcher",
    license: "AGPL-3.0-only",
    url: "https://github.com/reco-project/video-stitcher",
    note: "The stitching engine this app is built on. Thank you to the reco project.",
  },
  {
    name: "Gyroflow lens profile database",
    license: "CC0-1.0",
    url: "https://github.com/gyroflow/lens_profiles",
    note: "Lens calibrations for thousands of cameras and phones.",
  },
  { name: "FFmpeg", license: "GPL (build used)", url: "https://ffmpeg.org", note: "Video decoding and encoding." },
  { name: "ONNX Runtime / DirectML", license: "MIT", url: "https://onnxruntime.ai", note: "Runs the AI model for the broadcast view." },
  { name: "YOLO26 model (via reco)", license: "AGPL-3.0", url: "https://github.com/ultralytics/ultralytics", note: "Player and ball detection." },
  { name: "Tauri, React, Tailwind CSS", license: "MIT / Apache-2.0", url: "https://tauri.app", note: "Desktop shell and user interface." },
  { name: "Inter and Outfit fonts", license: "OFL-1.1", url: "https://fontsource.org", note: "Typefaces, bundled with the app." },
  { name: "Lucide icons", license: "ISC", url: "https://lucide.dev", note: "Icons." },
  { name: "DejaVu Sans", license: "DejaVu / Bitstream Vera", url: "https://dejavu-fonts.github.io", note: "Font of the match clock." },
];

export default function AboutPage() {
  const [info, setInfo] = useState<AppInfo | null>(null);
  useEffect(() => {
    api.appInfo().then(setInfo);
  }, []);
  return (
    <div className="space-y-5">
      <div className="flex items-center gap-4">
        <img src={crest} alt="Wadi Degla SC" className="h-20 w-auto drop-shadow-lg" />
        <div>
          <h1 className="text-2xl font-semibold">{theme.appName}</h1>
          <div className="text-sm">{theme.club}</div>
          <div className="flex items-center gap-2 text-sm text-muted">
            <img src={gazelle} alt="" className="h-6" />
            Version {info?.version} · engine {info?.engine_version} · {info?.lens_profiles} lens profiles
          </div>
        </div>
      </div>
      <Section title="Licence">
        <p className="text-sm text-muted">
          {theme.appName} is free software under the GNU Affero General Public License v3.0 (AGPL-3.0-only). You may use, study, share and
          change it. If you distribute it or offer it over a network, you must also offer its source code.
        </p>
        <button className="btn btn-sm mt-3" onClick={() => info && openUrl(info.source_url)}>
          Source code
        </button>
      </Section>
      <Section title="Built with">
        <ul className="space-y-3 text-sm">
          {NOTICES.map((n) => (
            <li key={n.name}>
              <button className="font-medium text-accent hover:underline" onClick={() => openUrl(n.url)}>
                {n.name}
              </button>{" "}
              <span className="chip ml-1">{n.license}</span>
              <div className="text-muted">{n.note}</div>
            </li>
          ))}
        </ul>
      </Section>
      <Section title="Files">
        <div className="space-y-1 text-xs text-muted">
          <div>Library: {info?.library_dir}</div>
          <div>Logs: {info?.log_dir}</div>
        </div>
      </Section>
    </div>
  );
}
