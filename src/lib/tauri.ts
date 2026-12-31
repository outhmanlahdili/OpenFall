import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AgentStatus,
  AppSettings,
  ConfirmDecision,
  ConfirmRequest,
  ModelOption,
  OverlayActivePayload,
  OverlayRipplePayload,
  ProviderPreset,
  StepRecord,
  VoiceStatePayload,
} from "./types";

export const DEFAULT_PRESETS: ProviderPreset[] = [
  {
    id: "gemini-live",
    name: "Google Gemini Live 1 (Audio + Vision)",
    kind: "gemini_native",
    base_url: "https://generativelanguage.googleapis.com",
    default_model: "gemini-live-1",
    tier_badge: "Real-time WS",
    supports_vision: true,
    supports_live_audio: true,
    notes: "Latest Gemini Live model for bidirectional audio and screen streaming.",
  },
  {
    id: "gemini-flash",
    name: "Google Gemini 2.5 Flash",
    kind: "gemini_native",
    base_url: "https://generativelanguage.googleapis.com",
    default_model: "gemini-2.5-flash",
    tier_badge: "Free tier",
    supports_vision: true,
    supports_live_audio: true,
    notes: "Fast REST vision fallback with structured JSON tool calls.",
  },
  {
    id: "openrouter-free",
    name: "OpenRouter Free Models",
    kind: "openai_compatible",
    base_url: "https://openrouter.ai/api/v1",
    default_model: "nvidia/nemotron-3.5-super-vl:free",
    tier_badge: "Free",
    supports_vision: true,
    supports_live_audio: false,
    notes: "Free open-weight vision models (or use openrouter/free auto-router).",
  },
  {
    id: "groq-whisper",
    name: "Groq (Whisper STT + Fast LLM)",
    kind: "openai_compatible",
    base_url: "https://api.groq.com/openai/v1",
    default_model: "whisper-large-v3-turbo",
    tier_badge: "Free tier",
    supports_vision: false,
    supports_live_audio: false,
    notes: "Ultra-fast Push-to-Talk voice transcription.",
  },
  {
    id: "ollama-local",
    name: "Ollama (Local)",
    kind: "openai_compatible",
    base_url: "http://localhost:11434/v1",
    default_model: "qwen2.5vl:7b",
    tier_badge: "100% Local",
    supports_vision: true,
    supports_live_audio: false,
    notes: "Private offline computer use. No API key needed.",
  },
  {
    id: "custom-openai",
    name: "Custom OpenAI-Compatible",
    kind: "openai_compatible",
    base_url: "http://localhost:8080/v1",
    default_model: "gpt-4o-mini",
    tier_badge: "Custom",
    supports_vision: true,
    supports_live_audio: false,
    notes: "Connect any OpenAI-compatible vision endpoint (LM Studio, vLLM, etc.).",
  },
];

export const DEFAULT_SETTINGS: AppSettings = {
  active_provider_id: "gemini-live",
  active_model: "gemini-live-1",
  stt_provider_id: "groq-whisper",
  voice_mode: "live",
  custom_base_url: null,
  confirm_high_risk: true,
  mouse_speed_percent: 70,
  ptt_hotkey: "Ctrl+Space",
  double_esc_window_ms: 500,
  max_steps: 25,
  blocked_window_keywords: [],
};

export const DEFAULT_STATUS: AgentStatus = {
  phase: "idle",
  active_provider: "gemini-live",
  active_model: "gemini-live-1",
  last_action: "Ready",
  steps_completed: 0,
  error_message: null,
};

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export interface OpenFallEventMap {
  "agent:status": AgentStatus;
  "agent:step": StepRecord;
  "agent:confirm": ConfirmRequest;
  "overlay:active": OverlayActivePayload;
  "overlay:cursor": { x: number; y: number };
  "overlay:ripple": OverlayRipplePayload;
  "voice:state": VoiceStatePayload;
  "voice:meter": { level: number; bands: number[]; speaking: boolean };
  "voice:error": string;
  "settings:updated": AppSettings;
}

