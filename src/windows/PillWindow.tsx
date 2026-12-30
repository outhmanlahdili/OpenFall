import { type FormEvent, type KeyboardEvent, useEffect, useRef, useState } from "react";
import {
  AlertCircle,
  ArrowUp,
  ListOrdered,
  Loader2,
  Mic,
  Pause,
  Play,
  Settings,
  Square,
  X,
  Zap,
} from "lucide-react";
import { ConfirmModal } from "../components/ConfirmModal";
import { TraceDrawer } from "../components/TraceDrawer";
import {
  openSettingsWindow,
  pauseTask,
  resizePill,
  respondConfirmation,
  resumeTask,
  startTask,
  startVoiceRecording,
  stopTask,
  stopVoiceRecording,
} from "../lib/tauri";
import type { AgentPhase, ConfirmDecision } from "../lib/types";
import { useAgentStore } from "../store/agentStore";

const PHASE_META: Record<AgentPhase, { label: string; dot: string }> = {
  idle: { label: "Ready", dot: "bg-emerald-400" },
  listening: { label: "Listening", dot: "bg-sky-400 animate-live-dot" },
  observing: { label: "Observing", dot: "bg-sky-400" },
  thinking: { label: "Thinking", dot: "bg-amber-400" },
  confirming: { label: "Waiting for confirmation", dot: "bg-amber-400" },
  acting: { label: "Acting", dot: "bg-sky-400 animate-live-dot" },
  paused: { label: "Paused", dot: "bg-zinc-500" },
  done: { label: "Done", dot: "bg-emerald-400" },
  error: { label: "Error", dot: "bg-rose-400" },
};

const WAVE_WEIGHTS = [0.55, 0.95, 1.0, 0.72];

const FOCUS_RING =
  "focus-visible:outline focus-visible:outline-1 focus-visible:outline-white/25 focus-visible:outline-offset-0";

