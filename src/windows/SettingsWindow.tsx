import { type FormEvent, type KeyboardEvent, useCallback, useEffect, useRef, useState } from "react";
import { Loader2, Plus, Trash2, X } from "lucide-react";
import {
  DEFAULT_PRESETS,
  DEFAULT_SETTINGS,
  deleteApiKey,
  getSettings,
  hasApiKey,
  listProviderPresets,
  resetAgentHistory,
  saveApiKey,
  saveSettings,
  testProviderConnection,
} from "../lib/tauri";
import type { AppSettings, ProviderPreset } from "../lib/types";

interface ConnectionTestState {
  status: "idle" | "testing" | "ok" | "error";
  message: string | null;
  latencyMs: number | null;
}

const STT_OPTIONS = [
  { id: "groq-whisper", label: "Groq Whisper (Free tier)" },
  { id: "gemini-flash", label: "Gemini Flash Audio (Native)" },
  { id: "openai-compatible", label: "OpenAI-compatible (/audio/transcriptions)" },
];

const FOCUS_RING =
  "focus-visible:outline focus-visible:outline-1 focus-visible:outline-white/25 focus-visible:outline-offset-1";

function splitHotkey(hotkey: string): string[] {
  return hotkey
    .split("+")
    .map((part) => part.trim())
    .filter(Boolean);
}

