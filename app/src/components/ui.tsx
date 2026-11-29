import { useState, type ReactNode } from "react";
import gazelle from "../../assets/gazelle-gold-trim.png";
import { t } from "../strings";

export function ErrorBox({ message, details, onClose }: { message: string; details?: string | null; onClose?: () => void }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="rounded-lg border border-danger/50 bg-danger/10 p-3 text-sm">
      <div className="flex items-start gap-3">
        <div className="flex-1">
          <div className="font-medium text-danger">{t.common.error}</div>
          <div className="mt-1 text-ink">{message}</div>
        </div>
        <div className="flex gap-2">
          {details && (
            <button
              className="btn btn-sm"
              onClick={async () => {
                await navigator.clipboard.writeText(details);
                setCopied(true);
                setTimeout(() => setCopied(false), 1500);
              }}
            >
              {copied ? t.common.copied : t.common.copyDetails}
            </button>
          )}
          {onClose && (
            <button className="btn btn-sm" onClick={onClose}>
              {t.common.close}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

export function ProgressBar({ value, className = "" }: { value: number; className?: string }) {
  return (
    <div className={`relative h-2 w-full overflow-hidden rounded-full bg-panel2 ${className}`}>
      <div className="h-full rounded-full bg-accent transition-all" style={{ width: `${Math.round(value * 100)}%` }} />
      {value > 0 && value < 1 && <div className="shimmer absolute inset-0" />}
    </div>
  );
}

export function Section({
  title,
  children,
  right,
  icon,
  tour,
  ready,
}: {
  title: string;
  children: ReactNode;
  right?: ReactNode;
  icon?: ReactNode;
  tour?: string;
  /** false while its content is still loading (the guided tour waits). */
  ready?: boolean;
}) {
  return (
    <div className="card" data-tour={tour} data-tour-ready={ready === undefined ? undefined : ready ? "true" : "false"}>
      <div className="mb-4 flex items-center justify-between gap-3">
        <h3 className="flex items-center gap-2 text-base font-semibold text-ink">
          {icon && <span className="text-accent">{icon}</span>}
          {title}
        </h3>
        {right}
      </div>
      {children}
    </div>
  );
}

/** The golden gazelle, gently pulsing: used while calibrating / exporting. */
export function GazelleLoader({ label, size = 40 }: { label?: string; size?: number }) {
  return (
    <span className="inline-flex items-center gap-3">
      <img src={gazelle} alt="" className="gazelle-busy" style={{ height: size }} />
      {label && <span className="text-sm text-muted">{label}</span>}
    </span>
  );
}

/** Empty state with the gazelle. */
export function EmptyState({ title, text, action }: { title: string; text?: string; action?: ReactNode }) {
  return (
    <div className="card flex flex-col items-center gap-3 py-12 text-center">
      <img src={gazelle} alt="" className="h-20 opacity-80" />
      <div className="font-display text-lg font-semibold">{title}</div>
      {text && <p className="max-w-md text-sm text-muted">{text}</p>}
      {action}
    </div>
  );
}

export function Spinner() {
  return <span className="inline-block h-4 w-4 animate-spin rounded-full border-2 border-muted border-t-accent" />;
}

export function Confidence({ value }: { value: number }) {
  const pct = Math.round(value * 100);
  const color = value >= 0.75 ? "bg-accent" : value >= 0.45 ? "bg-warn" : "bg-danger";
  return (
    <span className="inline-flex items-center gap-2">
      <span className="h-2 w-24 overflow-hidden rounded-full bg-panel2">
        <span className={`block h-full ${color}`} style={{ width: `${pct}%` }} />
      </span>
      <span className="text-sm tabular-nums">{pct}%</span>
    </span>
  );
}
