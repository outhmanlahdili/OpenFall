import { useState } from "react";
import { ShieldAlert } from "lucide-react";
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
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.preventDefault();
          void handleChoose("cancel");
        }
      }}
      aria-labelledby="openfall-confirm-title"
      aria-describedby="openfall-confirm-reason"
      className="animate-fade-in-up w-full rounded-xl border border-amber-400/25 bg-[#151517] p-3 shadow-[0_8px_24px_rgba(0,0,0,0.45)]"
    >
      <div tabIndex={0} aria-label="Action details" className="openfall-scroll flex max-h-40 items-start gap-2 overflow-y-auto [overflow-wrap:anywhere]">
        <ShieldAlert
          className="mt-0.5 h-4 w-4 shrink-0 text-amber-400"
          strokeWidth={1.5}
        />

        <div className="min-w-0 flex-1 space-y-2">
          <div className="flex items-center justify-between gap-2">
            <h2
              id="openfall-confirm-title"
              className="min-w-0 text-[13px] font-medium text-zinc-100"
            >
              {request.action_label}
            </h2>
            <span className="shrink-0 text-xs font-medium text-amber-400">
              Confirm
            </span>
          </div>

          {request.detail && (
            <p className="whitespace-pre-wrap break-words rounded-lg border border-white/[0.08] bg-[#0E0E10] px-2 py-1.5 font-mono text-[11px] text-zinc-200">
              {request.detail}
            </p>
          )}

          <p
            id="openfall-confirm-reason"
            className="text-xs leading-relaxed text-zinc-400"
          >
            {request.reason}
          </p>
        </div>
      </div>

      <div className="mt-3 flex items-center justify-end gap-2">
        <button
          autoFocus
          type="button"
          disabled={submitting !== null}
          onClick={() => void handleChoose("cancel")}
          className={`h-8 rounded-lg border border-white/[0.08] px-3 text-xs font-medium text-rose-400 transition-colors hover:border-rose-400/30 hover:bg-rose-400/10 disabled:opacity-40 ${FOCUS_RING}`}
        >
          Cancel
        </button>

        <button
          type="button"
          disabled={submitting !== null}
          onClick={() => void handleChoose("allow_task")}
          className={`h-8 rounded-lg border border-white/[0.08] bg-[#1E1E22] px-3 text-xs font-medium text-zinc-200 transition-colors hover:border-white/20 disabled:opacity-40 ${FOCUS_RING}`}
        >
          Allow for task
        </button>

        <button
          type="button"
          disabled={submitting !== null}
          onClick={() => void handleChoose("allow_once")}
          className={`h-8 rounded-lg bg-zinc-100 px-3 text-xs font-medium text-zinc-950 transition-colors hover:bg-white disabled:opacity-40 ${FOCUS_RING}`}
        >
          Allow once
        </button>
      </div>
    </div>
  );
}