export function SettingsWindow() {
  const [presets, setPresets] = useState<ProviderPreset[]>(DEFAULT_PRESETS);
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [hydrated, setHydrated] = useState(false);

  // Per-provider API key UI state (never logged or persisted beyond submit)
  const [apiKeyInput, setApiKeyInput] = useState("");
  const [keySaved, setKeySaved] = useState<boolean>(false);
  const [keyBusy, setKeyBusy] = useState(false);
  const [keyFeedback, setKeyFeedback] = useState<{ kind: "ok" | "error"; text: string } | null>(
    null
  );

  // Connection test state
  const [connTest, setConnTest] = useState<ConnectionTestState>({
    status: "idle",
    message: null,
    latencyMs: null,
  });

  useEffect(() => {
    setConnTest({ status: "idle", message: null, latencyMs: null });
  }, [settings.active_model, settings.custom_base_url]);

  // Blocklist input
  const [newKeyword, setNewKeyword] = useState("");

  // Save and reset states
  const [saving, setSaving] = useState(false);
  const [dirty, setDirty] = useState(false);
  const [saveFeedback, setSaveFeedback] = useState<{ kind: "ok" | "error"; text: string } | null>(
    null
  );
  const [resetting, setResetting] = useState(false);
  const [resetFeedback, setResetFeedback] = useState<string | null>(null);

  useEffect(() => {
    let active = true;

    async function load() {
      const [presetsRes, settingsRes] = await Promise.allSettled([
        listProviderPresets(),
        getSettings(),
      ]);

      if (!active) return;

      const loadedPresets =
        presetsRes.status === "fulfilled" && presetsRes.value.length > 0
          ? presetsRes.value
          : DEFAULT_PRESETS;
      setPresets(loadedPresets);

      if (settingsRes.status === "fulfilled") {
        setSettings(settingsRes.value);
      }
      setHydrated(true);
    }

    void load();
    return () => {
      active = false;
    };
  }, []);

  const keyRequest = useRef(0);
  const refreshKeyStatus = useCallback(async (providerId: string) => {
    const request = ++keyRequest.current;
    const exists = await hasApiKey(providerId).catch(() => null);
    if (request !== keyRequest.current) return;
    setKeySaved(exists === true);
    if (exists === null) {
      setKeyFeedback({ kind: "error", text: "Could not read Windows Credential Manager. Check access and retry." });
    }
  }, []);

  useEffect(() => {
    if (!hydrated) return;
    setKeyFeedback(null);
    setConnTest({ status: "idle", message: null, latencyMs: null });
    void refreshKeyStatus(settings.active_provider_id);
  }, [hydrated, settings.active_provider_id, refreshKeyStatus]);

  // Re-sync settings and key status whenever the Settings window regains focus.
  useEffect(() => {
    const onFocus = () => {
      void refreshKeyStatus(settings.active_provider_id);
      if (!dirty && !apiKeyInput && !keyBusy && connTest.status !== "testing") {
        getSettings()
          // A keyboard selection may have changed the draft while IPC was pending.
          .then((fresh) => setSettings((current) => current === settings ? fresh : current))
          .catch(() => {});
      }
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [dirty, settings, apiKeyInput, keyBusy, connTest.status, refreshKeyStatus]);

  const selectedPreset =
    presets.find((p) => p.id === settings.active_provider_id) ?? presets[0];

  function handleSelectPreset(preset: ProviderPreset) {
    setSettings((prev) => ({
      ...prev,
      active_provider_id: preset.id,
      active_model: preset.default_model,
      custom_base_url: null,
    }));
    setKeySaved(false);
    setApiKeyInput("");
    setDirty(true);
    setSaveFeedback(null);
  }

  async function handleSaveKey() {
    const trimmed = apiKeyInput.trim();
    if (!trimmed) return;
    ++keyRequest.current;
    setConnTest({ status: "idle", message: null, latencyMs: null });
    setKeyBusy(true);
    setKeyFeedback(null);
    try {
      await saveApiKey(settings.active_provider_id, trimmed);
      setApiKeyInput("");
      const verified = await hasApiKey(settings.active_provider_id);
      setKeySaved(verified);
      if (verified) {
        setKeyFeedback({ kind: "ok", text: "Key stored in Windows Credential Manager" });
      } else {
        setKeyFeedback({
          kind: "error",
          text: "Key could not be verified in Windows Credential Manager",
        });
      }
    } catch (err) {
      setKeyFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setKeyBusy(false);
    }
  }

  async function handleDeleteKey() {
    ++keyRequest.current;
    setConnTest({ status: "idle", message: null, latencyMs: null });
    setKeyBusy(true);
    setKeyFeedback(null);
    try {
      await deleteApiKey(settings.active_provider_id);
      const shared = await hasApiKey(settings.active_provider_id);
      setKeySaved(shared);
      setApiKeyInput("");
      setKeyFeedback({ kind: "ok", text: shared ? "Using the other Gemini preset’s saved key" : "Saved key removed" });
    } catch (err) {
      setKeyFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setKeyBusy(false);
    }
  }

  async function handleTestConnection() {
    ++keyRequest.current;
    setConnTest({ status: "testing", message: null, latencyMs: null });
    const started = performance.now();
    try {
      // Auto-save any newly typed key before testing so the user does not hit a missing-key error.
      const pendingKey = apiKeyInput.trim();
      if (pendingKey.length > 0) {
        await saveApiKey(settings.active_provider_id, pendingKey);
        setApiKeyInput("");
        const verified = await hasApiKey(settings.active_provider_id);
        setKeySaved(verified);
        if (!verified) {
          throw new Error("Key could not be verified in Windows Credential Manager");
        }
        setKeyFeedback({
          kind: "ok",
          text: "Key stored in Windows Credential Manager",
        });
      }

      const baseUrl =
        settings.custom_base_url && settings.custom_base_url.trim().length > 0
          ? settings.custom_base_url.trim()
          : null;
      const response = await testProviderConnection(
        settings.active_provider_id,
        settings.active_model.trim() || selectedPreset.default_model,
        baseUrl
      );
      const latencyMs = Math.round(performance.now() - started);
      setConnTest({
        status: "ok",
        message: response || "Connection verified",
        latencyMs,
      });
    } catch (err) {
      const latencyMs = Math.round(performance.now() - started);
      setConnTest({
        status: "error",
        message: err instanceof Error ? err.message : String(err),
        latencyMs,
      });
    }
  }

  function handleAddKeyword() {
    const trimmed = newKeyword.trim();
    if (!trimmed) return;
    setSettings((prev) => {
      const exists = prev.blocked_window_keywords.some(
        (item) => item.toLowerCase() === trimmed.toLowerCase()
      );
      if (exists) return prev;
      return {
        ...prev,
        blocked_window_keywords: [...prev.blocked_window_keywords, trimmed],
      };
    });
    setNewKeyword("");
    setDirty(true);
    setSaveFeedback(null);
  }

  function handleKeywordKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (e.key === "Enter") {
      e.preventDefault();
      handleAddKeyword();
    }
  }

  function handleRemoveKeyword(keyword: string) {
    setSettings((prev) => ({
      ...prev,
      blocked_window_keywords: prev.blocked_window_keywords.filter((k) => k !== keyword),
    }));
    setDirty(true);
    setSaveFeedback(null);
  }

  async function handleSaveSettings(e?: FormEvent<HTMLFormElement>) {
    if (e) e.preventDefault();
    if (!selectedPreset.supports_vision) {
      setSaveFeedback({ kind: "error", text: "Choose a vision preset after saving your voice key." });
      return;
    }
    setSaving(true);
    setSaveFeedback(null);
    try {
      const normalized: AppSettings = {
        ...settings,
        active_model: settings.active_model.trim() || selectedPreset.default_model,
        custom_base_url:
          settings.custom_base_url && settings.custom_base_url.trim().length > 0
            ? settings.custom_base_url.trim()
            : null,
        max_steps: Math.max(1, Math.min(200, Math.round(settings.max_steps || 40))),
        mouse_speed_percent: Math.max(
          10,
          Math.min(100, Math.round(settings.mouse_speed_percent || 70))
        ),
      };
      await saveSettings(normalized);
      setSettings(normalized);
      setDirty(false);
      setSaveFeedback({ kind: "ok", text: "Settings saved" });
    } catch (err) {
      setSaveFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setSaving(false);
    }
  }

  async function handleResetHistory() {
    setResetting(true);
    setResetFeedback(null);
    try {
      await resetAgentHistory();
      setResetFeedback("History cleared");
      window.setTimeout(() => setResetFeedback(null), 2800);
    } catch (err) {
      setResetFeedback(err instanceof Error ? err.message : String(err));
    } finally {
      setResetting(false);
    }
  }

  const isLocalProvider = selectedPreset.id === "ollama-local";

  const hotkeyParts = splitHotkey(settings.ptt_hotkey || "Ctrl+Space");

  return (
    <div className="openfall-scroll h-full w-full scroll-pt-20 scroll-pb-20 overflow-y-auto [scrollbar-gutter:stable] bg-[#0E0E10] text-[#F5F5F7]">
      <form
        onSubmit={(e) => void handleSaveSettings(e)}
        onKeyDown={(event) => {
          if (event.ctrlKey && event.key.toLowerCase() === "s") {
            event.preventDefault();
            if (!saving) event.currentTarget.requestSubmit();
          }
        }}
        className="flex min-h-full flex-col"
      >
        {/* Sticky translucent header */}
        <header className="sticky top-0 z-10 border-b border-white/[0.06] bg-[#0E0E10]/88 backdrop-blur-xl">
          <div className="mx-auto flex w-full max-w-[600px] items-center justify-between gap-4 px-6 py-4">
            <div>
              <h1 className="text-[17px] font-medium tracking-[-0.01em] text-[#F5F5F7]">
                Settings
              </h1>
              <p className="mt-0.5 text-xs text-[#8E8E93]">
                Vision model, voice input, and safety controls
              </p>
            </div>
            <span className="shrink-0 rounded-md border border-white/[0.08] bg-[#161618] px-2 py-0.5 font-mono text-[11px] tabular-nums text-[#A1A1A6]">
              v0.2.0
            </span>
          </div>
        </header>

        <div className="mx-auto w-full max-w-[600px] flex-1 space-y-8 px-6 py-6">
          {/* Vision provider section */}
          <section className="space-y-3">
            <div className="px-1">
              <h2 className="text-[13px] font-medium text-[#F5F5F7]">Vision provider</h2>
              <p className="mt-0.5 text-xs text-[#8E8E93]">
                Choose a model preset and store your API key locally
              </p>
            </div>

            {/* Grouped Card A: Provider preset radiogroup */}
            <div
              role="radiogroup"
              aria-label="Vision provider presets"
              className="divide-y divide-white/[0.06] overflow-hidden rounded-xl border border-white/[0.08] bg-[#161618]"
            >
              {presets.map((preset) => {
                const selected = preset.id === selectedPreset.id;
                return (
                  <button
                    key={preset.id}
                    type="button"
                    role="radio"
                    disabled={keyBusy || connTest.status === "testing"}
                    title={
                      preset.supports_vision
                        ? preset.notes
                        : "Voice transcription only. Choose a vision model for desktop tasks."
                    }
                    tabIndex={selected ? 0 : -1}
                    onKeyDown={(event) => {
                      if (!["ArrowDown", "ArrowRight", "ArrowUp", "ArrowLeft"].includes(event.key))
                        return;
                      event.preventDefault();
                      const radios = Array.from(
                        event.currentTarget.parentElement!.querySelectorAll<HTMLButtonElement>(
                          "button:enabled"
                        )
                      );
                      const direction = ["ArrowDown", "ArrowRight"].includes(event.key) ? 1 : -1;
                      const next =
                        radios[
                          (radios.indexOf(event.currentTarget) + direction + radios.length) %
                            radios.length
                        ];
                      next.focus();
                      next.click();
                    }}
                    aria-checked={selected}
                    onClick={() => !selected && handleSelectPreset(preset)}
                    className={`flex w-full items-center gap-3 px-4 py-3 text-left transition-colors disabled:opacity-50 ${FOCUS_RING} ${
                      selected ? "bg-[#1F1F23]" : "hover:bg-white/[0.03]"
                    }`}
                  >
                    <span
                      aria-hidden="true"
                      className={`flex h-4 w-4 shrink-0 items-center justify-center rounded-full border transition-colors ${
                        selected ? "border-sky-400 bg-sky-400/15" : "border-white/25"
                      }`}
                    >
                      {selected && <span className="h-1.5 w-1.5 rounded-full bg-sky-400" />}
                    </span>

                    <div className="min-w-0 flex-1">
                      <div className="truncate text-[13px] font-medium text-[#F5F5F7]">
                        {preset.name}
                      </div>
                      <p className="mt-0.5 text-xs leading-relaxed text-[#8E8E93] [overflow-wrap:anywhere]">
                        {preset.notes}
                      </p>
                    </div>

                    <span className="shrink-0 rounded-md bg-white/[0.05] px-2 py-0.5 font-mono text-[11px] text-[#A1A1A6]">
                      {preset.tier_badge}
                    </span>
                  </button>
                );
              })}
            </div>

            {/* Grouped Card B: Model & Credentials */}
            <div className="divide-y divide-white/[0.06] overflow-hidden rounded-xl border border-white/[0.08] bg-[#161618]">
              {/* Row 1: Model ID & Base URL */}
              <div className="grid gap-3 p-4 sm:grid-cols-2">
                <div className="space-y-1.5">
                  <label
                    htmlFor="openfall-model"
                    className="block text-xs font-medium text-[#A1A1A6]"
                  >
                    Model ID
                  </label>
                  <input
                    id="openfall-model"
                    disabled={connTest.status === "testing"}
                    type="text"
                    value={settings.active_model}
                    onChange={(e) => {
                      setSettings((prev) => ({ ...prev, active_model: e.target.value }));
                      setDirty(true);
                      setSaveFeedback(null);
                    }}
                    placeholder={selectedPreset.default_model}
                    className="h-9 w-full rounded-lg border border-white/[0.08] bg-[#0E0E10] px-3 font-mono text-xs text-[#F5F5F7] placeholder-[#6E6E73] outline-none transition-colors focus:border-white/25 disabled:cursor-not-allowed disabled:opacity-60"
                  />
                </div>

                <div className="space-y-1.5">
                  <label
                    htmlFor="openfall-base-url"
                    className="block text-xs font-medium text-[#A1A1A6]"
                  >
                    Custom base URL <span className="text-[#8E8E93]">(optional)</span>
                  </label>
                  <input
                    id="openfall-base-url"
                    disabled={
                      selectedPreset.id !== "custom-openai" || connTest.status === "testing"
                    }
                    type="url"
                    value={settings.custom_base_url ?? ""}
                    onChange={(e) => {
                      const val = e.target.value;
                      setSettings((prev) => ({
                        ...prev,
                        custom_base_url: val.length > 0 ? val : null,
                      }));
                      setDirty(true);
                      setSaveFeedback(null);
                    }}
                    placeholder={selectedPreset.base_url}
                    className="h-9 w-full rounded-lg border border-white/[0.08] bg-[#0E0E10] px-3 font-mono text-xs text-[#F5F5F7] placeholder-[#6E6E73] outline-none transition-colors focus:border-white/25 disabled:cursor-not-allowed disabled:opacity-60"
                  />
                </div>
              </div>

              {/* Row 2: API key management */}
              <div className="space-y-2.5 p-4">
                <div className="flex items-center justify-between gap-2">
                  <label
                    htmlFor="openfall-api-key"
                    className="text-xs font-medium text-[#A1A1A6]"
                  >
                    API key for {selectedPreset.name}
                  </label>
                  <span
                    className={`inline-flex items-center gap-1.5 text-xs ${
                      keySaved ? "text-emerald-400" : "text-[#8E8E93]"
                    }`}
                  >
                    <span
                      aria-hidden="true"
                      className={`h-1.5 w-1.5 rounded-full ${
                        keySaved ? "bg-emerald-400" : "bg-zinc-600"
                      }`}
                    />
                    {keySaved ? "Key saved" : "Not set"}
                  </span>
                </div>

                <div className="flex items-center gap-2">
                  <input
                    id="openfall-api-key"
                    disabled={keyBusy || connTest.status === "testing"}
                    onKeyDown={(event) => {
                      if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                        event.preventDefault();
                        void handleSaveKey();
                      }
                    }}
                    type="password"
                    autoComplete="off"
                    value={apiKeyInput}
                    onChange={(e) => {
                      setApiKeyInput(e.target.value);
                      setKeyFeedback(null);
                      setConnTest({ status: "idle", message: null, latencyMs: null });
                    }}
                    placeholder={
                      isLocalProvider
                        ? "Optional for local Ollama"
                        : keySaved
                          ? "Enter a new key to replace"
                          : "Paste API key"
                    }
                    className="h-9 min-w-0 flex-1 rounded-lg border border-white/[0.08] bg-[#0E0E10] px-3 text-xs text-[#F5F5F7] placeholder-[#6E6E73] outline-none transition-colors focus:border-white/25 disabled:cursor-not-allowed disabled:opacity-45"
                  />

                  <button
                    type="button"
                    disabled={keyBusy || connTest.status === "testing" || !apiKeyInput.trim()}
                    onClick={() => void handleSaveKey()}
                    className={`flex h-9 shrink-0 items-center gap-1.5 rounded-lg border border-white/[0.08] bg-[#1F1F23] px-3 text-xs font-medium text-[#F5F5F7] transition-[background-color,transform] duration-150 hover:bg-[#27272C] active:scale-[0.98] disabled:opacity-40 ${FOCUS_RING}`}
                  >
                    {keyBusy && <Loader2 className="h-4 w-4 animate-spin" strokeWidth={1.5} />}
                    Save key
                  </button>

                  {keySaved && (
                    <button
                      type="button"
                      disabled={keyBusy || connTest.status === "testing"}
                      onClick={() => void handleDeleteKey()}
                      aria-label="Delete saved key"
                      title="Delete saved key"
                      className={`flex h-9 shrink-0 items-center gap-1.5 rounded-lg border border-white/[0.08] bg-transparent px-3 text-xs text-rose-400 transition-[color,background-color,border-color,transform] duration-150 hover:border-rose-400/30 hover:bg-rose-400/10 active:scale-[0.98] disabled:opacity-40 ${FOCUS_RING}`}
                    >
                      <Trash2 className="h-4 w-4" strokeWidth={1.5} />
                      Delete
                    </button>
                  )}
                </div>

                {keyFeedback && (
                  <p
                    role="status"
                    className={`text-xs ${
                      keyFeedback.kind === "ok" ? "text-emerald-400" : "text-rose-400"
                    }`}
                  >
                    {keyFeedback.text}
                  </p>
                )}
              </div>

              {/* Row 3: Connection test */}
              <div
                aria-live="polite"
                className="flex flex-wrap items-center gap-3 bg-white/[0.015] px-4 py-3 [overflow-wrap:anywhere]"
              >
                <button
                  type="button"
                  disabled={
                    keyBusy || !selectedPreset.supports_vision || connTest.status === "testing"
                  }
                  onClick={() => void handleTestConnection()}
                  className={`flex h-8 min-w-[132px] shrink-0 items-center justify-center gap-1.5 rounded-lg border border-white/[0.08] bg-[#1F1F23] px-3 text-xs font-medium text-[#F5F5F7] transition-[background-color,transform] duration-150 hover:bg-[#27272C] active:scale-[0.98] disabled:opacity-50 ${FOCUS_RING}`}
                >
                  {connTest.status === "testing" && (
                    <Loader2 className="h-4 w-4 animate-spin text-sky-400" strokeWidth={1.5} />
                  )}
                  Test connection
                </button>

                {!selectedPreset.supports_vision && (
                  <p className="min-w-0 flex-1 text-xs text-[#A1A1A6]">
                    Save this key for voice input, then select a vision provider for desktop tasks.
                  </p>
                )}
                {connTest.status === "ok" && (
                  <p className="min-w-0 flex-1 break-words text-xs text-emerald-400">
                    {connTest.message}
                    {connTest.latencyMs !== null && (
                      <span className="ml-2 font-mono text-[11px] tabular-nums text-[#8E8E93]">
                        {connTest.latencyMs}ms
                      </span>
                    )}
                  </p>
                )}

                {connTest.status === "error" && (
                  <p className="min-w-0 flex-1 break-words text-xs text-rose-400">
                    {connTest.message}
                    {connTest.latencyMs !== null && (
                      <span className="ml-2 font-mono text-[11px] tabular-nums text-[#8E8E93]">
                        {connTest.latencyMs}ms
                      </span>
                    )}
                  </p>
                )}
              </div>
            </div>
          </section>

          {/* Voice section */}
          <section className="space-y-3">
            <h2 className="px-1 text-[13px] font-medium text-[#F5F5F7]">Voice</h2>

            <div className="divide-y divide-white/[0.06] overflow-hidden rounded-xl border border-white/[0.08] bg-[#161618]">
              <div className="flex flex-wrap items-center justify-between gap-4 px-4 py-3.5">
                <div className="min-w-0">
                  <label
                    htmlFor="openfall-stt"
                    className="block text-[13px] font-medium text-[#F5F5F7]"
                  >
                    Speech-to-text provider
                  </label>
                  <p className="mt-0.5 text-xs text-[#8E8E93]">
                    Transcribes push-to-talk audio
                  </p>
                </div>
                <div className="w-full sm:w-64">
                  <select
                    id="openfall-stt"
                    value={settings.stt_provider_id}
                    onChange={(e) => {
                      setSettings((prev) => ({ ...prev, stt_provider_id: e.target.value }));
                      setDirty(true);
                      setSaveFeedback(null);
                    }}
                    className="h-9 w-full rounded-lg border border-white/[0.08] bg-[#0E0E10] px-3 py-2 text-xs text-[#F5F5F7] outline-none transition-colors focus:border-white/25"
                  >
                    {STT_OPTIONS.map((opt) => (
                      <option key={opt.id} value={opt.id} className="bg-[#161618] text-[#F5F5F7]">
                        {opt.label}
                      </option>
                    ))}
                  </select>
                </div>
              </div>

              <div className="flex items-center justify-between gap-4 px-4 py-3.5">
                <div>
                  <div className="text-[13px] font-medium text-[#F5F5F7]">
                    Push-to-talk shortcut
                  </div>
                  <p className="mt-0.5 text-xs text-[#8E8E93]">Global toggle</p>
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  {hotkeyParts.map((part, idx) => (
                    <span key={`${part}-${idx}`} className="inline-flex items-center gap-1.5">
                      {idx > 0 && <span className="text-xs text-[#8E8E93]">+</span>}
                      <kbd className="rounded-[5px] border border-white/[0.12] bg-[#0E0E10] px-2 py-1 font-mono text-[11px] text-[#F5F5F7] shadow-[inset_0_-1px_0_rgba(255,255,255,0.06)]">
                        {part}
                      </kbd>
                    </span>
                  ))}
                </div>
              </div>
            </div>
          </section>

          {/* Safety section */}
          <section className="space-y-3">
            <h2 className="px-1 text-[13px] font-medium text-[#F5F5F7]">Safety</h2>

            <div className="divide-y divide-white/[0.06] overflow-hidden rounded-xl border border-white/[0.08] bg-[#161618]">
              <div className="flex items-center justify-between gap-4 px-4 py-3.5">
                <div className="min-w-0">
                  <div className="text-[13px] font-medium text-[#F5F5F7]">
                    Confirm high-risk actions
                  </div>
                  <p className="mt-0.5 text-xs text-[#8E8E93]">
                    Pause before deletes, payments, emails, or destructive terminal commands
                  </p>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={settings.confirm_high_risk}
                  aria-label="Confirm high-risk actions"
                  onClick={() => {
                    setSettings((prev) => ({
                      ...prev,
                      confirm_high_risk: !prev.confirm_high_risk,
                    }));
                    setDirty(true);
                    setSaveFeedback(null);
                  }}
                  className={`relative h-6 w-11 shrink-0 rounded-full p-0.5 transition-colors ${FOCUS_RING} ${
                    settings.confirm_high_risk ? "bg-sky-400" : "bg-white/[0.14]"
                  }`}
                >
                  <span
                    className={`block h-5 w-5 rounded-full bg-white shadow-[0_1px_2px_rgba(0,0,0,0.4)] transition-transform duration-150 ${
                      settings.confirm_high_risk ? "translate-x-5" : "translate-x-0"
                    }`}
                  />
                </button>
              </div>

              <div className="flex flex-wrap items-center justify-between gap-4 px-4 py-3.5">
                <div className="min-w-0">
                  <label
                    htmlFor="openfall-mouse-speed"
                    className="block text-[13px] font-medium text-[#F5F5F7]"
                  >
                    Mouse speed
                  </label>
                  <p className="mt-0.5 text-xs text-[#8E8E93]">
                    Cursor motion speed between actions
                  </p>
                </div>
                <div className="flex items-center gap-3">
                  <input
                    id="openfall-mouse-speed"
                    type="range"
                    min={10}
                    max={100}
                    value={settings.mouse_speed_percent}
                    onChange={(e) => {
                      setSettings((prev) => ({
                        ...prev,
                        mouse_speed_percent: Number(e.target.value),
                      }));
                      setDirty(true);
                      setSaveFeedback(null);
                    }}
                    className="openfall-range w-40"
                  />
                  <span className="w-10 text-right font-mono text-xs tabular-nums text-[#F5F5F7]">
                    {settings.mouse_speed_percent}%
                  </span>
                </div>
              </div>

              <div className="flex items-center justify-between gap-4 px-4 py-3.5">
                <div className="min-w-0">
                  <label
                    htmlFor="openfall-max-steps"
                    className="block text-[13px] font-medium text-[#F5F5F7]"
                  >
                    Max steps per task
                  </label>
                  <p className="mt-0.5 text-xs text-[#8E8E93]">
                    Stops automatically after reaching this limit
                  </p>
                </div>
                <input
                  id="openfall-max-steps"
                  type="number"
                  min={1}
                  max={200}
                  value={settings.max_steps}
                  onChange={(e) => {
                    setSettings((prev) => ({
                      ...prev,
                      max_steps: Number(e.target.value),
                    }));
                    setDirty(true);
                    setSaveFeedback(null);
                  }}
                  className="openfall-number h-9 w-24 shrink-0 rounded-lg border border-white/[0.08] bg-[#0E0E10] px-3 text-right font-mono text-xs tabular-nums text-[#F5F5F7] outline-none transition-colors focus:border-white/25"
                />
              </div>

              {/* Sensitive window blocklist */}
              <div className="space-y-3 p-4">
                <div>
                  <div className="text-[13px] font-medium text-[#F5F5F7]">
                    Sensitive window blocklist
                  </div>
                  <p className="mt-0.5 text-xs text-[#8E8E93]">
                    OpenFall refuses to observe or act when an active window title matches any
                    keyword
                  </p>
                </div>

                <div className="flex items-center gap-2">
                  <input
                    type="text"
                    value={newKeyword}
                    onChange={(e) => setNewKeyword(e.target.value)}
                    onKeyDown={handleKeywordKeyDown}
                    placeholder="Add keyword, e.g. 1Password or PayPal"
                    className="h-9 min-w-0 flex-1 rounded-lg border border-white/[0.08] bg-[#0E0E10] px-3 text-xs text-[#F5F5F7] placeholder-[#6E6E73] outline-none transition-colors focus:border-white/25"
                  />
                  <button
                    type="button"
                    onClick={handleAddKeyword}
                    disabled={!newKeyword.trim()}
                    className={`flex h-9 shrink-0 items-center gap-1 rounded-lg border border-white/[0.08] bg-[#1F1F23] px-3 text-xs font-medium text-[#F5F5F7] transition-[background-color,transform] duration-150 hover:bg-[#27272C] active:scale-[0.98] disabled:opacity-40 ${FOCUS_RING}`}
                  >
                    <Plus className="h-4 w-4" strokeWidth={1.5} />
                    Add
                  </button>
                </div>

                {settings.blocked_window_keywords.length > 0 && (
                  <div className="flex flex-wrap gap-1.5">
                    {settings.blocked_window_keywords.map((kw) => (
                      <span
                        key={kw}
                        className="inline-flex max-w-full items-center gap-1 rounded-lg border border-white/[0.08] bg-[#0E0E10] py-1 pl-2.5 pr-1.5 text-xs text-[#E5E5EA]"
                      >
                        <span className="min-w-0 [overflow-wrap:anywhere]">{kw}</span>
                        <button
                          type="button"
                          onClick={() => handleRemoveKeyword(kw)}
                          aria-label={`Remove ${kw}`}
                          className={`rounded p-0.5 text-[#8E8E93] transition-colors hover:bg-[#1F1F23] hover:text-[#F5F5F7] ${FOCUS_RING}`}
                        >
                          <X className="h-3.5 w-3.5" strokeWidth={1.5} />
                        </button>
                      </span>
                    ))}
                  </div>
                )}
              </div>
            </div>

            <p className="px-1 text-xs text-[#8E8E93]">
              Emergency stop:{" "}
              <kbd className="rounded-[5px] border border-white/[0.12] bg-[#161618] px-1.5 py-0.5 font-mono text-[11px] text-[#F5F5F7] shadow-[inset_0_-1px_0_rgba(255,255,255,0.06)]">
                Esc
              </kbd>{" "}
              × 2 within{" "}
              <span className="font-mono tabular-nums text-[#A1A1A6]">
                {settings.double_esc_window_ms}ms
              </span>{" "}
              or move your mouse to pause immediately
            </p>
          </section>
        </div>

        {/* Sticky translucent footer */}
        <footer className="sticky bottom-0 z-10 mt-auto border-t border-white/[0.08] bg-[#0E0E10]/88 backdrop-blur-xl">
          <div className="mx-auto flex w-full max-w-[600px] flex-wrap items-center justify-between gap-3 px-6 py-3 [overflow-wrap:anywhere]">
            <div className="flex items-center gap-3">
              <button
                type="button"
                disabled={resetting}
                onClick={() => void handleResetHistory()}
                className={`flex items-center gap-1.5 rounded-lg px-1 py-1 text-xs text-[#A1A1A6] transition-colors hover:text-[#F5F5F7] disabled:opacity-40 ${FOCUS_RING}`}
              >
                {resetting && <Loader2 className="h-4 w-4 animate-spin" strokeWidth={1.5} />}
                Reset history
              </button>
              {resetFeedback && (
                <span className="text-xs text-[#A1A1A6]">{resetFeedback}</span>
              )}
            </div>

            <div className="flex items-center gap-3">
              {dirty && !saveFeedback && (
                <span className="inline-flex items-center gap-1.5 text-xs text-amber-400">
                  <span aria-hidden="true" className="h-1.5 w-1.5 rounded-full bg-amber-400" />
                  Unsaved changes
                </span>
              )}
              {saveFeedback && (
                <span
                  className={`text-xs ${
                    saveFeedback.kind === "ok" ? "text-emerald-400" : "text-rose-400"
                  }`}
                >
                  {saveFeedback.text}
                </span>
              )}

              <button
                type="submit"
                disabled={saving}
                className={`flex h-9 items-center gap-1.5 rounded-lg bg-[#F5F5F7] px-4 text-xs font-medium text-[#0E0E10] shadow-[inset_0_0.5px_0_rgba(255,255,255,0.65)] transition-[background-color,transform] duration-150 hover:bg-white active:scale-[0.98] disabled:opacity-50 ${FOCUS_RING}`}
              >
                {saving && <Loader2 className="h-4 w-4 animate-spin" strokeWidth={1.5} />}
                Save settings
              </button>
            </div>
          </div>
        </footer>
      </form>
    </div>
  );
}
