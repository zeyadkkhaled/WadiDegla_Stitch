import { useState, type ReactNode } from "react";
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
    <div className={`h-2 w-full overflow-hidden rounded-full bg-panel2 ${className}`}>
      <div className="h-full rounded-full bg-accent transition-all" style={{ width: `${Math.round(value * 100)}%` }} />
    </div>
  );
}

export function Section({ title, children, right }: { title: string; children: ReactNode; right?: ReactNode }) {
  return (
    <div className="card">
      <div className="mb-3 flex items-center justify-between">
        <h3 className="text-sm font-semibold text-ink">{title}</h3>
        {right}
      </div>
      {children}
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
