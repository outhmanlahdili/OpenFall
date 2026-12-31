import { create } from "zustand";
import {
  DEFAULT_PRESETS,
  DEFAULT_SETTINGS,
  DEFAULT_STATUS,
  getAgentStatus,
  getSettings,
  listProviderPresets,
  onEvent,
  resetAgentHistory,
} from "../lib/tauri";
import type {
  AgentStatus,
  AppSettings,
  ConfirmRequest,
  ProviderPreset,
  StepRecord,
  VoiceStatePayload,
} from "../lib/types";

const MAX_TRACE_STEPS = 200;

interface AgentStoreState {
  status: AgentStatus;
  steps: StepRecord[];
  pendingConfirm: ConfirmRequest | null;
  voice: VoiceStatePayload;
  settings: AppSettings;
  presets: ProviderPreset[];
  overlayActive: boolean;
  traceOpen: boolean;
  dismissedError: string | null;
  voiceTranscriptSeq: number;

  setStatus: (status: AgentStatus) => void;
  addStep: (step: StepRecord) => void;
  clearSteps: () => Promise<void>;
  setPendingConfirm: (confirm: ConfirmRequest | null) => void;
  setVoice: (voice: VoiceStatePayload) => void;
  setSettings: (settings: AppSettings) => void;
  setPresets: (presets: ProviderPreset[]) => void;
  setOverlayActive: (active: boolean) => void;
  setTraceOpen: (open: boolean) => void;
  toggleTraceOpen: () => void;
  dismissError: () => void;
  hydrate: () => Promise<void>;
  initListeners: (onVoiceError: (message: string) => void) => () => void;
}

export const useAgentStore = create<AgentStoreState>((set, get) => ({
  status: DEFAULT_STATUS,
  steps: [],
  pendingConfirm: null,
  voice: {
    state: "idle",
    level: 0,
    transcript: null,
  },
  settings: DEFAULT_SETTINGS,
  presets: DEFAULT_PRESETS,
  overlayActive: false,
  traceOpen: false,
  dismissedError: null,
  voiceTranscriptSeq: 0,

  setStatus: (status) =>
    set((state) => {
      const startingFreshTask =
        status.phase === "observing" &&
        status.steps_completed === 0 &&
        (state.status.phase === "idle" ||
          state.status.phase === "done" ||
          state.status.phase === "error" ||
          state.status.phase === "paused");
      return {
        status,
        steps: startingFreshTask ? [] : state.steps,
        // Clear dismissal when a new error message arrives or error clears
        dismissedError:
          !status.error_message || status.error_message !== state.dismissedError
            ? null
            : state.dismissedError,
        // Auto-clear stale pending confirmation if agent moved away from confirming
        pendingConfirm: status.phase === "confirming" ? state.pendingConfirm : null,
      };
    }),

  addStep: (step) =>
    set((state) => {
      const next = [...state.steps, step];
      return {
        steps: next.length > MAX_TRACE_STEPS ? next.slice(-MAX_TRACE_STEPS) : next,
      };
    }),

  clearSteps: async () => {
    const previous = get().steps;
    await resetAgentHistory();
    set(({ steps }) => ({ steps: steps.filter((step) => !previous.includes(step)) }));
  },

  setPendingConfirm: (pendingConfirm) => set({ pendingConfirm }),
  setVoice: (voice) =>
    set((state) => {
      const nextTranscript = voice.transcript?.trim() ?? "";
      const prevTranscript = state.voice.transcript?.trim() ?? "";
      const isNewTranscript =
      !voice.live_session &&
      voice.state === "idle" &&
      nextTranscript.length > 0 &&
      (state.voice.state !== "idle" || nextTranscript !== prevTranscript);
      return {
        voice,
        voiceTranscriptSeq: isNewTranscript
          ? state.voiceTranscriptSeq + 1
          : state.voiceTranscriptSeq,
      };
    }),
  setSettings: (settings) => set({ settings }),
  setPresets: (presets) => set({ presets }),
  setOverlayActive: (overlayActive) => set({ overlayActive }),
  setTraceOpen: (traceOpen) => set({ traceOpen }),
  toggleTraceOpen: () => set((state) => ({ traceOpen: !state.traceOpen })),
  dismissError: () =>
    set((state) => ({ dismissedError: state.status.error_message ?? null })),

  hydrate: async () => {
    const before = get();
    const [statusResult, settingsResult, presetsResult] = await Promise.allSettled([
      getAgentStatus(),
      getSettings(),
      listProviderPresets(),
    ]);

    if (
      get().status === before.status &&
      get().pendingConfirm === before.pendingConfirm &&
      statusResult.status === "fulfilled"
    ) {
      get().setStatus(statusResult.value);
    }
    if (get().settings === before.settings && settingsResult.status === "fulfilled") {
      set({ settings: settingsResult.value });
    }
    if (get().presets === before.presets && presetsResult.status === "fulfilled" && presetsResult.value.length > 0) {
      set({ presets: presetsResult.value });
    }
  },

  initListeners: (onVoiceError) => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];

    const register = <T extends Promise<() => void>>(promise: T) => {
      promise
        .then((unlisten) => {
          if (disposed) {
            unlisten();
          } else {
            unlisteners.push(unlisten);
          }
        })
        .catch(() => {
          // Ignore listener registration errors in non-Tauri preview
        });
    };

    register(
      onEvent("agent:status", (payload) => {
        get().setStatus(payload);
      })
    );

    register(
      onEvent("agent:step", (payload) => {
        get().addStep(payload);
      })
    );

    register(
      onEvent("agent:confirm", (payload) => {
        set({ pendingConfirm: payload });
      })
    );

    register(
      onEvent("overlay:active", (payload) => {
        set({ overlayActive: payload.active });
      })
    );

    register(
      onEvent("voice:state", (payload) => {
        get().setVoice(payload);
      })
    );
    register(
      onEvent("voice:meter", ({ level, bands, speaking }) => {
        // Meter ticks must never overwrite transcription, guidance or an ended session.
        set(({ voice }) => voice.state === "idle" ? {} : {
          voice: { ...voice, level, bands, speaking },
        });
      })
    );
    register(onEvent("voice:error", onVoiceError));

    register(
      onEvent("settings:updated", (payload) => {
        set({ settings: payload });
      })
    );

    void get().hydrate();

    return () => {
      disposed = true;
      for (const unlisten of unlisteners) {
        unlisten();
      }
    };
  },
}));