export function PillWindow() {
  const [command, setCommand] = useState("");
  const [localError, setLocalError] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);

  const status = useAgentStore((s) => s.status);
  const running = useAgentStore((s) => s.overlayActive);
  const steps = useAgentStore((s) => s.steps);
  const pendingConfirm = useAgentStore((s) => s.pendingConfirm);
  const voice = useAgentStore((s) => s.voice);
  const settings = useAgentStore((s) => s.settings);
  const traceOpen = useAgentStore((s) => s.traceOpen);
  const dismissedError = useAgentStore((s) => s.dismissedError);

  const initListeners = useAgentStore((s) => s.initListeners);
  const toggleTraceOpen = useAgentStore((s) => s.toggleTraceOpen);
  const clearSteps = useAgentStore((s) => s.clearSteps);
  const setPendingConfirm = useAgentStore((s) => s.setPendingConfirm);
  const dismissError = useAgentStore((s) => s.dismissError);

  useEffect(() => {
    return initListeners();
  }, [initListeners]);

  // Dynamically resize the pill window when trace drawer, confirm modal, or error banner changes height.
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    let lastHeight = 0;
    const syncSize = () => {
      const nextHeight = Math.max(76, Math.min(480, Math.ceil(el.scrollHeight)));
      if (nextHeight !== lastHeight) {
        lastHeight = nextHeight;
        void resizePill(nextHeight).catch(() => {});
      }
    };
    syncSize();
    const observer = new ResizeObserver(syncSize);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  // Populate input whenever a voice transcript arrives
  useEffect(() => {
    if (voice.state === "idle" && voice.transcript && voice.transcript.trim()) {
      setCommand(voice.transcript.trim());
      inputRef.current?.focus();
    }
  }, [voice.state, voice.transcript]);

  const phase = status.phase;
  const meta = PHASE_META[phase];
  const isActive =
    phase === "listening" ||
    phase === "observing" ||
    phase === "thinking" ||
    phase === "confirming" ||
    phase === "acting";
  const isPaused = phase === "paused" && running;
  const showControls = isActive || isPaused;

  const isRecording = voice.state === "recording";
  const isTranscribing = voice.state === "transcribing";
  const clampedLevel = Math.min(1, Math.max(0.08, voice.level || 0));

  const visibleError =
    localError ??
    (status.error_message && status.error_message !== dismissedError
      ? status.error_message
      : null);

  const stepCurrent = String(status.steps_completed).padStart(2, "0");
  const stepLimit = String(settings.max_steps || 25).padStart(2, "0");

  async function handleSubmit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const prompt = command.trim();
    if (!prompt || showControls || isRecording || isTranscribing) return;
    setLocalError(null);
    setCommand("");
    inputRef.current?.blur();
    try {
      await startTask(prompt);
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : String(err));
      setCommand(prompt);
      inputRef.current?.focus();
    }
  }

  function handleInputKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (e.nativeEvent.isComposing) return;
    if (e.key === "Escape") {
      if (command.length > 0) {
        e.preventDefault();
        e.stopPropagation();
        setCommand("");
      } else {
        inputRef.current?.blur();
      }
    }
  }

  async function handleVoiceToggle() {
    setLocalError(null);
    try {
      if (isRecording) {
        const transcript = await stopVoiceRecording();
        if (transcript && transcript.trim()) {
          setCommand(transcript.trim());
          inputRef.current?.focus();
        }
      } else if (!isTranscribing) {
        await startVoiceRecording();
      }
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handlePauseResume() {
    setLocalError(null);
    try {
      if (isPaused) {
        await resumeTask();
      } else {
        await pauseTask();
      }
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleStop() {
    setLocalError(null);
    try {
      await stopTask();
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleConfirmDecision(requestId: string, decision: ConfirmDecision) {
    setLocalError(null);
    try {
      await respondConfirmation(requestId, decision);
      setPendingConfirm(null);
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleOpenSettings() {
    setLocalError(null);
    try {
      await openSettingsWindow();
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : String(err));
    }
  }

  const tooltip = status.last_action
    ? `${meta.label} — ${status.last_action}`
    : meta.label;

  return (
    <div
      ref={containerRef}
      onKeyDown={(event) => {
        if (event.key === "Escape" && traceOpen && !pendingConfirm && !event.nativeEvent.isComposing) {
          event.preventDefault();
          toggleTraceOpen();
          inputRef.current?.focus();
        }
      }}
      className="openfall-scroll flex max-h-[480px] w-full flex-col items-center gap-2 overflow-y-auto p-2 [&>*]:shrink-0"
    >
      {/* Floating matte command bar */}
      <form
        aria-label={tooltip}
        onSubmit={(e) => void handleSubmit(e)}
        data-tauri-drag-region
        className="openfall-floating flex h-[52px] w-full max-w-[524px] items-center gap-2 rounded-2xl border border-white/[0.10] bg-[#141416]/96 px-2.5 backdrop-blur-xl transition-[border-color] duration-150 focus-within:border-white/[0.20]"
      >
        {/* Flat identity mark + live status dot */}
        <div
          className="flex shrink-0 cursor-grab items-center gap-2 pl-1 pr-0.5 select-none active:cursor-grabbing"
          data-tauri-drag-region
          title={tooltip}
        >
          <Zap
            className="h-4 w-4 text-[#F5F5F7]"
            strokeWidth={1.5}
            data-tauri-drag-region
          />
          <span
            className={`h-1.5 w-1.5 rounded-full transition-colors ${meta.dot}`}
            title={tooltip}
            data-tauri-drag-region
          />
        </div>

        {/* Command input */}
        <input
          ref={inputRef}
          aria-label="Desktop task"
          readOnly={showControls || isRecording || isTranscribing}
          type="text"
          value={command}
          onChange={(e) => setCommand(e.target.value)}
          onKeyDown={handleInputKeyDown}
          placeholder={
            isRecording
              ? "Listening"
              : isTranscribing
                ? "Transcribing"
                : showControls
                  ? status.last_action || meta.label
                  : "Ask OpenFall"
          }
          className="min-w-0 flex-1 bg-transparent px-1 text-sm text-[#F5F5F7] placeholder-[#8E8E93] outline-none"
        />

        {/* Right action cluster */}
        <div className="flex shrink-0 items-center gap-1">
          {showControls && (
            <span
              className="rounded-md bg-white/[0.05] px-1.5 py-0.5 font-mono text-[11px] tabular-nums text-[#A1A1A6]"
              title={`Step ${status.steps_completed} of ${settings.max_steps || 25}`}
            >
              {stepCurrent}/{stepLimit}
            </span>
          )}

          {/* Voice toggle */}
          <button
            type="button"
            onClick={() => void handleVoiceToggle()}
            disabled={isTranscribing || (showControls && !isRecording)}
            aria-label={isRecording ? "Stop recording" : "Voice input"}
            title={
              isRecording
                ? "Stop recording"
                : isTranscribing
                  ? "Transcribing"
                  : `Voice input (${settings.ptt_hotkey || "Ctrl+Space"})`
            }
            className={`flex h-8 w-8 items-center justify-center rounded-lg transition-[color,background-color,transform] duration-150 active:scale-[0.96] disabled:opacity-40 ${FOCUS_RING} ${
              isRecording
                ? "bg-sky-400/15 text-sky-400"
                : isTranscribing
                  ? "bg-[#1F1F23] text-sky-400"
                  : "text-[#A1A1A6] hover:bg-[#1F1F23] hover:text-[#F5F5F7]"
            }`}
          >
            {isRecording ? (
              <span className="flex h-4 items-center gap-[2px]" aria-label="Recording audio">
                {WAVE_WEIGHTS.map((weight, idx) => (
                  <span
                    key={idx}
                    style={{
                      height: `${Math.round(Math.max(4, Math.min(14, 4 + clampedLevel * 10 * weight)))}px`,
                    }}
                    className="w-[2px] rounded-full bg-sky-400 transition-[height] duration-75"
                  />
                ))}
              </span>
            ) : isTranscribing ? (
              <Loader2 className="h-4 w-4 animate-spin" strokeWidth={1.5} />
            ) : (
              <Mic className="h-4 w-4" strokeWidth={1.5} />
            )}
          </button>

          {/* Run or pause/stop controls */}
          {showControls ? (
            <>
              <button
                type="button"
                disabled={phase === "confirming"}
                onClick={() => void handlePauseResume()}
                aria-label={isPaused ? "Resume task" : "Pause task"}
                title={isPaused ? "Resume task" : "Pause task"}
                className={`flex h-8 w-8 items-center justify-center rounded-lg text-[#A1A1A6] transition-[color,background-color,transform] duration-150 hover:bg-[#1F1F23] hover:text-[#F5F5F7] active:scale-[0.96] disabled:opacity-40 ${FOCUS_RING}`}
              >
                {isPaused ? (
                  <Play className="h-4 w-4" strokeWidth={1.5} />
                ) : (
                  <Pause className="h-4 w-4" strokeWidth={1.5} />
                )}
              </button>
              <button
                type="button"
                onClick={() => void handleStop()}
                aria-label="Stop task"
                title="Stop task (Esc twice)"
                className={`flex h-8 w-8 items-center justify-center rounded-lg text-rose-400 transition-[color,background-color,transform] duration-150 hover:bg-rose-400/15 active:scale-[0.96] ${FOCUS_RING}`}
              >
                <Square className="h-4 w-4" strokeWidth={1.5} />
              </button>
            </>
          ) : (
            <button
              type="submit"
              disabled={!command.trim() || isRecording || isTranscribing}
              aria-label="Run task"
              title="Run task (Enter)"
              className={`flex h-8 w-8 items-center justify-center rounded-lg transition-[color,background-color,transform] duration-150 active:scale-[0.96] ${FOCUS_RING} ${
                command.trim()
                  ? "bg-[#F5F5F7] text-[#0E0E10] shadow-[inset_0_0.5px_0_rgba(255,255,255,0.6)] hover:bg-white"
                  : "bg-white/[0.05] text-[#6E6E73]"
              }`}
            >
              <ArrowUp className="h-4 w-4" strokeWidth={1.75} />
            </button>
          )}

          {/* Subtle divider separating task controls from utilities */}
          <span aria-hidden="true" className="mx-0.5 h-4 w-px bg-white/[0.08]" />

          {/* Trace drawer toggle */}
          <button
            type="button"
            onClick={toggleTraceOpen}
            aria-label={traceOpen ? "Hide action trace" : "Show action trace"}
            aria-expanded={traceOpen}
            title={traceOpen ? "Hide action trace" : "Show action trace"}
            className={`flex h-8 items-center justify-center gap-1.5 rounded-lg transition-[color,background-color,transform] duration-150 active:scale-[0.96] ${FOCUS_RING} ${
              steps.length > 0 ? "px-2" : "w-8"
            } ${
              traceOpen
                ? "bg-[#1F1F23] text-[#F5F5F7]"
                : "text-[#A1A1A6] hover:bg-[#1F1F23] hover:text-[#F5F5F7]"
            }`}
          >
            <ListOrdered className="h-4 w-4 shrink-0" strokeWidth={1.5} />
            {steps.length > 0 && (
              <span className="font-mono text-[11px] tabular-nums text-[#A1A1A6]">
                {steps.length > 99 ? "99+" : steps.length}
              </span>
            )}
          </button>

          {/* Settings button */}
          <button
            type="button"
            onClick={() => void handleOpenSettings()}
            aria-label="Open settings"
            title="Open settings"
            className={`flex h-8 w-8 items-center justify-center rounded-lg text-[#A1A1A6] transition-[color,background-color,transform] duration-150 hover:bg-[#1F1F23] hover:text-[#F5F5F7] active:scale-[0.96] ${FOCUS_RING}`}
          >
            <Settings className="h-4 w-4" strokeWidth={1.5} />
          </button>
        </div>
      </form>

      {phase === "paused" && !running && !status.error_message && (
        <p
          role="status"
          className="openfall-floating openfall-scroll animate-fade-in-up max-h-24 w-full max-w-[524px] overflow-y-auto rounded-xl border border-white/[0.08] bg-[#161618]/96 px-3.5 py-2.5 text-xs leading-relaxed text-[#F5F5F7] [overflow-wrap:anywhere]"
        >
          {status.last_action} Start a new task with the missing details.
        </p>
      )}

      {/* Dismissible error strip */}
      {visibleError && (
        <div
          role="alert"
          className="openfall-floating animate-fade-in-up flex w-full max-w-[524px] items-start gap-2.5 rounded-xl border border-rose-400/20 bg-[#1B1315]/96 px-3.5 py-2.5 text-xs text-rose-200"
        >
          <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-rose-400" strokeWidth={1.5} />
          <span className="openfall-scroll max-h-20 min-w-0 flex-1 overflow-y-auto leading-relaxed [overflow-wrap:anywhere]">
            {visibleError === "double_esc" || visibleError === "user_stopped"
              ? "Task stopped. Enter a command to start again."
              : visibleError === "mouse_takeover"
                ? "Mouse movement stopped the task. Enter a command to start again."
                : visibleError}
          </span>
          <button
            type="button"
            onClick={() => {
              if (localError) {
                setLocalError(null);
              } else {
                dismissError();
              }
            }}
            aria-label="Dismiss error"
            title="Dismiss error"
            className={`flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-rose-300/70 transition-colors hover:bg-white/[0.06] hover:text-rose-100 ${FOCUS_RING}`}
          >
            <X className="h-4 w-4" strokeWidth={1.5} />
          </button>
        </div>
      )}

      {/* Safety confirmation modal */}
      {pendingConfirm && (
        <div className="w-full max-w-[524px]">
          <ConfirmModal
            key={pendingConfirm.request_id}
            request={pendingConfirm}
            onDecision={handleConfirmDecision}
          />
        </div>
      )}

      {/* Collapsible action trace drawer */}
      {traceOpen && !pendingConfirm && (
        <div className="w-full max-w-[524px]">
          <TraceDrawer running={running} steps={steps} onClear={() => void clearSteps()} />
        </div>
      )}
    </div>
  );
}
