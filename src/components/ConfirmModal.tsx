import { useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  Loading03Icon,
  SecurityCheckIcon,
} from "@hugeicons/core-free-icons";
import type { ConfirmDecision, ConfirmRequest } from "../lib/types";

interface ConfirmModalProps {
  request: ConfirmRequest;
  onDecision: (requestId: string, decision: ConfirmDecision) => Promise<void> | void;
}

const FOCUS_RING =
  "focus-visible:outline focus-visible:outline-1 focus-visible:outline-white/25 focus-visible:outline-offset-0";

export function ConfirmModal({ request, onDecision }: ConfirmModalProps) {
  const [submitting, setSubmitting] = useState<ConfirmDecision | null>(null);

  async function handleChoose(decision: ConfirmDecision) {
    if (submitting) return;
    setSubmitting(decision);
    try {
      await onDecision(request.request_id, decision);
    } finally {
      setSubmitting(null);
    }
  }

  return (
    <div
      role="alertdialog"
      aria-busy={submitting !== null}
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          void handleChoose("cancel");
        }
      }}
      aria-labelledby="openfall-confirm-title"
      aria-describedby="openfall-confirm-reason"
      className="openfall-floating animate-sheet-in w-full rounded-2xl border border-white/[0.11] bg-[#141416] p-4"
    >
      <div
        tabIndex={0}
        aria-label="Action details"
        className="openfall-scroll flex max-h-40 items-start gap-3 overflow-y-auto [overflow-wrap:anywhere]"
      >
        <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-amber-400/10 text-amber-400">
          <HugeiconsIcon icon={SecurityCheckIcon} className="h-4 w-4" strokeWidth={1.5} />
        </div>

        <div className="min-w-0 flex-1 space-y-2">
          <div className="flex items-center justify-between gap-2">
            <h2
              id="openfall-confirm-title"
              className="min-w-0 text-[13px] font-medium text-[#F5F5F7]"
            >
              {request.action_label}
            </h2>
            <span className="shrink-0 text-xs text-amber-400/90">
              Approval required
            </span>
          </div>

          {request.detail && (
            <p className="whitespace-pre-wrap break-words rounded-lg border border-white/[0.06] bg-[#0B0B0D] px-3 py-2 text-[11.5px] leading-relaxed text-[#E5E5EA]">
              {request.detail}
            </p>
          )}

          <p
            id="openfall-confirm-reason"
            className="text-xs leading-relaxed text-[#A1A1A6]"
          >
            {request.reason}
          </p>
        </div>
      </div>

      <div className="mt-3.5 flex items-center justify-between gap-2 border-t border-white/[0.06] pt-3">
        <button
          autoFocus
          type="button"
          title="Cancel (Esc)"
          disabled={submitting !== null}
          onClick={() => void handleChoose("cancel")}
          className={`inline-flex h-8 shrink-0 items-center gap-1.5 rounded-lg border border-white/[0.08] bg-transparent px-2.5 text-xs font-medium text-rose-400 transition-[color,background-color,border-color,transform] duration-100 hover:border-rose-400/30 hover:bg-rose-400/10 active:scale-[0.97] disabled:opacity-40 ${FOCUS_RING}`}
        >
          {submitting === "cancel" && (
            <HugeiconsIcon icon={Loading03Icon} className="h-3.5 w-3.5 animate-spin" strokeWidth={1.75} />
          )}
          Cancel
        </button>

        <div className="flex items-center gap-2">
          <button
            type="button"
            disabled={submitting !== null}
            onClick={() => void handleChoose("allow_task")}
            className={`inline-flex h-8 shrink-0 items-center gap-1.5 rounded-lg border border-white/[0.08] bg-[#1F1F24] px-2.5 text-xs font-medium text-[#F5F5F7] transition-[background-color,transform] duration-100 hover:bg-[#27272C] active:scale-[0.97] disabled:opacity-40 ${FOCUS_RING}`}
          >
            {submitting === "allow_task" && (
              <HugeiconsIcon icon={Loading03Icon} className="h-3.5 w-3.5 animate-spin" strokeWidth={1.75} />
            )}
            Allow for task
          </button>

          <button
            type="button"
            disabled={submitting !== null}
            onClick={() => void handleChoose("allow_once")}
            className={`inline-flex h-8 shrink-0 items-center gap-1.5 rounded-lg bg-[#F5F5F7] px-3 text-xs font-medium text-[#0E0E10] shadow-[inset_0_0.5px_0_rgba(255,255,255,0.65)] transition-[background-color,transform] duration-100 hover:bg-white active:scale-[0.97] disabled:opacity-40 ${FOCUS_RING}`}
          >
            {submitting === "allow_once" && (
              <HugeiconsIcon icon={Loading03Icon} className="h-3.5 w-3.5 animate-spin" strokeWidth={1.75} />
            )}
            Allow once
          </button>
        </div>
      </div>
    </div>
  );
}
