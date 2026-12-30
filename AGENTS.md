# AGENTS.md — OpenFall

Open-source, free, BYOK Windows computer-use alternative to OpenAI Skydive.
Stack: **Tauri v2** (Rust in `src-tauri/` + React 19 / TypeScript / Tailwind v4 / Zustand in `src/`).

## Commands
- `pnpm dev` — Vite dev server on `http://localhost:1421` (`1420` avoided)
- `pnpm tauri dev` — run the full desktop app (watches `src-tauri/` and `src/`)
- `pnpm build` — TypeScript check + Vite production bundle (`tsc && vite build`)
- `cargo test --manifest-path src-tauri/Cargo.toml` — unit + integration tests (`tests/agent_integration.rs`)
- `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets` — must pass with **0 warnings, 0 errors**

## Architecture & Module Map
- **`src-tauri/src/lib.rs`** — Tauri setup, system tray, `Ctrl+Space` Push-to-Talk toggle, `WindowsAgentEnv`, shared persistent `AppState.live_provider`, and 18 IPC commands (`list_provider_presets`, `get_agent_status`, `get_settings`, `save_settings`, `save_api_key`, `has_api_key`, `delete_api_key`, `test_provider_connection`, `start_task`, `pause_task`, `resume_task`, `stop_task`, `respond_confirmation`, `start_voice_recording`, `stop_voice_recording`, `open_settings_window`, `reset_agent_history`, `resize_pill`).
- **`src-tauri/src/capture/`** — `PerMonitorV2` DPI awareness (`ensure_dpi_aware`), Win32 GDI `BitBlt` capture with RAII guards (`win32.rs`), frame diffing, resize (`1024px`, JPEG `Q68`), and Set-of-Mark annotation (`annotate.rs`: numbered boxes, amber taskbar boxes, `100..900` edge ruler, red `+` cursor crosshair).
- **`src-tauri/src/uia/`** — Windows `UIAutomation` walker for foreground window (skipping OpenFall's own windows) + Taskbar (`Shell_TrayWnd`), filtered and deduplicated via `filter_and_dedup_elements`.
- **`src-tauri/src/input/`** — `SendInput` absolute mouse motion (`MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE` so `LLMHF_INJECTED` distinguishes agent moves from human takeover), Unicode typing (`KEYEVENTF_UNICODE`), hotkeys, safe `open_app` (real install path lookup + `cmd /C start` `CREATE_NO_WINDOW` fallback; never `explorer.exe chrome.exe`), and `open_url` (`http://`/`https://` only).
- **`src-tauri/src/agent/`** — `AgentAction` enum (15 actions including `TypeText { text, press_enter }`, `OpenApp`, `OpenUrl`), `LoopDetector`, and `AgentOrchestrator` (`RunningGuard` prevents concurrent tasks; retries up to 2 recoverable parse/stale-ID errors).
- **`src-tauri/src/providers/`** — `VisionProvider` trait, `OpenAiCompatProvider`, `GeminiNativeProvider` (`temperature: 0.0`), `GeminiLiveProvider` (persistent `BidiGenerateContent` WebSocket with `AUDIO` + `outputAudioTranscription` + 15 `functionDeclarations`, in-session nudge to protect the 20 RPD free-tier quota, automatic fallback to `gemini-2.5-flash` on quota `code 1011`), and `prompts.rs`.
- **`src-tauri/src/safety/`** — `DoubleEscDetector`, `WH_KEYBOARD_LL` / `WH_MOUSE_LL` watchdog (`hooks.rs`), high-risk confirmation check (`is_high_risk_action`), and sensitive-window privacy blocklist (`privacy.rs`, zeroes frame buffers before drop).
- **`src-tauri/src/audio/`** — `cpal` mic recorder (16 kHz mono WAV), Groq/OpenAI Whisper + Gemini Flash audio STT, `VoiceController`, and `classify_voice_intent`.
- **`src-tauri/src/storage/`** — Atomic `SettingsStore` JSON + `KeyVault` (`keyring` v3 with `windows-native` feature — Windows Credential Manager).
- **`src/`** — `PillWindow.tsx` (matte `52px` floating bar, `ResizeObserver` synced to `resize_pill`), `OverlayWindow.tsx` (click-through perimeter hairline + DPI-scaled ripples), `SettingsWindow.tsx` (BYOK radio list, auto-save on test, focus re-sync), `ConfirmModal.tsx`, `TraceDrawer.tsx`, `agentStore.ts` (Zustand), `lib/tauri.ts`, `lib/types.ts`.

## Hard Invariants & Conventions
- **Never log or expose API keys.** Keep `x-goog-api-key` / bearer headers, call `.without_url()` on `reqwest` errors, redact echoed keys in error bodies, and keep `keyring = { version = "3", features = ["windows-native"] }`.
- **Keep `set_content_protected(true)` and `set_ignore_cursor_events(true)` on `overlay`.** Keep `contentProtected: false` on `pill` so the floating bar remains visible in user screenshots.
- **Settings window hides on close** (`api.prevent_close()`) instead of destroying the window.
- **UI style:** Calm matte graphite (`#0E0E10` canvas, `#151517` surface, `1px` `border-white/[0.08]` hairlines, off-white primary buttons, single `sky-400` accent for active states/click rings). No glows, gradients, or heavy shadows; sentence case, `tabular-nums`, 4px grid.
- **Knowledge graph:** If `graphify-out/graph.json` exists, query it before broad raw-file exploration (`graphify query` / `path` / `explain`). Update it after large architectural changes.
- **Before finishing edits:** run `pnpm build`, `cargo test --manifest-path src-tauri/Cargo.toml`, and `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets`. Keep changes minimal and avoid new dependencies.
- **Git workflow:** After verification passes, always commit and push changes to `origin/main`.
