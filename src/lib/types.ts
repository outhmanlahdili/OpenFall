export type AgentPhase =
  | "idle"
  | "listening"
  | "observing"
  | "thinking"
  | "confirming"
  | "acting"
  | "paused"
  | "done"
  | "error";

export interface ProviderPreset {
  id: string;
  name: string;
  kind: "gemini_native" | "openai_compatible";
  base_url: string;
  default_model: string;
  tier_badge: string;
  supports_vision: boolean;
  supports_live_audio: boolean;
  notes: string;
}

export interface ModelOption {
  id: string;
  label: string;
  is_free: boolean;
  supports_vision: boolean;
}

export interface AgentStatus {
  phase: AgentPhase;
  active_provider: string;
  active_model: string;
  last_action: string;
  steps_completed: number;
  error_message?: string | null;
}

export type VoiceMode = "live" | "push_to_talk";

export interface AppSettings {
  active_provider_id: string;
  active_model: string;
  stt_provider_id: string;
  voice_mode: VoiceMode;
  custom_base_url: string | null;
  confirm_high_risk: boolean;
  mouse_speed_percent: number;
  ptt_hotkey: string;
  double_esc_window_ms: number;
  max_steps: number;
  blocked_window_keywords: string[];
}

export type VerificationStatus =
  | "Verified"
  | "Unverified"
  | "Contradicted"
  | "NotApplicable";

export interface StepRecord {
  step: number;
  action_label: string;
  detail: string;
  timestamp_ms: number;
  verification?: VerificationStatus | null;
  target_runtime_id?: number[] | null;
  changed?: boolean | null;
  duration_ms?: number | null;
}

export type ConfirmDecision = "allow_once" | "allow_task" | "cancel";

export interface ConfirmRequest {
  request_id: string;
  action_label: string;
  detail: string;
  reason: string;
}

export type VoiceState = "idle" | "recording" | "transcribing";

export interface VoiceStatePayload {
  state: VoiceState;
  level: number;
  bands?: number[];
  transcript?: string | null;
  speaking?: boolean;
  live_session?: boolean;
  mode?: VoiceMode;
  guidance?: string | null;
}

export interface OverlayActivePayload {
  active: boolean;
}

export interface OverlayRipplePayload {
  x: number;
  y: number;
  label?: string | null;
}