export async function onEvent<K extends keyof OpenFallEventMap>(
  eventName: K,
  handler: (payload: OpenFallEventMap[K]) => void
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<OpenFallEventMap[K]>(eventName, (event) => {
    handler(event.payload);
  });
}

function previewKeyStorageName(providerId: string): string {
  return `openfall_preview_key_${providerId}`;
}

export async function listProviderPresets(): Promise<ProviderPreset[]> {
  if (!isTauriRuntime()) return DEFAULT_PRESETS;
  return invoke<ProviderPreset[]>("list_provider_presets");
}

export async function listProviderModels(
  providerId: string,
  baseUrl: string | null
): Promise<ModelOption[]> {
  if (!isTauriRuntime()) {
    if (providerId === "openrouter-free") {
      return [
        { id: "openrouter/free", label: "OpenRouter Free Auto-Router", is_free: true, supports_vision: true },
        { id: "nvidia/nemotron-3.5-super-vl:free", label: "NVIDIA: Nemotron 3.5 Super VL", is_free: true, supports_vision: true },
      ];
    }
    return [];
  }
  return invoke<ModelOption[]>("list_provider_models", { providerId, baseUrl });
}

export async function getAgentStatus(): Promise<AgentStatus> {
  if (!isTauriRuntime()) return DEFAULT_STATUS;
  return invoke<AgentStatus>("get_agent_status");
}

export async function getSettings(): Promise<AppSettings> {
  if (!isTauriRuntime()) return DEFAULT_SETTINGS;
  return invoke<AppSettings>("get_settings");
}

export async function saveSettings(settings: AppSettings): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("save_settings", { settings });
}

export async function saveApiKey(providerId: string, apiKey: string): Promise<void> {
  if (!isTauriRuntime()) {
    try {
      sessionStorage.setItem(previewKeyStorageName(providerId), "1");
    } catch {
      // Ignore storage errors in restricted preview contexts
    }
    return;
  }
  await invoke("save_api_key", { providerId, apiKey });
}

export async function hasApiKey(providerId: string): Promise<boolean> {
  if (!isTauriRuntime()) {
    try {
      return sessionStorage.getItem(previewKeyStorageName(providerId)) === "1";
    } catch {
      return false;
    }
  }
  return invoke<boolean>("has_api_key", { providerId });
}

export async function deleteApiKey(providerId: string): Promise<void> {
  if (!isTauriRuntime()) {
    try {
      sessionStorage.removeItem(previewKeyStorageName(providerId));
    } catch {
      // Ignore storage errors
    }
    return;
  }
  await invoke("delete_api_key", { providerId });
}

export async function testProviderConnection(
  providerId: string,
  model: string,
  baseUrl: string | null
): Promise<string> {
  if (!isTauriRuntime()) {
    await new Promise((resolve) => setTimeout(resolve, 450));
    return `Preview mode: connected to ${providerId} (${model})`;
  }
  return invoke<string>("test_provider_connection", { providerId, model, baseUrl });
}

export async function startTask(prompt: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("start_task", { prompt });
}

export async function pauseTask(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("pause_task");
}

export async function resumeTask(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("resume_task");
}

export async function stopTask(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("stop_task");
}

export async function respondConfirmation(
  requestId: string,
  decision: ConfirmDecision
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("respond_confirmation", { requestId, decision });
}

export async function startVoiceRecording(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("start_voice_recording");
}

export async function stopVoiceRecording(): Promise<string> {
  if (!isTauriRuntime()) return "";
  return invoke<string>("stop_voice_recording");
}

export async function openSettingsWindow(): Promise<void> {
  if (!isTauriRuntime()) {
    window.open("?window=settings", "_blank");
    return;
  }
  await invoke("open_settings_window");
}

export async function resetAgentHistory(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("reset_agent_history");
}

export async function resizePill(height: number): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("resize_pill", { height: Math.round(height) });
}
