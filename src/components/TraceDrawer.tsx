import { useEffect, useRef, useState } from "react";
import type { StepRecord, VerificationStatus } from "../lib/types";

interface TraceDrawerProps {
  running: boolean;
  steps: StepRecord[];
  onClear: () => void;
}

const VERIFICATION_META: Record<
  Exclude<VerificationStatus, "NotApplicable">,
  { label: string; className: string }
> = {
  Verified: {
    label: "Verified",
    className: "border-emerald-400/20 bg-emerald-400/10 text-emerald-300",
  },
  Unverified: {
    label: "Unverified",
    className: "border-amber-400/20 bg-amber-400/10 text-amber-300",
  },
  Contradicted: {
    label: "Contradicted",
    className: "border-rose-400/20 bg-rose-400/10 text-rose-300",
  },
};

function getVerificationMeta(status: StepRecord["verification"]) {
  if (!status || status === "NotApplicable") return null;
  return Object.hasOwn(VERIFICATION_META, status) ? VERIFICATION_META[status] : null;
}

function formatDuration(durationMs: StepRecord["duration_ms"]): string | null {
  if (typeof durationMs !== "number" || !Number.isFinite(durationMs) || durationMs < 0) {
    return null;
  }
  const ms = Math.round(durationMs);
  if (ms < 1000) return `${ms} ms`;
  return `${(ms / 1000).toFixed(1)} s`;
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

export function TraceDrawer({ running, steps, onClear }: TraceDrawerProps) {
  const [nowMs, setNowMs] = useState(() => Date.now());
  const [atBottom, setAtBottom] = useState(true);
  const listRef = useRef<HTMLOListElement | null>(null);

  const followLatest = useRef(true);

  useEffect(() => {
    const id = window.setInterval(() => {
      setNowMs(Date.now());
    }, 5000);
    return () => window.clearInterval(id);
  }, []);

  useEffect(() => {
    const list = listRef.current;
    if (!list) {
      followLatest.current = true;
      setAtBottom(true);
    } else if (followLatest.current) {
      list.scrollTop = list.scrollHeight;
      setAtBottom(true);
    }
  }, [steps]);

  function jumpToLatest() {
    const list = listRef.current;
    if (!list) return;
    followLatest.current = true;
    list.scrollTop = list.scrollHeight;
    setAtBottom(true);
  }

  return (
    <div
      role="region"
      aria-label="Action trace"
      className="openfall-floating animate-sheet-in w-full overflow-hidden rounded-2xl border border-white/[0.11] bg-[#141416]"
    >
      <div className="flex items-center justify-between border-b border-white/[0.06] px-4 py-2.5">
        <div className="flex items-center gap-2 text-xs">
          <span className="font-medium text-[#F5F5F7]">Action trace</span>
          <span className="rounded-md bg-white/[0.06] px-1.5 py-0.5 text-[11px] tabular-nums text-[#A1A1A6]">
            {steps.length}
          </span>
        </div>

        <div className="flex items-center gap-1">
          {steps.length > 0 && !atBottom && (
            <button
              type="button"
              onClick={jumpToLatest}
              className="rounded-md px-2 py-1 text-xs text-sky-400 transition-colors hover:bg-white/[0.05] hover:text-sky-300 focus-visible:outline focus-visible:outline-1 focus-visible:outline-white/25"
            >
              Latest
            </button>
          )}
          <button
            type="button"
            onClick={onClear}
            disabled={running || steps.length === 0}
            title={
              running
                ? "Stop the current task before clearing trace"
                : "Clear trace and reset agent history"
            }
            className="rounded-md px-2 py-1 text-xs text-[#A1A1A6] transition-colors hover:bg-white/[0.05] hover:text-[#F5F5F7] focus-visible:outline focus-visible:outline-1 focus-visible:outline-white/25 disabled:pointer-events-none disabled:opacity-40"
          >
            Clear
          </button>
        </div>
      </div>

      {steps.length === 0 ? (
        <div className="space-y-1 px-4 py-6 text-center">
          <p className="text-xs font-medium text-[#D1D1D6]">No actions yet</p>
          <p className="text-xs text-[#8E8E93]">
            Steps appear here as OpenFall observes and acts
          </p>
        </div>
      ) : (
        <ol
          ref={listRef}
          tabIndex={0}
          aria-label="Action history"
          onScroll={({ currentTarget: list }) => {
            const nearBottom = list.scrollHeight - list.clientHeight - list.scrollTop < 8;
            followLatest.current = nearBottom;
            setAtBottom(nearBottom);
          }}
          className="openfall-scroll max-h-48 divide-y divide-white/[0.05] overflow-y-auto focus-visible:outline focus-visible:outline-1 focus-visible:outline-inset focus-visible:outline-white/20"
        >
          {steps.map((item, idx) => {
            const verificationMeta = getVerificationMeta(item.verification);
            const durationLabel = formatDuration(item.duration_ms);
            return (
              <li
                key={`${item.step}-${item.timestamp_ms}-${idx}`}
                className="flex items-start gap-3 px-4 py-2.5 transition-colors hover:bg-white/[0.03]"
              >
                <span className="w-5 shrink-0 pt-0.5 text-right text-[11px] tabular-nums text-[#8E8E93]">
                  {String(item.step).padStart(2, "0")}
                </span>
                <div className="min-w-0 flex-1">
                  <div className="flex items-center justify-between gap-2">
                    <span className="min-w-0 truncate text-xs font-medium text-[#F5F5F7]">
                      {item.action_label}
                    </span>
                    <div className="flex shrink-0 items-center gap-1.5">
                      {durationLabel && (
                        <>
                          <span className="text-[11px] tabular-nums text-[#8E8E93]">
                            {durationLabel}
                          </span>
                          <span aria-hidden="true" className="text-[11px] text-[#52525B]">
                            ·
                          </span>
                        </>
                      )}
                      <span
                        className="text-[11px] tabular-nums text-[#8E8E93]"
                        title={new Date(item.timestamp_ms).toLocaleTimeString()}
                      >
                        {formatRelativeTime(item.timestamp_ms, nowMs)}
                      </span>
                    </div>
                  </div>
                  {item.detail && (
                    <p
                      className="mt-0.5 text-[11.5px] leading-relaxed text-[#A1A1A6] [overflow-wrap:anywhere]"
                      title={item.detail}
                    >
                      {item.detail}
                    </p>
                  )}
                  {verificationMeta && (
                    <div className="mt-1.5 flex items-center gap-1.5">
                      <span
                        className={`inline-flex items-center rounded-md border px-1.5 py-0.5 text-[10.5px] font-medium leading-none ${verificationMeta.className}`}
                      >
                        {verificationMeta.label}
                      </span>
                    </div>
                  )}
                </div>
              </li>
            );
          })}
        </ol>
      )}
    </div>
  );
}
