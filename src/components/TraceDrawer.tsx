import { useEffect, useRef, useState } from "react";
import type { StepRecord } from "../lib/types";

interface TraceDrawerProps {
  steps: StepRecord[];
  onClear: () => void;
}

function formatRelativeTime(timestampMs: number, nowMs: number): string {
  const diffSec = Math.max(0, Math.floor((nowMs - timestampMs) / 1000));
  if (diffSec < 3) return "just now";
  if (diffSec < 60) return `${diffSec}s ago`;
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return `${diffMin}m ago`;
  const diffHr = Math.floor(diffMin / 60);
  return `${diffHr}h ago`;
}

export function TraceDrawer({ steps, onClear }: TraceDrawerProps) {
  const [nowMs, setNowMs] = useState(() => Date.now());
  const listEndRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const id = window.setInterval(() => {
      setNowMs(Date.now());
    }, 5000);
    return () => window.clearInterval(id);
  }, []);

  useEffect(() => {
    listEndRef.current?.scrollIntoView({ behavior: "smooth", block: "end" });
  }, [steps.length]);

  return (
    <div className="animate-fade-in-up w-full overflow-hidden rounded-xl border border-white/[0.08] bg-[#151517] shadow-[0_8px_24px_rgba(0,0,0,0.45)]">
      <div className="flex items-center justify-between border-b border-white/[0.08] px-3 py-2">
        <div className="flex items-center gap-2 text-xs">
          <span className="font-medium text-zinc-200">Action trace</span>
          <span className="font-mono text-[11px] tabular-nums text-zinc-500">
            {steps.length}
          </span>
        </div>

        <button
          type="button"
          onClick={onClear}
          disabled={steps.length === 0}
          title="Clear trace and reset agent history"
          className="rounded px-1.5 py-0.5 text-xs text-zinc-400 transition-colors hover:text-zinc-100 focus-visible:outline focus-visible:outline-1 focus-visible:outline-white/25 disabled:pointer-events-none disabled:opacity-40"
        >
          Clear
        </button>
      </div>

      {steps.length === 0 ? (
        <div className="px-4 py-6 text-center">
          <p className="text-xs text-zinc-500">No actions yet</p>
        </div>
      ) : (
        <ol className="openfall-scroll max-h-52 divide-y divide-white/[0.04] overflow-y-auto">
          {steps.map((item, idx) => (
            <li
              key={`${item.step}-${item.timestamp_ms}-${idx}`}
              className="flex items-start gap-3 px-3 py-2 transition-colors hover:bg-[#1E1E22]"
            >
              <span className="w-5 shrink-0 pt-0.5 text-right font-mono text-[11px] tabular-nums text-zinc-500">
                {String(item.step).padStart(2, "0")}
              </span>
              <div className="min-w-0 flex-1">
                <div className="flex items-baseline justify-between gap-2">
                  <span className="truncate text-xs font-medium text-zinc-100">
                    {item.action_label}
                  </span>
                  <span className="shrink-0 font-mono text-[11px] tabular-nums text-zinc-500">
                    {formatRelativeTime(item.timestamp_ms, nowMs)}
                  </span>
                </div>
                {item.detail && (
                  <p
                    className="mt-0.5 truncate text-[11px] text-zinc-400"
                    title={item.detail}
                  >
                    {item.detail}
                  </p>
                )}
              </div>
            </li>
          ))}
          <div ref={listEndRef} />
        </ol>
      )}
    </div>
  );
}
