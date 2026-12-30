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

function formatHotkey(hotkey: string): string {
  return hotkey
    .split("+")
    .map((part) => part.trim())
    .filter(Boolean)
    .join(" + ");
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

  return (
    <div className="openfall-scroll h-full w-full scroll-pb-24 overflow-y-auto [scrollbar-gutter:stable] bg-[#0E0E10] text-zinc-100">
      <form
        onSubmit={(e) => void handleSaveSettings(e)}
        onKeyDown={(event) => {
          if (event.ctrlKey && event.key.toLowerCase() === "s") {
            event.preventDefault();
            if (!saving) event.currentTarget.requestSubmit();
          }
        }}
        className="mx-auto max-w-xl px-4 py-6 sm:px-6"
      >
        {/* Header */}
        <header className="flex items-start justify-between gap-4 pb-6">
          <div>
            <h1 className="text-[18px] font-medium tracking-tight text-zinc-100">
              Settings
            </h1>
            <p className="mt-1 text-xs text-zinc-400">
              Configure your vision model, voice input, and safety controls
            </p>
          </div>
          <span className="mt-0.5 shrink-0 font-mono text-[11px] tabular-nums text-zinc-500">
            v0.2.0
          </span>
        </header>

        {/* Providers section */}
        <section className="space-y-4 border-t border-white/[0.08] py-6">
          <div>
            <h2 className="text-sm font-medium text-zinc-100">Providers</h2>
            <p className="mt-0.5 text-xs text-zinc-500">
              Choose a vision model preset and store your API key locally
            </p>
          </div>

          <div
            role="radiogroup"
            aria-label="Vision provider presets"
            className="space-y-1"
          >
            {presets.map((preset) => {
              const selected = preset.id === selectedPreset.id;
              return (
                <button
                  key={preset.id}
                  type="button"
                  role="radio"
                  disabled={keyBusy || connTest.status === "testing"}
                  title={preset.supports_vision ? preset.notes : "Voice transcription only. Choose a vision model for desktop tasks."}
                  tabIndex={selected ? 0 : -1}
                  onKeyDown={(event) => {
                    if (!["ArrowDown", "ArrowRight", "ArrowUp", "ArrowLeft"].includes(event.key)) return;
                    event.preventDefault();
                    const radios = Array.from(event.currentTarget.parentElement!.querySelectorAll<HTMLButtonElement>("button:enabled"));
                    const direction = ["ArrowDown", "ArrowRight"].includes(event.key) ? 1 : -1;
                    const next = radios[(radios.indexOf(event.currentTarget) + direction + radios.length) % radios.length];
                    next.focus();
                    next.click();
                  }}
                  aria-checked={selected}
                  onClick={() => !selected && handleSelectPreset(preset)}
                  className={`flex w-full items-center gap-3 rounded-lg border disabled:opacity-50 px-3 py-2.5 text-left transition-colors ${FOCUS_RING} ${
                    selected
                      ? "border-white/25 bg-[#151517]"
                      : "border-transparent hover:bg-[#1E1E22]"
                  }`}
                >
                  <span
                    aria-hidden="true"
                    className={`flex h-4 w-4 shrink-0 items-center justify-center rounded-full border transition-colors ${
                      selected ? "border-sky-400" : "border-white/20"
                    }`}
                  >
                    {selected && <span className="h-1.5 w-1.5 rounded-full bg-sky-400" />}
                  </span>

                  <div className="min-w-0 flex-1">
                    <div className="truncate text-[13px] font-medium text-zinc-100">
                      {preset.name}
                    </div>
                    <p className="text-xs text-zinc-400 [overflow-wrap:anywhere]">{preset.notes}</p>
                  </div>

                  <span className="shrink-0 font-mono text-[11px] text-zinc-500">
                    {preset.tier_badge}
                  </span>
                </button>
              );
            })}
          </div>

          {/* Model ID and optional Base URL */}
          <div className="grid gap-3 pt-2 sm:grid-cols-2">
            <div className="space-y-1.5">
              <label
                htmlFor="openfall-model"
                className="block text-xs font-medium text-zinc-400"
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
                className="w-full rounded-lg border border-white/[0.08] bg-[#151517] px-3 py-2 font-mono text-xs text-zinc-100 placeholder-zinc-500 outline-none transition-colors focus:border-white/25"
              />
            </div>

            <div className="space-y-1.5">
              <label
                htmlFor="openfall-base-url"
                className="block text-xs font-medium text-zinc-400"
              >
                Custom base URL <span className="text-zinc-500">(optional)</span>
              </label>
              <input
                id="openfall-base-url"
                disabled={selectedPreset.id !== "custom-openai" || connTest.status === "testing"}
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
                className="w-full rounded-lg border border-white/[0.08] bg-[#151517] px-3 py-2 font-mono text-xs text-zinc-100 placeholder-zinc-500 outline-none transition-colors focus:border-white/25"
              />
            </div>
          </div>

          {/* API key management */}
          <div className="space-y-2 pt-2">
            <div className="flex items-center justify-between gap-2">
              <label
                htmlFor="openfall-api-key"
                className="text-xs font-medium text-zinc-400"
              >
                API key for {selectedPreset.name}
              </label>
              <span
                className={`text-xs ${keySaved ? "text-emerald-400" : "text-zinc-500"}`}
              >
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
                className="min-w-0 flex-1 rounded-lg border border-white/[0.08] bg-[#151517] px-3 py-2 text-xs text-zinc-100 placeholder-zinc-500 outline-none transition-colors focus:border-white/25"
              />

              <button
                type="button"
                disabled={keyBusy || connTest.status === "testing" || !apiKeyInput.trim()}
                onClick={() => void handleSaveKey()}
                className={`flex h-8 shrink-0 items-center gap-1.5 rounded-lg border border-white/[0.08] bg-[#1E1E22] px-3 text-xs font-medium text-zinc-100 transition-colors hover:border-white/20 disabled:opacity-40 ${FOCUS_RING}`}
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
                  className={`flex h-8 shrink-0 items-center gap-1.5 rounded-lg border border-white/[0.08] px-2.5 text-xs text-rose-400 transition-colors hover:border-rose-400/30 hover:bg-rose-400/10 disabled:opacity-40 ${FOCUS_RING}`}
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

            {/* Connection test row */}
            <div aria-live="polite" className="flex min-h-10 flex-wrap items-start gap-2 pt-1 [overflow-wrap:anywhere]">
              <button
                type="button"
                disabled={keyBusy || !selectedPreset.supports_vision || connTest.status === "testing"}
                onClick={() => void handleTestConnection()}
                className={`flex h-8 w-36 shrink-0 items-center justify-center gap-1.5 rounded-lg border border-white/[0.08] bg-[#151517] px-3 text-xs font-medium text-zinc-200 transition-colors hover:bg-[#1E1E22] disabled:opacity-50 ${FOCUS_RING}`}
              >
                {connTest.status === "testing" && (
                  <Loader2 className="h-4 w-4 animate-spin text-sky-400" strokeWidth={1.5} />
                )}
                Test connection
              </button>

              {!selectedPreset.supports_vision && (
                <p className="min-w-0 flex-1 text-xs text-zinc-400">
                  Save this key for voice input, then select a vision provider for desktop tasks.
                </p>
              )}
              {connTest.status === "ok" && (
                <p className="min-w-0 flex-1 break-words pt-1.5 text-xs text-emerald-400">
                  {connTest.message}
                </p>
              )}

              {connTest.status === "error" && (
                <p className="min-w-0 flex-1 break-words pt-1.5 text-xs text-rose-400">
                  {connTest.message}
                  {connTest.latencyMs !== null && (
                    <span className="ml-2 font-mono text-[11px] tabular-nums text-zinc-500">
                      {connTest.latencyMs}ms
                    </span>
                  )}
                </p>
              )}
            </div>
          </div>
        </section>

        {/* Voice section */}
        <section className="space-y-4 border-t border-white/[0.08] py-6">
          <h2 className="text-sm font-medium text-zinc-100">Voice</h2>

          <div className="grid gap-3 sm:grid-cols-2">
            <div className="space-y-1.5">
              <label
                htmlFor="openfall-stt"
                className="block text-xs font-medium text-zinc-400"
              >
                Speech-to-text provider
              </label>
              <select
                id="openfall-stt"
                value={settings.stt_provider_id}
                onChange={(e) => {
                  setSettings((prev) => ({ ...prev, stt_provider_id: e.target.value }));
                  setDirty(true);
                  setSaveFeedback(null);
                }}
                className="w-full rounded-lg border border-white/[0.08] bg-[#151517] px-3 py-2 text-xs text-zinc-100 outline-none transition-colors focus:border-white/25"
              >
                {STT_OPTIONS.map((opt) => (
                  <option key={opt.id} value={opt.id} className="bg-[#151517] text-zinc-100">
                    {opt.label}
                  </option>
                ))}
              </select>
            </div>

            <div className="space-y-1.5">
              <div className="text-xs font-medium text-zinc-400">Push-to-talk shortcut</div>
              <div className="flex h-[34px] items-center justify-between rounded-lg border border-white/[0.08] bg-[#151517] px-3">
                <kbd className="rounded border border-white/10 bg-[#0E0E10] px-1.5 py-0.5 font-mono text-[11px] text-zinc-200">
                  {formatHotkey(settings.ptt_hotkey || "Ctrl+Space")}
                </kbd>
                <span className="text-xs text-zinc-500">Global toggle</span>
              </div>
            </div>
          </div>
        </section>

        {/* Safety section */}
        <section className="space-y-4 border-t border-white/[0.08] py-6">
          <h2 className="text-sm font-medium text-zinc-100">Safety</h2>

          <div className="flex items-center justify-between gap-4">
            <div>
              <div className="text-[13px] font-medium text-zinc-100">
                Confirm high-risk actions
              </div>
              <p className="mt-0.5 text-xs text-zinc-500">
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
              className={`relative h-6 w-10 shrink-0 rounded-full border transition-colors ${FOCUS_RING} ${
                settings.confirm_high_risk
                  ? "border-zinc-100 bg-zinc-100"
                  : "border-white/[0.12] bg-[#151517]"
              }`}
            >
              <span
                className={`absolute top-0.5 left-0.5 h-4 w-4 rounded-full transition-transform ${
                  settings.confirm_high_risk
                    ? "translate-x-4 bg-zinc-950"
                    : "translate-x-0 bg-zinc-400"
                }`}
              />
            </button>
          </div>

          <div className="grid gap-4 pt-1 sm:grid-cols-2">
            <div className="space-y-2">
              <div className="flex items-center justify-between text-xs">
                <label htmlFor="openfall-mouse-speed" className="font-medium text-zinc-400">
                  Mouse speed
                </label>
                <span className="font-mono tabular-nums text-zinc-300">
                  {settings.mouse_speed_percent}%
                </span>
              </div>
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
                className="w-full accent-zinc-200"
              />
            </div>

            <div className="space-y-1.5">
              <label
                htmlFor="openfall-max-steps"
                className="block text-xs font-medium text-zinc-400"
              >
                Max steps per task
              </label>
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
                className="w-full rounded-lg border border-white/[0.08] bg-[#151517] px-3 py-1.5 font-mono text-xs tabular-nums text-zinc-100 outline-none transition-colors focus:border-white/25"
              />
            </div>
          </div>

          {/* Sensitive window blocklist */}
          <div className="space-y-2 pt-2">
            <div>
              <div className="text-xs font-medium text-zinc-400">
                Sensitive window blocklist
              </div>
              <p className="mt-0.5 text-xs text-zinc-500">
                OpenFall refuses to observe or act when an active window title matches any keyword
              </p>
            </div>

            <div className="flex items-center gap-2">
              <input
                type="text"
                value={newKeyword}
                onChange={(e) => setNewKeyword(e.target.value)}
                onKeyDown={handleKeywordKeyDown}
                placeholder="Add keyword (e.g. 1Password, PayPal)"
                className="min-w-0 flex-1 rounded-lg border border-white/[0.08] bg-[#151517] px-3 py-1.5 text-xs text-zinc-100 placeholder-zinc-500 outline-none transition-colors focus:border-white/25"
              />
              <button
                type="button"
                onClick={handleAddKeyword}
                disabled={!newKeyword.trim()}
                className={`flex h-8 shrink-0 items-center gap-1 rounded-lg border border-white/[0.08] bg-[#151517] px-3 text-xs font-medium text-zinc-200 transition-colors hover:bg-[#1E1E22] disabled:opacity-40 ${FOCUS_RING}`}
              >
                <Plus className="h-4 w-4" strokeWidth={1.5} />
                Add
              </button>
            </div>

            {settings.blocked_window_keywords.length > 0 && (
              <div className="flex flex-wrap gap-1.5 pt-1">
                {settings.blocked_window_keywords.map((kw) => (
                  <span
                    key={kw}
                    className="inline-flex max-w-full items-center gap-1 rounded-md border border-white/[0.08] bg-[#151517] px-2 py-1 text-xs text-zinc-300"
                  >
                    <span className="min-w-0 [overflow-wrap:anywhere]">{kw}</span>
                    <button
                      type="button"
                      onClick={() => handleRemoveKeyword(kw)}
                      aria-label={`Remove ${kw}`}
                      className={`rounded p-0.5 text-zinc-500 transition-colors hover:bg-[#1E1E22] hover:text-zinc-100 ${FOCUS_RING}`}
                    >
                      <X className="h-3.5 w-3.5" strokeWidth={1.5} />
                    </button>
                  </span>
                ))}
              </div>
            )}
          </div>

          <p className="pt-1 text-xs text-zinc-500">
            Emergency stop:{" "}
            <kbd className="rounded border border-white/10 bg-[#151517] px-1.5 py-0.5 font-mono text-[11px] text-zinc-300">
              Esc
            </kbd>{" "}
            × 2 within{" "}
            <span className="font-mono tabular-nums text-zinc-400">
              {settings.double_esc_window_ms}ms
            </span>{" "}
            or move your mouse to pause immediately
          </p>
        </section>

        {/* Footer actions */}
        <footer className="sticky bottom-0 flex flex-wrap items-center justify-between gap-3 border-t border-white/[0.08] bg-[#0E0E10] py-3 [overflow-wrap:anywhere]">
          <div className="flex items-center gap-3">
            <button
              type="button"
              disabled={resetting}
              onClick={() => void handleResetHistory()}
              className={`flex items-center gap-1.5 rounded-lg px-1 py-1 text-xs text-zinc-400 transition-colors hover:text-zinc-100 disabled:opacity-40 ${FOCUS_RING}`}
            >
              {resetting && <Loader2 className="h-4 w-4 animate-spin" strokeWidth={1.5} />}
              Reset history
            </button>
            {resetFeedback && (
              <span className="text-xs text-zinc-400">{resetFeedback}</span>
            )}
          </div>

          <div className="flex items-center gap-3">
            {dirty && !saveFeedback && (
              <span className="text-xs text-amber-400">Unsaved changes</span>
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
              className={`flex h-9 items-center gap-1.5 rounded-lg bg-zinc-100 px-4 text-xs font-medium text-zinc-950 transition-colors hover:bg-white disabled:opacity-50 ${FOCUS_RING}`}
            >
              {saving && <Loader2 className="h-4 w-4 animate-spin" strokeWidth={1.5} />}
              Save settings
            </button>
          </div>
        </footer>
      </form>
    </div>
  );
}
