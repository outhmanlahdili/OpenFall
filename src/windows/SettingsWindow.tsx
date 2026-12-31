import { type CSSProperties, type FormEvent, type KeyboardEvent, useCallback, useEffect, useRef, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  Cancel01Icon,
  CpuIcon,
  Delete02Icon,
  Loading03Icon,
  Mic01Icon,
  PlusSignIcon,
  Shield01Icon,
  Tick02Icon,
} from "@hugeicons/core-free-icons";
import {
  DEFAULT_PRESETS,
  DEFAULT_SETTINGS,
  deleteApiKey,
  getSettings,
  hasApiKey,
  listProviderModels,
  listProviderPresets,
  resetAgentHistory,
  saveApiKey,
  saveSettings,
  testProviderConnection,
} from "../lib/tauri";
import { ModelPicker } from "../components/ModelPicker";
import type { AppSettings, ModelOption, ProviderPreset } from "../lib/types";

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

type SettingsSection = "models" | "voice" | "safety";

const NAV_ITEMS: Array<{ id: SettingsSection; label: string; icon: typeof CpuIcon }> = [
  { id: "models", label: "Models", icon: CpuIcon },
  { id: "voice", label: "Voice", icon: Mic01Icon },
  { id: "safety", label: "Safety", icon: Shield01Icon },
];

