import { type FormEvent, type KeyboardEvent, type MouseEvent, useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  AlertCircleIcon,
  ArrowUp02Icon,
  Cancel01Icon,
  HistoryIcon,
  Loading03Icon,
  Mic01Icon,
  PauseIcon,
  PlayIcon,
  Settings02Icon,
  StopIcon,
} from "@hugeicons/core-free-icons";
import { ConfirmModal } from "../components/ConfirmModal";
import { TraceDrawer } from "../components/TraceDrawer";
import { VoiceGlow } from "../components/VoiceGlow";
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
  idle: { label: "Ready", dot: "bg-white/85" },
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
const EQ_BAND_INDICES = [1, 3, 4, 6];

const FOCUS_RING =
  "focus-visible:outline focus-visible:outline-1 focus-visible:outline-white/25 focus-visible:outline-offset-0";

function startWindowDrag(e: MouseEvent<HTMLElement>) {
  if (e.button !== 0) return;
  const target = e.target as HTMLElement | null;
  if (target?.closest("button, a, [data-no-drag]")) return;
  const inputEl = target?.closest("input");
  if (inputEl && !inputEl.readOnly) return;
  e.preventDefault();
  void getCurrentWindow().startDragging().catch(() => {});
}

export function PillWindow() {
  const [command, setCommand] = useState("");
  const [lastPrompt, setLastPrompt] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);
  const [localErrorSource, setLocalErrorSource] = useState<"task" | "other" | null>(null);
  const [starting, setStarting] = useState(false);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const traceButtonRef = useRef<HTMLButtonElement | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const lastTranscriptSeqRef = useRef(0);
  const voiceLevelRef = useRef(0);
  const voiceBandsRef = useRef<number[] | null>(null);

  const status = useAgentStore((s) => s.status);
  const running = useAgentStore((s) => s.overlayActive);
  const steps = useAgentStore((s) => s.steps);
  const pendingConfirm = useAgentStore((s) => s.pendingConfirm);
  const voice = useAgentStore((s) => s.voice);
  const voiceTranscriptSeq = useAgentStore((s) => s.voiceTranscriptSeq);
  const settings = useAgentStore((s) => s.settings);
  const traceOpen = useAgentStore((s) => s.traceOpen);
  const dismissedError = useAgentStore((s) => s.dismissedError);

  const initListeners = useAgentStore((s) => s.initListeners);
  const toggleTraceOpen = useAgentStore((s) => s.toggleTraceOpen);
  const clearSteps = useAgentStore((s) => s.clearSteps);
  const setPendingConfirm = useAgentStore((s) => s.setPendingConfirm);
  const dismissError = useAgentStore((s) => s.dismissError);

  useEffect(() => {
    return initListeners((message) => {
      setLocalError(message);
      setLocalErrorSource("other");
    });
  }, [initListeners]);

  // Dynamically resize the pill window when trace drawer, confirm modal, or error banner changes height.
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    let lastHeight = 0;
    const syncSize = () => {
      const nextHeight = Math.max(60, Math.min(480, Math.ceil(el.scrollHeight)));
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

  // Populate input only for Push to Talk dictations while idle.
  useEffect(() => {
    if (voiceTranscriptSeq === lastTranscriptSeqRef.current) return;
    if (voice.live_session || voice.state !== "idle" || !voice.transcript?.trim()) return;
    lastTranscriptSeqRef.current = voiceTranscriptSeq;
    if (!showControls) {
      setCommand(voice.transcript.trim());
      inputRef.current?.focus();
    }
  }, [voiceTranscriptSeq, voice.live_session, voice.state, voice.transcript, showControls]);

  const isLiveSession = Boolean(
    voice.live_session && (voice.state === "recording" || voice.state === "transcribing")
  );
  const isRecording = voice.state === "recording";

  const micActive = isLiveSession || isRecording;
  useEffect(() => {
    if (isActive || micActive) {
      setLocalError(null);
      setLocalErrorSource(null);
    }
  }, [isActive, micActive]);

  const isTranscribing = voice.state === "transcribing";
  const isLiveVoiceMode = (settings.voice_mode ?? "live") === "live";
  const canSubmit = Boolean(command.trim()) && !isRecording && !isTranscribing && !starting;
  const clampedLevel = Math.min(1, Math.max(0.08, voice.level || 0));

  useEffect(() => {
    const activeAudio = isRecording || isLiveSession;
    voiceLevelRef.current = activeAudio ? Math.max(0.08, voice.level || 0) : 0;
    voiceBandsRef.current =
      activeAudio && Array.isArray(voice.bands) && voice.bands.length >= 7
        ? voice.bands
        : null;
  }, [isRecording, isLiveSession, voice.level, voice.bands]);

  const visibleError =
    localError ??
    (status.error_message && status.error_message !== dismissedError
      ? status.error_message
      : null);

  const isStopNotice =
    visibleError === "double_esc" ||
    visibleError === "user_stopped" ||
    visibleError === "voice_stop" ||
    visibleError === "mouse_takeover";

  const errorSuggestsSettings =
    Boolean(visibleError) &&
    !isStopNotice &&
    /api[_\s-]?key|credential|unauthorized|401|403|provider|settings|model\b.*not found/i.test(
      visibleError ?? ""
    );

  const canRetryError = Boolean(
    visibleError &&
      !isStopNotice &&
      !showControls &&
      lastPrompt &&
      !starting &&
      (!localError || localErrorSource === "task")
  );

  const stepCurrent = String(status.steps_completed).padStart(2, "0");
  const stepLimit = String(settings.max_steps || 25).padStart(2, "0");

  async function runPrompt(prompt: string) {
    if (!prompt || showControls || isRecording || isTranscribing || starting) return;
    setStarting(true);
    setLocalError(null);
    setLocalErrorSource(null);
    setLastPrompt(prompt);
    setCommand("");
    inputRef.current?.blur();
    try {
      await startTask(prompt);
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : String(err));
      setLocalErrorSource("task");
      setCommand(prompt);
      inputRef.current?.focus();
    } finally {
      setStarting(false);
    }
  }

  async function handleSubmit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    await runPrompt(command.trim());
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
    setLocalErrorSource(null);
    try {
      if (isLiveSession || isRecording) {
        const transcript = await stopVoiceRecording();
        if (!isLiveSession && transcript && transcript.trim()) {
          setCommand(transcript.trim());
          inputRef.current?.focus();
        }
      } else if (!isTranscribing) {
        await startVoiceRecording();
      }
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : String(err));
      setLocalErrorSource("other");
    }
  }

  async function handlePauseResume() {
    setLocalError(null);
    setLocalErrorSource(null);
    try {
      if (isPaused) {
        await resumeTask();
      } else {
        await pauseTask();
      }
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : String(err));
      setLocalErrorSource("other");
    }
  }

  async function handleStop() {
    setLocalError(null);
    setLocalErrorSource(null);
    try {
      await stopTask();
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : String(err));
      setLocalErrorSource("other");
    }
  }

  async function handleConfirmDecision(requestId: string, decision: ConfirmDecision) {
    setLocalError(null);
    setLocalErrorSource(null);
    try {
      await respondConfirmation(requestId, decision);
      setPendingConfirm(null);
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : String(err));
      setLocalErrorSource("other");
    }
  }

  async function handleOpenSettings() {
    setLocalError(null);
    setLocalErrorSource(null);
    try {
      await openSettingsWindow();
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : String(err));
      setLocalErrorSource("other");
    }
  }

  const tooltip =
    status.last_action && status.last_action !== meta.label
      ? `${meta.label} — ${status.last_action}`
      : meta.label;

  return (
    <div
      ref={containerRef}
      onKeyDown={(event) => {
        if (event.key === "Escape" && traceOpen && !pendingConfirm && !event.nativeEvent.isComposing) {
          event.preventDefault();
          toggleTraceOpen();
          if (showControls || isRecording || isTranscribing) {
            traceButtonRef.current?.focus();
          } else {
            inputRef.current?.focus();
          }
        }
      }}
      className="openfall-scroll flex max-h-[480px] w-full flex-col items-center gap-2 overflow-y-auto p-1.5 [&>*]:shrink-0"
    >
      {/* Movable dark command bar with reactive bottom-edge Voice Glow */}
      <VoiceGlow
        data-expanded={Boolean(
          command ||
            showControls ||
            traceOpen ||
            pendingConfirm ||
            visibleError ||
            isRecording ||
            isTranscribing ||
            isLiveSession
        )}
        level={() => voiceLevelRef.current}
        bands={() => voiceBandsRef.current}
        processing={(isTranscribing && !isLiveSession) || isActive}
        paused={isPaused && !isLiveSession}
        active={!visibleError}
        attack={0.045}
        release={0.22}
        reach={1.08}
        sensitivity={1.35}
        threshold={0.04}
        idle={0.11}
        strength={isRecording || isLiveSession ? 1 : isActive || isTranscribing ? 0.92 : 0.78}
        className="island w-full rounded-2xl"
      >
        <form
          aria-label={tooltip}
          onSubmit={(e) => void handleSubmit(e)}
          onMouseDown={startWindowDrag}
          className="openfall-floating relative flex h-12 w-full items-center gap-2 rounded-2xl border border-white/[0.12] bg-[#09090B] pl-3 pr-2 transition-[border-color] duration-150"
        >
          <div
            className="island-mark flex h-8 w-5 shrink-0 cursor-grab items-center justify-center active:cursor-grabbing"
            data-tauri-drag-region
            title={`Drag to move - ${tooltip}`}
          >
            <span
              aria-hidden="true"
              data-tauri-drag-region
              className={`h-1.5 w-1.5 rounded-full ${
                isLiveSession && !showControls
                  ? "bg-sky-400 animate-live-dot"
                  : meta.dot
              }`}
            />
          </div>

          {/* Command input */}
          <input
            ref={inputRef}
            aria-label="Desktop task"
            readOnly={showControls || isRecording || isTranscribing || isLiveSession}
            type="text"
            value={isLiveSession ? "" : command}
            onChange={(e) => setCommand(e.target.value)}
            onKeyDown={handleInputKeyDown}
            placeholder={
              isLiveSession
                ? isTranscribing
                  ? "Transcribing…"
                  : voice.speaking
                    ? "Hearing speech…"
                    : showControls
                      ? status.last_action || meta.label
                      : voice.guidance || "Listening… Say a command"
                  : isRecording
                    ? "Listening..."
                    : isTranscribing
                      ? "Transcribing..."
                      : showControls
                        ? status.last_action || meta.label
                        : "Ask OpenFall"
            }
            className={`min-w-0 flex-1 bg-transparent text-[13px] leading-5 tracking-[-0.005em] text-[#F5F5F7] placeholder-[#98989F] outline-none ${
              showControls || isRecording || isTranscribing || isLiveSession
                ? "cursor-grab active:cursor-grabbing"
                : ""
            }`}
          />

          {/* Right action cluster */}
          <div className="flex shrink-0 items-center gap-1">
            {showControls ? (
              <>
                <span
                  className="px-1.5 text-[11px] tabular-nums text-[#8E8E93]"
                  title={`Step ${status.steps_completed} of ${settings.max_steps || 25}`}
                >
                  {stepCurrent}/{stepLimit}
                </span>
                {isLiveSession && (
                  <button
                    type="button"
                    onClick={() => void handleVoiceToggle()}
                    aria-pressed={true}
                    aria-label="End live voice session"
                    title="Mic is listening — click to end live voice session"
                    className={`flex h-8 items-center justify-center gap-1 rounded-full bg-sky-400/20 px-2.5 text-[11px] font-medium text-sky-300 transition-[color,background-color,transform] duration-100 hover:bg-sky-400/30 ${FOCUS_RING}`}
                  >
                    <span className="flex h-3 items-center gap-[1.5px]" aria-label="Live mic active">
                      {WAVE_WEIGHTS.map((weight, idx) => {
                        const bandVal =
                          Array.isArray(voice.bands) && voice.bands.length >= 7
                            ? voice.bands[EQ_BAND_INDICES[idx]] ?? 0
                            : clampedLevel * weight;
                        return (
                          <span
                            key={idx}
                            style={{
                              height: `${Math.round(Math.max(4, Math.min(11, 4 + bandVal * 7)))}px`,
                            }}
                            className="w-[2px] rounded-full bg-sky-300 transition-[height] duration-75"
                          />
                        );
                      })}
                    </span>
                    <span>Live</span>
                  </button>
                )}
                <button
                  type="button"
                  disabled={phase === "confirming"}
                  onClick={() => void handlePauseResume()}
                  aria-label={isPaused ? "Resume task" : "Pause task"}
                  title={isPaused ? "Resume task" : "Pause task"}
                  className={`flex h-8 w-8 items-center justify-center rounded-full text-[#A1A1A6] transition-[color,background-color,transform] duration-100 hover:bg-white/[0.08] hover:text-[#F5F5F7] disabled:opacity-40 ${FOCUS_RING}`}
                >
                  {isPaused ? (
                    <HugeiconsIcon icon={PlayIcon} className="h-4 w-4" strokeWidth={1.6} />
                  ) : (
                    <HugeiconsIcon icon={PauseIcon} className="h-4 w-4" strokeWidth={1.6} />
                  )}
                </button>
                <button
                  type="button"
                  onClick={() => void handleStop()}
                  aria-label="Stop task"
                  title="Stop task (Esc twice)"
                  className={`flex h-8 w-8 items-center justify-center rounded-full text-rose-400 transition-[color,background-color,transform] duration-100 hover:bg-rose-400/15 ${FOCUS_RING}`}
                >
                  <HugeiconsIcon icon={StopIcon} className="h-4 w-4" strokeWidth={1.6} />
                </button>
              </>
            ) : (
              <>
                {/* Contextual submit button — appears when text is entered */}
                <div
                  className={`flex justify-center transition-[width,opacity,scale] duration-200 ease-out ${
                    canSubmit ? "w-8 scale-100 opacity-100" : "pointer-events-none w-0 scale-75 opacity-0"
                  }`}
                >
                  <button
                    disabled={!canSubmit}
                    aria-hidden={!canSubmit}
                    type="submit"
                    aria-label="Run task"
                    title="Run task (Enter)"
                    className={`flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-[#F5F5F7] text-[#0E0E10] shadow-[inset_0_0.5px_0_rgba(255,255,255,0.65)] transition-[background-color,transform] duration-100 hover:bg-white ${FOCUS_RING}`}
                  >
                    <HugeiconsIcon icon={ArrowUp02Icon} className="h-4 w-4" strokeWidth={2} />
                  </button>
                </div>

                {/* Live Voice / Push-to-Talk white pill button */}
                <button
                  type="button"
                  onClick={() => void handleVoiceToggle()}
                  disabled={(isTranscribing && !isLiveSession) || starting}
                  aria-busy={isTranscribing}
                  aria-pressed={isRecording || isLiveSession}
                  aria-label={
                    isLiveSession
                      ? "End live voice session"
                      : isRecording
                        ? "Stop recording"
                        : isTranscribing
                          ? "Transcribing audio"
                          : isLiveVoiceMode
                            ? "Start live voice"
                            : "Voice input"
                  }
                  title={
                    isLiveSession
                      ? "End live voice session"
                      : isRecording
                        ? "Stop recording"
                        : isTranscribing
                          ? "Transcribing..."
                          : isLiveVoiceMode
                            ? `Start Live Voice (${settings.ptt_hotkey || "Ctrl+Space"})`
                            : `Push to Talk (${settings.ptt_hotkey || "Ctrl+Space"})`
                  }
                  className={`flex h-8 items-center justify-center gap-1.5 rounded-full px-3 text-xs font-medium transition-[color,background-color,transform] duration-100 disabled:opacity-45 ${FOCUS_RING} ${
                    isLiveSession || isRecording
                      ? "bg-[#F5F5F7] text-[#0E0E10] hover:bg-white"
                      : isTranscribing
                        ? "bg-white/[0.12] text-[#F5F5F7]"
                        : canSubmit
                          ? "w-8 px-0 text-[#A1A1A6] hover:bg-white/[0.08] hover:text-[#F5F5F7]"
                          : "bg-[#F5F5F7] text-[#0E0E10] hover:bg-white"
                  }`}
                >
                  {isLiveSession || isRecording ? (
                    <>
                      <span className="flex h-3.5 items-center gap-[2px]" aria-label="Recording audio">
                        {WAVE_WEIGHTS.map((weight, idx) => {
                          const bandVal =
                            Array.isArray(voice.bands) && voice.bands.length >= 7
                              ? voice.bands[EQ_BAND_INDICES[idx]] ?? 0
                              : clampedLevel * weight;
                          return (
                            <span
                              key={idx}
                              style={{
                                height: `${Math.round(Math.max(4, Math.min(13, 4 + bandVal * 9)))}px`,
                              }}
                              className="w-[2px] rounded-full bg-[#0E0E10] transition-[height] duration-75"
                            />
                          );
                        })}
                      </span>
                      <span>{isLiveSession ? "Live" : "Stop"}</span>
                    </>
                  ) : isTranscribing ? (
                    <HugeiconsIcon icon={Loading03Icon} className="h-3.5 w-3.5 animate-spin" strokeWidth={1.8} />
                  ) : canSubmit ? (
                    <HugeiconsIcon icon={Mic01Icon} className="h-4 w-4" strokeWidth={1.6} />
                  ) : (
                    <>
                      <HugeiconsIcon icon={Mic01Icon} className="h-3.5 w-3.5" strokeWidth={1.9} />
                      <span>{isLiveVoiceMode ? "Live" : "Listen"}</span>
                    </>
                  )}
                </button>
              </>
            )}

            {/* Trace drawer toggle */}
            <button
              ref={traceButtonRef}
              type="button"
              disabled={Boolean(pendingConfirm)}
              onClick={toggleTraceOpen}
              aria-label={traceOpen && !pendingConfirm ? "Hide action trace" : "Show action trace"}
              aria-expanded={traceOpen && !pendingConfirm}
              title={
                pendingConfirm
                  ? "Resolve confirmation to view trace"
                  : traceOpen
                    ? "Hide action trace (Esc)"
                    : "Show action trace"
              }
              className={`flex h-8 w-8 items-center justify-center rounded-full disabled:opacity-40 ${FOCUS_RING} ${
                traceOpen && !pendingConfirm
                  ? "bg-white/[0.10] text-[#F5F5F7]"
                  : "text-[#A1A1A6] hover:bg-white/[0.08] hover:text-[#F5F5F7]"
              }`}
            >
              <HugeiconsIcon icon={HistoryIcon} className="h-4 w-4 shrink-0" strokeWidth={1.6} />
            </button>

            {/* Settings button */}
            <button
              type="button"
              onClick={() => void handleOpenSettings()}
              aria-label="Open settings"
              title="Open settings"
              className={`flex h-8 w-8 items-center justify-center rounded-full text-[#A1A1A6] transition-[color,background-color,transform] duration-100 hover:bg-white/[0.08] hover:text-[#F5F5F7] ${FOCUS_RING}`}
            >
              <HugeiconsIcon icon={Settings02Icon} className="h-4 w-4" strokeWidth={1.6} />
            </button>
          </div>
        </form>

      {isLiveSession && voice.transcript && (
        <p
          role="status"
          className="openfall-scroll max-h-20 w-full max-w-[464px] overflow-y-auto rounded-2xl border border-white/[0.08] bg-[#151517] px-4 py-2 text-xs leading-relaxed text-[#F5F5F7] [overflow-wrap:anywhere]"
        >
          <span className="mr-2 text-sky-400">Heard</span>
          {voice.transcript}
        </p>
      )}
      </VoiceGlow>

      {phase === "paused" && !running && !status.error_message && (
        <p
          role="status"
          className="openfall-floating openfall-scroll animate-sheet-in max-h-24 w-full max-w-[464px] overflow-y-auto rounded-2xl border border-white/[0.11] bg-[#141416] px-3.5 py-2.5 text-xs leading-relaxed text-[#F5F5F7] [overflow-wrap:anywhere]"
        >
          {status.last_action} Start a new task with the missing details.
        </p>
      )}

      {/* Dismissible error strip */}
      {visibleError && (
        <div
          role="alert"
          className="openfall-floating animate-sheet-in flex w-full max-w-[464px] items-start gap-2.5 rounded-2xl border border-rose-400/20 bg-[#1B1315] px-3.5 py-2.5 text-xs text-rose-200"
        >
          <HugeiconsIcon icon={AlertCircleIcon} className="mt-0.5 h-4 w-4 shrink-0 text-rose-400" strokeWidth={1.5} />
          <div className="min-w-0 flex-1 space-y-2">
            <span className="openfall-scroll block max-h-20 overflow-y-auto leading-relaxed [overflow-wrap:anywhere]">
              {visibleError === "double_esc" || visibleError === "user_stopped"
                ? "Task stopped. Enter a command to start again."
                : visibleError === "voice_stop"
                  ? "Stopped by voice command. Enter a command to start again."
                  : visibleError === "mouse_takeover"
                    ? "Mouse movement stopped the task. Enter a command to start again."
                    : visibleError}
            </span>
            {(canRetryError || errorSuggestsSettings) && (
              <div className="flex items-center gap-2">
                {canRetryError && (
                  <button
                    type="button"
                    onClick={() => void runPrompt(lastPrompt!)}
                    className={`rounded-md border border-white/[0.1] bg-[#1F1F24] px-2 py-1 text-[11px] font-medium text-[#F5F5F7] transition-colors hover:bg-[#27272C] ${FOCUS_RING}`}
                  >
                    Retry
                  </button>
                )}
                {errorSuggestsSettings && (
                  <button
                    type="button"
                    onClick={() => void handleOpenSettings()}
                    className={`rounded-md px-1.5 py-1 text-[11px] font-medium text-sky-400 transition-colors hover:bg-white/[0.05] hover:text-sky-300 ${FOCUS_RING}`}
                  >
                    Open settings
                  </button>
                )}
              </div>
            )}
          </div>
          <button
            type="button"
            onClick={() => {
              if (localError) {
                setLocalError(null);
                setLocalErrorSource(null);
              } else {
                dismissError();
              }
            }}
            aria-label="Dismiss error"
            title="Dismiss error"
            className={`flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-rose-300/70 transition-colors hover:bg-white/[0.06] hover:text-rose-100 ${FOCUS_RING}`}
          >
            <HugeiconsIcon icon={Cancel01Icon} className="h-4 w-4" strokeWidth={1.6} />
          </button>
        </div>
      )}

      {/* Safety confirmation modal */}
      {pendingConfirm && (
        <div className="w-full max-w-[464px]">
          <ConfirmModal
            key={pendingConfirm.request_id}
            request={pendingConfirm}
            onDecision={handleConfirmDecision}
          />
        </div>
      )}

      {/* Collapsible action trace drawer */}
      {traceOpen && !pendingConfirm && (
        <div className="w-full max-w-[464px]">
          <TraceDrawer
            running={running}
            steps={steps}
            onClear={() => {
              setLocalError(null);
              setLocalErrorSource(null);
              void clearSteps().catch((err) => {
                setLocalError(err instanceof Error ? err.message : String(err));
                setLocalErrorSource("other");
              });
            }}
          />
        </div>
      )}
    </div>
  );
}
