// Guided tours: which element each spotlight points at (data-tour="...")
// and its text (strings.ts). A step whose element isn't on screen is skipped.
import type { TourStep } from "./components/Tour";
import { t } from "./strings";

export type TourName = "main" | "videos" | "sync" | "venue" | "framing" | "trim" | "export";
export const STEP_TOURS: TourName[] = ["videos", "sync", "venue", "framing", "trim", "export"];

export function tourSteps(name: TourName): TourStep[] {
  const s = t.tour.steps;
  switch (name) {
    case "main":
      return [
        { title: s.welcome.title, text: s.welcome.text, welcome: true },
        { target: "home-new-match", title: s.newMatch.title, text: s.newMatch.text },
        { target: "home-recent", title: s.recent.title, text: s.recent.text },
        { target: "nav-library", title: s.library.title, text: s.library.text },
        { target: "nav-jobs", title: s.jobs.title, text: s.jobs.text },
        { target: "home-disk", title: s.disk.title, text: s.disk.text },
        { target: "home-updates", title: s.updates.title, text: s.updates.text },
        { target: "nav-tips", title: s.tips.title, text: s.tips.text },
        { target: "nav-settings", title: s.settings.title, text: s.settings.text },
        { target: "nav-help", title: s.help.title, text: s.help.text },
      ];
    case "videos":
      return [
        { target: "videos-left", title: s.videosLeft.title, text: s.videosLeft.text },
        { target: "videos-right", title: s.videosRight.title, text: s.videosRight.text },
        { target: "videos-details", title: s.videosDetails.title, text: s.videosDetails.text },
        { target: "footage-notes", title: s.footageNotes.title, text: s.footageNotes.text },
      ];
    case "sync":
      return [
        { target: "sync-offset", title: s.syncOffset.title, text: s.syncOffset.text },
        { target: "sync-preview", title: s.syncPreview.title, text: s.syncPreview.text },
        { target: "sync-nudge", title: s.syncNudge.title, text: s.syncNudge.text },
      ];
    case "venue":
      return [
        { target: "venue-lenses", title: s.venueLenses.title, text: s.venueLenses.text },
        { target: "venue-outline-tools", title: s.venueOutline.title, text: s.venueOutline.text },
        { target: "venue-find-pitch", title: s.venueFind.title, text: s.venueFind.text },
        { target: "venue-calibrate", title: s.venueCalibrate.title, text: s.venueCalibrate.text },
      ];
    case "framing":
      return [
        { target: "framing-compare", title: s.framingCompare.title, text: s.framingCompare.text },
        { target: "framing-fill", title: s.framingFill.title, text: s.framingFill.text },
        { target: "framing-warnings", title: s.framingWarnings.title, text: s.framingWarnings.text },
        { target: "framing-confirm", title: s.framingConfirm.title, text: s.framingConfirm.text },
      ];
    case "trim":
      return [
        { target: "trim-suggested", title: s.trimSuggested.title, text: s.trimSuggested.text },
        { target: "trim-times", title: s.trimTimes.title, text: s.trimTimes.text },
        { target: "trim-clips", title: s.trimClips.title, text: s.trimClips.text },
      ];
    case "export":
      return [
        { target: "export-views", title: s.exportViews.title, text: s.exportViews.text },
        { target: "export-quality", title: s.exportQuality.title, text: s.exportQuality.text },
        { target: "export-advanced", title: s.exportAdvanced.title, text: s.exportAdvanced.text },
        { target: "export-clock", title: s.exportClock.title, text: s.exportClock.text },
        { target: "export-estimate", title: s.exportEstimate.title, text: s.exportEstimate.text },
      ];
  }
}