export function SettingsWindow() {
  const [activeSection, setActiveSection] = useState<SettingsSection>("models");
  const [presets, setPresets] = useState<ProviderPreset[]>(DEFAULT_PRESETS);
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [hydrated, setHydrated] = useState(false);

  // Per-provider API key UI state (never logged or persisted beyond submit)
  const [apiKeyInput, setApiKeyInput] = useState("");
  const [keySaved, setKeySaved] = useState<boolean>(false);
  const [keyChecking, setKeyChecking] = useState<boolean>(false);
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
  const connTestRequest = useRef(0);

  // Live model picker state
  const [availableModels, setAvailableModels] = useState<ModelOption[]>([]);
  const [modelsLoading, setModelsLoading] = useState(false);
  const [modelsError, setModelsError] = useState<string | null>(null);
  const [editingEndpoint, setEditingEndpoint] = useState(false);
  const modelsRequest = useRef(0);
  const lastModelScope = useRef<string>("");

  const loadModels = useCallback(
    async (providerId: string, baseUrl: string | null, clearExisting = false) => {
      const reqId = ++modelsRequest.current;
      setModelsLoading(true);
      setModelsError(null);
      if (clearExisting) {
        setAvailableModels([]);
      }
      try {
        const list = await listProviderModels(providerId, baseUrl);
        if (reqId !== modelsRequest.current) return;
        setAvailableModels(list);
      } catch (err) {
        if (reqId !== modelsRequest.current) return;
        if (clearExisting) {
          setAvailableModels([]);
        }
        setModelsError(err instanceof Error ? err.message : String(err));
      } finally {
        if (reqId === modelsRequest.current) {
          setModelsLoading(false);
        }
      }
    },
    []
  );

  useEffect(() => {
    if (!hydrated) return;
    if (editingEndpoint) {
      // A partial hostname can already be a reachable endpoint. Wait for
      // Refresh or Save before sending a credentialed discovery request.
      ++modelsRequest.current;
      setAvailableModels([]);
      setModelsLoading(false);
      setModelsError(null);
      return;
    }
    const baseUrl =
      settings.custom_base_url && settings.custom_base_url.trim().length > 0
        ? settings.custom_base_url.trim()
        : null;
    const scope = `${settings.active_provider_id}::${baseUrl ?? ""}`;
    const scopeChanged = lastModelScope.current !== scope;
    lastModelScope.current = scope;
    void loadModels(settings.active_provider_id, baseUrl, scopeChanged);
  }, [hydrated, settings.active_provider_id, settings.custom_base_url, editingEndpoint, loadModels]);

  // Blocklist input & feedback
  const [newKeyword, setNewKeyword] = useState("");
  const [keywordFeedback, setKeywordFeedback] = useState<string | null>(null);

  // Max steps string draft so typing/backspacing stays natural
  const [maxStepsDraft, setMaxStepsDraft] = useState(String(DEFAULT_SETTINGS.max_steps));

  // Save and reset states
  const [saving, setSaving] = useState(false);
  const [dirty, setDirty] = useState(false);
  const [saveFeedback, setSaveFeedback] = useState<{ kind: "ok" | "error"; text: string } | null>(
    null
  );
  const [resetting, setResetting] = useState(false);
  const [resetFeedback, setResetFeedback] = useState<string | null>(null);
  const resetTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (resetTimerRef.current !== null) {
        window.clearTimeout(resetTimerRef.current);
      }
    };
  }, []);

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
        setMaxStepsDraft(String(settingsRes.value.max_steps || DEFAULT_SETTINGS.max_steps));
      }
      setHydrated(true);
    }

    void load();
    return () => {
      active = false;
    };
  }, []);

  const keyRequest = useRef(0);
  const settingsRef = useRef(settings);
  settingsRef.current = settings;
  const refreshKeyStatus = useCallback(async (providerId: string) => {
    const request = ++keyRequest.current;
    setKeyChecking(true);
    const exists = await hasApiKey(providerId).catch(() => null);
    if (request !== keyRequest.current) return;
    setKeyChecking(false);
    setKeySaved(exists === true);
    if (exists === null) {
      setKeyFeedback({
        kind: "error",
        text: "Could not read Windows Credential Manager. Check access and retry.",
      });
    }
  }, []);

  useEffect(() => {
    if (!hydrated) return;
    setKeyFeedback(null);
    ++connTestRequest.current;
    setConnTest({ status: "idle", message: null, latencyMs: null });
    void refreshKeyStatus(settings.active_provider_id);
  }, [hydrated, settings.active_provider_id, refreshKeyStatus]);

  // Re-sync settings and key status whenever the Settings window regains focus.
  useEffect(() => {
    const onFocus = () => {
      if (keyBusy || connTest.status === "testing") return;
      void refreshKeyStatus(settings.active_provider_id);
      if (!dirty && !apiKeyInput) {
        const snapshot = settings;
        getSettings()
          // A keyboard selection may have changed the draft while IPC was pending.
          .then((fresh) => {
            if (settingsRef.current !== snapshot) return;
            setSettings(fresh);
            setMaxStepsDraft(String(fresh.max_steps || DEFAULT_SETTINGS.max_steps));
          })
          .catch(() => {});
      }
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [dirty, settings, apiKeyInput, keyBusy, connTest.status, refreshKeyStatus]);

  const selectedPreset =
    presets.find((p) => p.id === settings.active_provider_id) ?? presets[0];

  const customUrlTrimmed = (settings.custom_base_url ?? "").trim();
  const customUrlInvalid =
    selectedPreset.id === "custom-openai" &&
    customUrlTrimmed.length > 0 &&
    !/^https?:\/\/\S+$/i.test(customUrlTrimmed);

  function resetConnTest() {
    ++connTestRequest.current;
    setConnTest({ status: "idle", message: null, latencyMs: null });
  }

  function handleSelectPreset(preset: ProviderPreset) {
    setEditingEndpoint(preset.id === "custom-openai");
    setSettings((prev) => ({
      ...prev,
      active_provider_id: preset.id,
      active_model: preset.default_model,
      custom_base_url: null,
    }));
    resetConnTest();
    setKeySaved(false);
    setKeyChecking(true);
    setApiKeyInput("");
    setDirty(true);
    setSaveFeedback(null);
  }

  async function handleSaveKey() {
    const trimmed = apiKeyInput.trim();
    if (!trimmed) return;
    const providerId = settings.active_provider_id;
    const reqId = ++keyRequest.current;
    resetConnTest();
    setKeyBusy(true);
    setKeyChecking(false);
    setKeyFeedback(null);
    try {
      await saveApiKey(providerId, trimmed);
      if (reqId !== keyRequest.current) return;
      setApiKeyInput("");
      const verified = await hasApiKey(providerId);
      if (reqId !== keyRequest.current) return;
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
      if (reqId !== keyRequest.current) return;
      setKeyFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      if (reqId === keyRequest.current) {
        setKeyBusy(false);
      }
    }
  }

  async function handleDeleteKey() {
    const providerId = settings.active_provider_id;
    const reqId = ++keyRequest.current;
    resetConnTest();
    setKeyBusy(true);
    setKeyChecking(false);
    setKeyFeedback(null);
    try {
      await deleteApiKey(providerId);
      if (reqId !== keyRequest.current) return;
      const shared = await hasApiKey(providerId);
      if (reqId !== keyRequest.current) return;
      setKeySaved(shared);
      setApiKeyInput("");
      setKeyFeedback({
        kind: "ok",
        text: shared ? "Using the other Gemini preset’s saved key" : "Saved key removed",
      });
    } catch (err) {
      if (reqId !== keyRequest.current) return;
      setKeyFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      if (reqId === keyRequest.current) {
        setKeyBusy(false);
      }
    }
  }

  async function handleTestConnection() {
    if (customUrlInvalid) {
      setConnTest({
        status: "error",
        message: "Base URL must start with http:// or https://",
        latencyMs: null,
      });
      return;
    }
    const providerId = settings.active_provider_id;
    const model = settings.active_model.trim() || selectedPreset.default_model;
    const baseUrl =
      settings.custom_base_url && settings.custom_base_url.trim().length > 0
        ? settings.custom_base_url.trim()
        : null;
    const pendingKey = apiKeyInput.trim();
    const keyReqId = pendingKey.length > 0 ? ++keyRequest.current : null;
    const testReqId = ++connTestRequest.current;
    if (keyReqId !== null) {
      setKeyChecking(false);
    }
    setConnTest({ status: "testing", message: null, latencyMs: null });
    const started = performance.now();
    try {
      // Auto-save any newly typed key before testing so the user does not hit a missing-key error.
      if (keyReqId !== null) {
        await saveApiKey(providerId, pendingKey);
        if (testReqId !== connTestRequest.current) return;
        setApiKeyInput("");
        const verified = await hasApiKey(providerId);
        if (testReqId !== connTestRequest.current) return;
        if (keyReqId === keyRequest.current) {
          setKeySaved(verified);
        }
        if (!verified) {
          throw new Error("Key could not be verified in Windows Credential Manager");
        }
        setKeyFeedback({
          kind: "ok",
          text: "Key stored in Windows Credential Manager",
        });
      }

      const response = await testProviderConnection(providerId, model, baseUrl);
      if (testReqId !== connTestRequest.current) return;
      const latencyMs = Math.round(performance.now() - started);
      setConnTest({
        status: "ok",
        message: response || "Connection verified",
        latencyMs,
      });
    } catch (err) {
      if (testReqId !== connTestRequest.current) return;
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
    const exists = settings.blocked_window_keywords.some(
      (item) => item.toLowerCase() === trimmed.toLowerCase()
    );
    if (exists) {
      setKeywordFeedback(`"${trimmed}" is already in the blocklist`);
      return;
    }
    setSettings((prev) => ({
      ...prev,
      blocked_window_keywords: [...prev.blocked_window_keywords, trimmed],
    }));
    setNewKeyword("");
    setKeywordFeedback(null);
    setDirty(true);
    setSaveFeedback(null);
  }

  function handleKeywordKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (e.key === "Enter" && !e.nativeEvent.isComposing) {
      e.preventDefault();
      handleAddKeyword();
    }
  }

  function handleRemoveKeyword(keyword: string) {
    setSettings((prev) => ({
      ...prev,
      blocked_window_keywords: prev.blocked_window_keywords.filter((k) => k !== keyword),
    }));
    setKeywordFeedback(null);
    setDirty(true);
    setSaveFeedback(null);
  }

  async function handleSaveSettings(e?: FormEvent<HTMLFormElement>) {
    if (e) e.preventDefault();
    if (!selectedPreset.supports_vision) {
      setSaveFeedback({
        kind: "error",
        text: "Choose a vision preset after saving your voice key.",
      });
      return;
    }
    if (customUrlInvalid) {
      setSaveFeedback({
        kind: "error",
        text: "Custom base URL must start with http:// or https://",
      });
      return;
    }
    const parsedSteps = Number(maxStepsDraft);
    const normalizedSteps =
      maxStepsDraft.trim() !== "" && Number.isFinite(parsedSteps)
        ? Math.max(1, Math.min(200, Math.round(parsedSteps)))
        : DEFAULT_SETTINGS.max_steps;
    const normalizedSpeed = Number.isFinite(settings.mouse_speed_percent)
      ? Math.max(10, Math.min(100, Math.round(settings.mouse_speed_percent)))
      : DEFAULT_SETTINGS.mouse_speed_percent;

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
        max_steps: normalizedSteps,
        mouse_speed_percent: normalizedSpeed,
      };
      await saveSettings(normalized);
      // A new draft may have been entered while the save was pending.
      if (settingsRef.current !== settings) return;
      setSettings(normalized);
      setEditingEndpoint(false);
      setMaxStepsDraft(String(normalizedSteps));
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
    if (resetTimerRef.current !== null) {
      window.clearTimeout(resetTimerRef.current);
      resetTimerRef.current = null;
    }
    try {
      await resetAgentHistory();
      setResetFeedback("History cleared");
      resetTimerRef.current = window.setTimeout(() => {
        resetTimerRef.current = null;
        setResetFeedback(null);
      }, 2800);
    } catch (err) {
      setResetFeedback(err instanceof Error ? err.message : String(err));
    } finally {
      setResetting(false);
    }
  }

  const isLocalProvider = selectedPreset.id === "ollama-local";

  const hotkeyParts = splitHotkey(settings.ptt_hotkey || "Ctrl+Space");
  const rangePct = `${Math.max(0, Math.min(100, ((settings.mouse_speed_percent - 10) / 90) * 100))}%`;

  function handleNavKeyDown(e: KeyboardEvent<HTMLButtonElement>, currentIndex: number) {
    if (!["ArrowDown", "ArrowUp", "ArrowRight", "ArrowLeft", "Home", "End"].includes(e.key)) return;
    e.preventDefault();
    let nextIdx = currentIndex;
    if (e.key === "Home") nextIdx = 0;
    else if (e.key === "End") nextIdx = NAV_ITEMS.length - 1;
    else {
      const dir = ["ArrowDown", "ArrowRight"].includes(e.key) ? 1 : -1;
      nextIdx = (currentIndex + dir + NAV_ITEMS.length) % NAV_ITEMS.length;
    }
    const next = NAV_ITEMS[nextIdx];
    setActiveSection(next.id);
    const tabs = e.currentTarget.parentElement?.querySelectorAll<HTMLButtonElement>('[role="tab"]');
    tabs?.[nextIdx]?.focus();
  }

  return (
    <div className="h-full w-full overflow-hidden bg-[#0E0E10] text-[#F5F5F7]">
      <form
        onSubmit={(e) => void handleSaveSettings(e)}
        onKeyDown={(event) => {
          if (event.ctrlKey && event.key.toLowerCase() === "s") {
            event.preventDefault();
            if (!saving) event.currentTarget.requestSubmit();
          }
        }}
        className="flex h-full w-full flex-col sm:flex-row"
      >
        {/* Left structural sidebar (top segmented strip on narrow viewports) */}
        <aside className="flex w-full shrink-0 flex-col border-b border-white/[0.06] bg-[#111113] sm:w-[176px] sm:border-r sm:border-b-0">
          <div className="hidden items-center justify-between px-4 pt-5 pb-4 sm:flex">
            <span className="text-[15px] font-semibold tracking-[-0.03em] text-[#F5F5F7]">
              OpenFall
            </span>
          </div>

          <nav
            role="tablist"
            aria-label="Settings sections"
            aria-orientation="vertical"
            className="flex gap-1 p-2.5 sm:flex-col sm:gap-1 sm:px-2.5 sm:py-0"
          >
            {NAV_ITEMS.map(({ id, label, icon: Icon }, idx) => {
              const active = activeSection === id;
              return (
                <button
                  key={id}
                  id={`settings-tab-${id}`}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  aria-controls={`settings-panel-${id}`}
                  tabIndex={active ? 0 : -1}
                  onKeyDown={(e) => handleNavKeyDown(e, idx)}
                  onClick={() => setActiveSection(id)}
                  className={`flex h-[34px] flex-1 items-center justify-center gap-2.5 rounded-[9px] px-2.5 text-[13px] font-medium transition-[background-color,color,transform] duration-100 active:scale-[0.985] sm:flex-none sm:justify-start ${FOCUS_RING} ${
                    active
                      ? "bg-white/[0.09] text-[#F5F5F7] shadow-[inset_0_0.5px_0_rgba(255,255,255,0.08)]"
                      : "text-[#A1A1A6] hover:bg-white/[0.04] hover:text-[#F5F5F7]"
                  }`}
                >
                  <HugeiconsIcon icon={Icon}
                    className={`h-[15px] w-[15px] shrink-0 ${
                      active ? "text-sky-400" : "text-[#8E8E93]"
                    }`}
                    strokeWidth={1.6}
                  />
                  <span>{label}</span>
                </button>
              );
            })}
          </nav>

          {/* Compact live model status & history reset */}
          <div className="mt-auto hidden flex-col gap-3 border-t border-white/[0.06] p-3.5 sm:flex">
            <div className="space-y-1 px-1 py-1">
              <div
                className="truncate text-[11px] tracking-[0.01em] text-[#E5E5EA]"
                title={settings.active_model || selectedPreset.default_model}
              >
                {settings.active_model || selectedPreset.default_model}
              </div>
              <div className="inline-flex items-center gap-1.5 text-[11px] text-[#8E8E93]">
                <span
                  aria-hidden="true"
                  className={`h-1.5 w-1.5 rounded-full ${
                    isLocalProvider
                      ? "bg-sky-400"
                      : keyChecking
                        ? "bg-zinc-500"
                        : keySaved
                          ? "bg-emerald-400"
                          : "bg-amber-400/80"
                  }`}
                />
                <span>
                  {isLocalProvider
                    ? "Local model"
                    : keyChecking
                      ? "Checking key..."
                      : keySaved
                        ? "Key saved"
                        : "API key needed"}
                </span>
              </div>
            </div>

            <div className="flex items-center justify-between gap-2 px-1">
              <button
                type="button"
                disabled={resetting}
                onClick={() => void handleResetHistory()}
                className={`inline-flex items-center gap-1.5 rounded-md py-0.5 text-xs text-[#8E8E93] transition-colors hover:text-[#F5F5F7] disabled:opacity-40 ${FOCUS_RING}`}
              >
                {resetting && <HugeiconsIcon icon={Loading03Icon} className="h-3.5 w-3.5 animate-spin" strokeWidth={1.6} />}
                Reset history
              </button>
              {resetFeedback && (
                <span
                  role="status"
                  className="truncate text-[11px] text-[#A1A1A6]"
                  title={resetFeedback}
                >
                  {resetFeedback}
                </span>
              )}
            </div>
          </div>
        </aside>

        {/* Right detail pane */}
        <div className="flex min-h-0 min-w-0 flex-1 flex-col bg-[#0E0E10]">
          <main className="openfall-scroll flex-1 overflow-y-auto px-6 pt-6 pb-8 [scrollbar-gutter:stable]">
            <div className="mx-auto w-full max-w-[600px]">
              {/* Models tab panel */}
              {activeSection === "models" && (
                <section
                  id="settings-panel-models"
                  role="tabpanel"
                  aria-labelledby="settings-tab-models"
                  className="animate-fade-in-up space-y-4"
                >
                  <header className="px-0.5">
                    <h1 className="text-[21px] leading-[1.25] font-semibold tracking-[-0.035em] text-[#F5F5F7]">
                      Models
                    </h1>
                    <p className="mt-1 text-[13px] leading-[1.45] text-[#8E8E93]">
                      API keys stay on this device in Windows Credential Manager.
                    </p>
                  </header>

                  {/* Grouped Card A: Provider preset radiogroup */}
                  <div
                    role="radiogroup"
                    aria-label="Providers"
                    className="divide-y divide-white/[0.06] overflow-hidden rounded-[14px] border border-white/[0.07] bg-[#151517]"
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
                            if (
                              !["ArrowDown", "ArrowRight", "ArrowUp", "ArrowLeft", "Home", "End"].includes(
                                event.key
                              )
                            )
                              return;
                            event.preventDefault();
                            const radios = Array.from(
                              event.currentTarget.parentElement!.querySelectorAll<HTMLButtonElement>(
                                "button:enabled"
                              )
                            );
                            if (radios.length === 0) return;
                            let next: HTMLButtonElement;
                            if (event.key === "Home") {
                              next = radios[0];
                            } else if (event.key === "End") {
                              next = radios[radios.length - 1];
                            } else {
                              const direction = ["ArrowDown", "ArrowRight"].includes(event.key)
                                ? 1
                                : -1;
                              next =
                                radios[
                                  (radios.indexOf(event.currentTarget) + direction + radios.length) %
                                    radios.length
                                ];
                            }
                            next.focus();
                            next.click();
                          }}
                          aria-checked={selected}
                          onClick={() => !selected && handleSelectPreset(preset)}
                          className={`flex w-full items-center gap-3 px-4 py-2.5 text-left transition-[background-color,transform] duration-100 active:scale-[0.995] disabled:opacity-50 ${FOCUS_RING} ${
                            selected ? "bg-white/[0.045]" : "hover:bg-white/[0.025]"
                          }`}
                        >
                          <span
                            aria-hidden="true"
                            className={`flex h-4 w-4 shrink-0 items-center justify-center rounded-full transition-colors duration-150 ${
                              selected
                                ? "bg-sky-400 text-[#0E0E10]"
                                : "border border-white/20 bg-transparent"
                            }`}
                          >
                            {selected && <HugeiconsIcon icon={Tick02Icon} className="h-3 w-3" strokeWidth={2.5} />}
                          </span>

                          <span className="min-w-0 flex-1 text-[13px] font-medium tracking-[-0.01em] text-[#F5F5F7] [overflow-wrap:anywhere]">
                            {preset.name}
                            <span className="sr-only">. {preset.notes}</span>
                          </span>
                          <span className="shrink-0 text-[11px] text-[#A1A1A6]">
                            {preset.supports_vision ? preset.tier_badge : "Voice only"}
                          </span>
                        </button>
                      );
                    })}
                  </div>

                  <p className="px-1 text-xs leading-5 text-[#A1A1A6]" aria-live="polite">
                    {selectedPreset.notes}
                  </p>

                  {/* Grouped Card B: Model & API Key */}
                  <div className="divide-y divide-white/[0.06] rounded-[14px] border border-white/[0.07] bg-[#151517]">
                    {/* Row 1: Model ID & Base URL */}
                    <div className={`grid gap-3 p-4 ${selectedPreset.id === "custom-openai" ? "sm:grid-cols-2" : "grid-cols-1"}`}>
                      <div className="min-w-0 space-y-1.5">
                        <label
                          htmlFor="openfall-model"
                          className="block text-xs font-medium text-[#A1A1A6]"
                        >
                          Model
                        </label>
                        <ModelPicker
                          id="openfall-model"
                          value={settings.active_model}
                          placeholder={selectedPreset.default_model}
                          disabled={connTest.status === "testing"}
                          models={availableModels}
                          loading={modelsLoading}
                          error={modelsError}
                          onChange={(modelId) => {
                            setSettings((prev) => ({ ...prev, active_model: modelId }));
                            resetConnTest();
                            setDirty(true);
                            setSaveFeedback(null);
                          }}
                          onRefresh={() => {
                            if (customUrlInvalid) {
                              setModelsError("Use a full http:// or https:// URL");
                              return;
                            }
                            if (editingEndpoint) {
                              setEditingEndpoint(false);
                              return;
                            }
                            void loadModels(settings.active_provider_id, customUrlTrimmed || null);
                          }}
                        />
                      </div>

                      {selectedPreset.id === "custom-openai" && (
                        <div className="space-y-1.5">
                          <label
                            htmlFor="openfall-base-url"
                            className="block text-xs font-medium text-[#A1A1A6]"
                          >
                            Custom base URL <span className="text-[#8E8E93]">(optional)</span>
                          </label>
                          <input
                            id="openfall-base-url"
                            disabled={connTest.status === "testing"}
                            type="url"
                            spellCheck={false}
                            autoComplete="off"
                            aria-invalid={customUrlInvalid || undefined}
                            value={settings.custom_base_url ?? ""}
                            onChange={(e) => {
                              const val = e.target.value;
                              setEditingEndpoint(true);
                              setSettings((prev) => ({
                                ...prev,
                                custom_base_url: val.length > 0 ? val : null,
                              }));
                              resetConnTest();
                              setDirty(true);
                              setSaveFeedback(null);
                            }}
                            placeholder={selectedPreset.base_url}
                            className={`h-9 w-full rounded-[9px] border bg-[#0B0B0D] px-3 text-xs text-[#F5F5F7] placeholder-[#6E6E73] outline-none transition-colors disabled:cursor-not-allowed disabled:opacity-60 ${
                              customUrlInvalid
                                ? "border-rose-400/50 focus:border-rose-400"
                                : "border-white/[0.08] focus:border-white/25"
                            }`}
                          />
                          {customUrlInvalid && (
                            <p role="alert" className="text-[11px] text-rose-400">
                              Use a full http:// or https:// URL
                            </p>
                          )}
                          {editingEndpoint && !customUrlInvalid && (
                            <p className="text-[11px] text-[#A1A1A6]">
                              Refresh models or save settings to load models from this URL.
                            </p>
                          )}
                        </div>
                      )}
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
                            keyChecking
                              ? "text-[#8E8E93]"
                              : keySaved
                                ? "text-emerald-400"
                                : "text-[#8E8E93]"
                          }`}
                        >
                          <span
                            aria-hidden="true"
                            className={`h-1.5 w-1.5 rounded-full ${
                              keyChecking
                                ? "bg-zinc-500"
                                : keySaved
                                  ? "bg-emerald-400"
                                  : "bg-zinc-600"
                            }`}
                          />
                          {keyChecking ? "Checking..." : keySaved ? "Key saved" : "Not set"}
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
                          spellCheck={false}
                          value={apiKeyInput}
                          onChange={(e) => {
                            setApiKeyInput(e.target.value);
                            setKeyFeedback(null);
                            resetConnTest();
                          }}
                          placeholder={
                            isLocalProvider
                              ? "Optional for local Ollama"
                              : keySaved
                                ? "Enter a new key to replace"
                                : "Paste API key"
                          }
                          className="h-9 min-w-0 flex-1 rounded-[9px] border border-white/[0.08] bg-[#0B0B0D] px-3 text-xs text-[#F5F5F7] placeholder-[#6E6E73] outline-none transition-colors focus:border-white/25 disabled:cursor-not-allowed disabled:opacity-60"
                        />

                        <button
                          type="button"
                          disabled={keyBusy || connTest.status === "testing" || !apiKeyInput.trim()}
                          onClick={() => void handleSaveKey()}
                          className={`flex h-9 shrink-0 items-center gap-1.5 rounded-[9px] border border-white/[0.08] bg-[#1F1F24] px-3 text-xs font-medium text-[#F5F5F7] transition-[background-color,transform] duration-100 hover:bg-[#27272C] active:scale-[0.97] disabled:opacity-40 ${FOCUS_RING}`}
                        >
                          {keyBusy && (
                            <HugeiconsIcon icon={Loading03Icon} className="h-3.5 w-3.5 animate-spin" strokeWidth={1.6} />
                          )}
                          Save key
                        </button>

                        {keySaved && (
                          <button
                            type="button"
                            disabled={keyBusy || connTest.status === "testing"}
                            onClick={() => void handleDeleteKey()}
                            aria-label="Delete saved key"
                            title="Delete saved key"
                            className={`flex h-9 shrink-0 items-center gap-1.5 rounded-[9px] border border-white/[0.08] bg-transparent px-3 text-xs text-rose-400 transition-[color,background-color,border-color,transform] duration-100 hover:border-rose-400/30 hover:bg-rose-400/10 active:scale-[0.97] disabled:opacity-40 ${FOCUS_RING}`}
                          >
                            <HugeiconsIcon icon={Delete02Icon} className="h-3.5 w-3.5" strokeWidth={1.6} />
                            Delete
                          </button>
                        )}
                      </div>

                      {keyFeedback && (
                        <div
                          role={keyFeedback.kind === "error" ? "alert" : "status"}
                          className={`flex items-start justify-between gap-2 text-xs ${
                            keyFeedback.kind === "ok" ? "text-emerald-400" : "text-rose-400"
                          }`}
                        >
                          <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">
                            {keyFeedback.text}
                          </span>
                          {keyFeedback.kind === "error" && (
                            <button
                              type="button"
                              aria-label="Dismiss key error"
                              onClick={() => setKeyFeedback(null)}
                              className={`shrink-0 rounded p-0.5 text-rose-300/70 transition-colors hover:bg-white/[0.06] hover:text-rose-100 ${FOCUS_RING}`}
                            >
                              <HugeiconsIcon icon={Cancel01Icon} className="h-3.5 w-3.5" strokeWidth={1.6} />
                            </button>
                          )}
                        </div>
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
                          keyBusy ||
                          !selectedPreset.supports_vision ||
                          connTest.status === "testing"
                        }
                        onClick={() => void handleTestConnection()}
                        className={`flex h-8 min-w-[132px] shrink-0 items-center justify-center gap-1.5 rounded-[9px] border border-white/[0.08] bg-[#1F1F24] px-3 text-xs font-medium text-[#F5F5F7] transition-[background-color,transform] duration-100 hover:bg-[#27272C] active:scale-[0.97] disabled:opacity-50 ${FOCUS_RING}`}
                      >
                        {connTest.status === "testing" && (
                          <HugeiconsIcon icon={Loading03Icon}
                            className="h-3.5 w-3.5 animate-spin text-sky-400"
                            strokeWidth={1.6}
                          />
                        )}
                        Test connection
                      </button>

                      {!selectedPreset.supports_vision && (
                        <p className="min-w-0 flex-1 text-xs text-[#A1A1A6]">
                          Save this key for voice input, then select a vision provider for desktop
                          tasks.
                        </p>
                      )}
                      {connTest.status === "ok" && (
                        <p className="min-w-0 flex-1 break-words text-xs text-emerald-400">
                          {connTest.message}
                          {connTest.latencyMs !== null && (
                            <span className="ml-2 text-[11px] tabular-nums text-[#8E8E93]">
                              {connTest.latencyMs}ms
                            </span>
                          )}
                        </p>
                      )}

                      {connTest.status === "error" && (
                        <div role="alert" className="flex min-w-0 flex-1 items-start gap-2">
                          <p className="min-w-0 flex-1 break-words text-xs text-rose-400">
                            {connTest.message}
                            {connTest.latencyMs !== null && (
                              <span className="ml-2 text-[11px] tabular-nums text-[#8E8E93]">
                                {connTest.latencyMs}ms
                              </span>
                            )}
                          </p>
                          <button
                            type="button"
                            aria-label="Dismiss connection error"
                            onClick={resetConnTest}
                            className={`shrink-0 rounded p-0.5 text-rose-300/70 transition-colors hover:bg-white/[0.06] hover:text-rose-100 ${FOCUS_RING}`}
                          >
                            <HugeiconsIcon icon={Cancel01Icon} className="h-3.5 w-3.5" strokeWidth={1.6} />
                          </button>
                        </div>
                      )}
                    </div>
                  </div>
                </section>
              )}

              {/* Voice tab panel */}
              {activeSection === "voice" && (
                <section
                  id="settings-panel-voice"
                  role="tabpanel"
                  aria-labelledby="settings-tab-voice"
                  className="animate-fade-in-up space-y-4"
                >
                  <header className="px-0.5">
                    <h1 className="text-[21px] leading-[1.25] font-semibold tracking-[-0.035em] text-[#F5F5F7]">
                      Voice
                    </h1>
                    <p className="mt-1 text-[13px] leading-[1.45] text-[#8E8E93]">
                      Choose hands-free Live Voice or classic Push to Talk.
                    </p>
                  </header>

                  <div className="divide-y divide-white/[0.06] overflow-hidden rounded-[14px] border border-white/[0.07] bg-[#151517]">
                    <div className="space-y-2.5 px-4 py-3.5">
                      <div>
                        <div className="text-[13px] font-medium text-[#F5F5F7]">
                          Voice mode
                        </div>
                        <p className="mt-0.5 text-xs text-[#8E8E93]">
                          Controls what happens when you click the mic or press the voice shortcut
                        </p>
                      </div>
                      <div role="radiogroup" aria-label="Voice mode" className="grid gap-2 sm:grid-cols-2">
                        {(
                          [
                            {
                              id: "live",
                              label: "Live Voice",
                              badge: "Default",
                              desc: "Click once and speak naturally. Starts acting immediately and keeps listening for corrections or stop.",
                            },
                            {
                              id: "push_to_talk",
                              label: "Push to Talk",
                              badge: "Optional",
                              desc: "Record manually with the mic button or shortcut; transcribes into the command bar when stopped.",
                            },
                          ] as const
                        ).map((opt) => {
                          const selected = (settings.voice_mode ?? "live") === opt.id;
                          return (
                            <button
                              key={opt.id}
                              type="button"
                              role="radio"
                              aria-checked={selected}
                              onClick={() => {
                                setSettings((prev) => ({ ...prev, voice_mode: opt.id }));
                                setDirty(true);
                                setSaveFeedback(null);
                              }}
                              className={`flex flex-col items-start rounded-[10px] border px-3 py-2.5 text-left transition-colors ${FOCUS_RING} ${
                                selected
                                  ? "border-sky-400/45 bg-sky-400/[0.07]"
                                  : "border-white/[0.08] bg-[#0E0E10] hover:border-white/[0.16]"
                              }`}
                            >
                              <div className="flex w-full items-center justify-between gap-2">
                                <span className="flex items-center gap-2 text-[13px] font-medium text-[#F5F5F7]">
                                  <span
                                    className={`h-2 w-2 rounded-full ${
                                      selected ? "bg-sky-400" : "bg-white/20"
                                    }`}
                                  />
                                  {opt.label}
                                </span>
                                <span
                                  className={`rounded-md px-1.5 py-0.5 text-[10px] font-medium ${
                                    selected
                                      ? "bg-sky-400/15 text-sky-300"
                                      : "bg-white/[0.06] text-[#8E8E93]"
                                  }`}
                                >
                                  {opt.badge}
                                </span>
                              </div>
                              <p className="mt-1.5 text-[11px] leading-relaxed text-[#8E8E93]">
                                {opt.desc}
                              </p>
                            </button>
                          );
                        })}
                      </div>
                    </div>

                    <div className="flex flex-wrap items-center justify-between gap-4 px-4 py-3.5">
                      <div className="min-w-0">
                        <label
                          htmlFor="openfall-stt"
                          className="block text-[13px] font-medium text-[#F5F5F7]"
                        >
                          Speech-to-text provider
                        </label>
                        <p className="mt-0.5 text-xs text-[#8E8E93]">
                          Transcribes spoken commands and live corrections
                        </p>
                      </div>
                      <div className="w-full sm:w-60">
                        <select
                          id="openfall-stt"
                          value={settings.stt_provider_id}
                          onChange={(e) => {
                            setSettings((prev) => ({ ...prev, stt_provider_id: e.target.value }));
                            setDirty(true);
                            setSaveFeedback(null);
                          }}
                          className={`h-9 w-full cursor-pointer rounded-[9px] border border-white/[0.08] bg-[#0B0B0D] px-3 py-2 text-xs text-[#F5F5F7] outline-none transition-colors focus:border-white/25 ${FOCUS_RING}`}
                        >
                          {STT_OPTIONS.map((opt) => (
                            <option
                              key={opt.id}
                              value={opt.id}
                              className="bg-[#151517] text-[#F5F5F7]"
                            >
                              {opt.label}
                            </option>
                          ))}
                        </select>
                      </div>
                    </div>

                    <div className="flex items-center justify-between gap-4 px-4 py-3.5">
                      <div>
                        <div className="text-[13px] font-medium text-[#F5F5F7]">
                          Voice shortcut
                        </div>
                        <p className="mt-0.5 text-xs text-[#8E8E93]">
                          {(settings.voice_mode ?? "live") === "live"
                            ? "Starts or ends Live Voice session"
                            : "Push-to-talk global toggle"}
                        </p>
                      </div>
                      <div className="flex shrink-0 items-center gap-1.5">
                        {hotkeyParts.map((part, idx) => (
                          <span key={`${part}-${idx}`} className="inline-flex items-center gap-1.5">
                            {idx > 0 && <span className="text-xs text-[#8E8E93]">+</span>}
                            <kbd className="rounded-[6px] border border-white/[0.12] bg-[#0B0B0D] px-2 py-1 text-[11px] text-[#F5F5F7] shadow-[inset_0_-1px_0_rgba(255,255,255,0.06)]">
                              {part}
                            </kbd>
                          </span>
                        ))}
                      </div>
                    </div>
                  </div>

                  <div className="flex flex-wrap items-center justify-between gap-3 rounded-[12px] border border-white/[0.06] bg-[#141416] px-4 py-3 text-xs leading-relaxed text-[#8E8E93]">
                    <span>
                      Voice transcription uses the matching provider key stored in Models.
                    </span>
                    <button
                      type="button"
                      onClick={() => setActiveSection("models")}
                      className={`shrink-0 font-medium text-sky-400 transition-colors hover:text-sky-300 ${FOCUS_RING}`}
                    >
                      Configure API key
                    </button>
                  </div>
                </section>
              )}

              {/* Safety tab panel */}
              {activeSection === "safety" && (
                <section
                  id="settings-panel-safety"
                  role="tabpanel"
                  aria-labelledby="settings-tab-safety"
                  className="animate-fade-in-up space-y-4"
                >
                  <header className="px-0.5">
                    <h1 className="text-[21px] leading-[1.25] font-semibold tracking-[-0.035em] text-[#F5F5F7]">
                      Safety
                    </h1>
                    <p className="mt-1 text-[13px] leading-[1.45] text-[#8E8E93]">
                      Guardrails, motion speed, and privacy protections.
                    </p>
                  </header>

                  <div className="divide-y divide-white/[0.06] overflow-hidden rounded-[14px] border border-white/[0.07] bg-[#151517]">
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
                        className={`relative h-6 w-[42px] shrink-0 rounded-full p-0.5 transition-colors duration-150 active:scale-[0.96] ${FOCUS_RING} ${
                          settings.confirm_high_risk ? "bg-sky-400" : "bg-white/[0.15]"
                        }`}
                      >
                        <span
                          className={`block h-5 w-5 rounded-full bg-white shadow-[0_1px_2px_rgba(0,0,0,0.4)] transition-transform duration-150 [transition-timing-function:var(--of-settle)] ${
                            settings.confirm_high_risk ? "translate-x-[18px]" : "translate-x-0"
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
                          Agent cursor speed
                        </label>
                        <p className="mt-0.5 text-xs text-[#8E8E93]">
                          How fast OpenFall’s cursor moves between actions
                        </p>
                      </div>
                      <div className="flex items-center gap-3">
                        <input
                          id="openfall-mouse-speed"
                          type="range"
                          min={10}
                          max={100}
                          value={settings.mouse_speed_percent}
                          style={{ "--range-pct": rangePct } as CSSProperties}
                          onChange={(e) => {
                            setSettings((prev) => ({
                              ...prev,
                              mouse_speed_percent: Number(e.target.value),
                            }));
                            setDirty(true);
                            setSaveFeedback(null);
                          }}
                          className="openfall-range w-36"
                        />
                        <span className="w-10 text-right text-xs tabular-nums text-[#F5F5F7]">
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
                        value={maxStepsDraft}
                        onChange={(e) => {
                          const raw = e.target.value;
                          setMaxStepsDraft(raw);
                          const parsed = Number(raw);
                          if (raw.trim() !== "" && Number.isFinite(parsed)) {
                            setSettings((prev) => ({ ...prev, max_steps: parsed }));
                          }
                          setDirty(true);
                          setSaveFeedback(null);
                        }}
                        onBlur={() => {
                          const parsed = Number(maxStepsDraft);
                          const clamped = Number.isFinite(parsed) && maxStepsDraft.trim() !== ""
                            ? Math.max(1, Math.min(200, Math.round(parsed)))
                            : DEFAULT_SETTINGS.max_steps;
                          setMaxStepsDraft(String(clamped));
                          setSettings((prev) => ({ ...prev, max_steps: clamped }));
                        }}
                        className="openfall-number h-9 w-24 shrink-0 rounded-[9px] border border-white/[0.08] bg-[#0B0B0D] px-3 text-right text-xs tabular-nums text-[#F5F5F7] outline-none transition-colors focus:border-white/25"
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
                          aria-label="New blocked window keyword"
                          value={newKeyword}
                          onChange={(e) => {
                            setNewKeyword(e.target.value);
                            if (keywordFeedback) setKeywordFeedback(null);
                          }}
                          onKeyDown={handleKeywordKeyDown}
                          placeholder="Add keyword, e.g. 1Password or PayPal"
                          className="h-9 min-w-0 flex-1 rounded-[9px] border border-white/[0.08] bg-[#0B0B0D] px-3 text-xs text-[#F5F5F7] placeholder-[#6E6E73] outline-none transition-colors focus:border-white/25"
                        />
                        <button
                          type="button"
                          onClick={handleAddKeyword}
                          disabled={!newKeyword.trim()}
                          className={`flex h-9 shrink-0 items-center gap-1 rounded-[9px] border border-white/[0.08] bg-[#1F1F24] px-3 text-xs font-medium text-[#F5F5F7] transition-[background-color,transform] duration-100 hover:bg-[#27272C] active:scale-[0.97] disabled:opacity-40 ${FOCUS_RING}`}
                        >
                          <HugeiconsIcon icon={PlusSignIcon} className="h-3.5 w-3.5" strokeWidth={1.6} />
                          Add
                        </button>
                      </div>

                      {keywordFeedback && (
                        <p role="status" className="text-xs text-amber-400">
                          {keywordFeedback}
                        </p>
                      )}

                      {settings.blocked_window_keywords.length === 0 ? (
                        <p className="text-xs text-[#7C7C82]">
                          No custom keywords added yet.
                        </p>
                      ) : (
                        <div className="flex flex-wrap gap-1.5">
                          {settings.blocked_window_keywords.map((kw) => (
                            <span
                              key={kw}
                              className="inline-flex max-w-full items-center gap-1 rounded-lg border border-white/[0.08] bg-[#0B0B0D] py-1 pl-2.5 pr-1.5 text-xs text-[#E5E5EA]"
                            >
                              <span className="min-w-0 [overflow-wrap:anywhere]">{kw}</span>
                              <button
                                type="button"
                                onClick={() => handleRemoveKeyword(kw)}
                                aria-label={`Remove ${kw}`}
                                className={`rounded p-0.5 text-[#8E8E93] transition-colors hover:bg-[#1F1F24] hover:text-[#F5F5F7] ${FOCUS_RING}`}
                              >
                                <HugeiconsIcon icon={Cancel01Icon} className="h-3 w-3" strokeWidth={1.6} />
                              </button>
                            </span>
                          ))}
                        </div>
                      )}
                    </div>
                  </div>

                  <p className="rounded-[12px] border border-white/[0.06] bg-[#141416] px-4 py-3 text-xs text-[#A1A1A6]">
                    Press{" "}
                    <kbd className="rounded-[5px] border border-white/[0.12] bg-[#0B0B0D] px-1.5 py-0.5 text-[11px] text-[#F5F5F7] shadow-[inset_0_-1px_0_rgba(255,255,255,0.06)]">
                      Esc
                    </kbd>{" "}
                    twice within{" "}
                    <span className="tabular-nums text-[#F5F5F7]">
                      {settings.double_esc_window_ms}ms
                    </span>{" "}
                    or move your mouse at any time to pause immediately.
                  </p>
                </section>
              )}
            </div>
          </main>

          {/* Bottom action bar */}
          <footer className="shrink-0 border-t border-white/[0.06] bg-[#0E0E10] px-6 py-3">
            <div className="mx-auto flex w-full max-w-[600px] items-center justify-between gap-3 [overflow-wrap:anywhere]">
              <div className="flex min-w-0 items-center gap-3">
                <button
                  type="button"
                  disabled={resetting}
                  onClick={() => void handleResetHistory()}
                  className={`inline-flex items-center gap-1.5 rounded-md py-0.5 text-xs text-[#8E8E93] transition-colors hover:text-[#F5F5F7] disabled:opacity-40 sm:hidden ${FOCUS_RING}`}
                >
                  {resetting && (
                    <HugeiconsIcon icon={Loading03Icon} className="h-3.5 w-3.5 animate-spin" strokeWidth={1.6} />
                  )}
                  Reset history
                </button>

                {dirty && !saveFeedback && (
                  <span className="inline-flex items-center gap-1.5 text-xs text-amber-400">
                    <span aria-hidden="true" className="h-1.5 w-1.5 rounded-full bg-amber-400" />
                    Unsaved changes
                  </span>
                )}
                {saveFeedback && (
                  <div
                    role={saveFeedback.kind === "error" ? "alert" : "status"}
                    className={`inline-flex min-w-0 items-center gap-1.5 text-xs ${
                      saveFeedback.kind === "ok" ? "text-emerald-400" : "text-rose-400"
                    }`}
                  >
                    {saveFeedback.kind === "ok" && (
                      <HugeiconsIcon icon={Tick02Icon} className="h-3.5 w-3.5 shrink-0" strokeWidth={2} />
                    )}
                    <span className="min-w-0 [overflow-wrap:anywhere]">{saveFeedback.text}</span>
                    {saveFeedback.kind === "error" && (
                      <button
                        type="button"
                        aria-label="Dismiss save error"
                        onClick={() => setSaveFeedback(null)}
                        className={`shrink-0 rounded p-0.5 text-rose-300/70 transition-colors hover:bg-white/[0.06] hover:text-rose-100 ${FOCUS_RING}`}
                      >
                        <HugeiconsIcon icon={Cancel01Icon} className="h-3.5 w-3.5" strokeWidth={1.6} />
                      </button>
                    )}
                  </div>
                )}
                {!dirty && !saveFeedback && (
                  <span className="hidden text-xs text-[#7C7C82] sm:inline">
                    All changes saved
                  </span>
                )}
              </div>

              <button
                type="submit"
                disabled={saving}
                className={`flex h-8 shrink-0 items-center gap-1.5 rounded-[9px] bg-[#F5F5F7] px-4 text-xs font-medium text-[#0E0E10] shadow-[inset_0_0.5px_0_rgba(255,255,255,0.65)] transition-[background-color,transform] duration-100 hover:bg-white active:scale-[0.97] disabled:opacity-50 ${FOCUS_RING}`}
              >
                {saving && <HugeiconsIcon icon={Loading03Icon} className="h-3.5 w-3.5 animate-spin" strokeWidth={1.6} />}
                Save settings
              </button>
            </div>
          </footer>
        </div>
      </form>
    </div>
  );
}
