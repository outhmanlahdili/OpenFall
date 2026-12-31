# 12 — Rebuild Strategy & Phase 1–6 Implementation Plan

> **Baseline:** OpenFall [`e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9`](https://github.com/outhmanlahdili/OpenFall/tree/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9) (tag `baseline-pre-nextgen`)
> **Reference:** Freefall v0.6.0 [`fa158a33c32015ba89e0bc81e23e38678ca09824`](https://github.com/walidboulanouar/freefall/tree/fa158a33c32015ba89e0bc81e23e38678ca09824) (MIT)
> **License rule:** Every Freefall-inspired capability adopted below is a **clean Rust/TypeScript re-implementation** inside OpenFall's existing Tauri v2 codebase (Apache-2.0, compatible with Freefall's MIT `LICENSE`). No Python sidecar, no WebSocket protocol split, no new required dependencies beyond what is already in `src-tauri/Cargo.toml` (only existing crates + Win32 APIs already enabled in `windows` crate, or confirm minimal feature flags before adding any).

---

## 1. Strategic Decision

**Do NOT rewrite OpenFall or port Freefall's Python brain.**

Freefall's own Windows client (`clients/windows/`) is a headless CLI with no overlay, no voice, no GUI, and explicitly refuses `--mode drive` (`clients/core/src/runner.rs:78-80`). OpenFall already owns the stronger Windows desktop UX (matte floating pill, click-through overlay, `Ctrl+Space` voice, Windows Credential Manager BYOK, Gemini Live session caching, 167 passing tests).

Freefall's measured reliability jump (`25.5%` / 30 FD in v0.3.1 → `93.2%` / **1 strict FD** in v0.6.0) came from **deterministic OS verification, adaptive settling, strict safety boundaries, and prompt/KV-cache discipline** — every single one of which can be implemented cleanly and modularly inside `src-tauri/src/` in 6 disjoint phases.

---

## 2. Categorized Architectural Decisions

### Retain from OpenFall (DO NOT BREAK)
- **Single-process Tauri v2 + React 19 / TypeScript / Tailwind v4 / Zustand stack** (no Python runtime, no WS split, no owner-token handshake overhead).
- **Visual identity & window contracts:** Calm matte graphite UI (`#0E0E10` canvas, `#151517` surface, `1px border-white/[0.08]`, single `sky-400` accent), floating `PillWindow` (`contentProtected: false`, `tauri.conf.json:27`, `ResizeObserver` synced, `h-11` capsule inside `60px` padded window), click-through `OverlayWindow` (`contentProtected: true`, `tauri.conf.json:42`, `lib.rs:1112-1115`), `SettingsWindow` hide-on-close (`lib.rs:1117-1124`).
- **BYOK & credential hygiene:** `KeyVault` (`keyring` v3 `windows-native`), `HeaderValue::set_sensitive(true)`, `.without_url()`, `Policy::none()`, HTTPS enforcement on keyed remote endpoints, auto-save on Test Connection.
- **Core execution strengths:** `task_slot` launch guard, `RunningGuard` / `ActiveGuard` RAII cleanup, `std::thread::scope` parallel GDI + UIA observation, `PerMonitorV2` DPI awareness, `PillExclusion` RAII guard, `TASKBAR_CACHE` (10 s TTL), SoM boxes + `100..900` edge ruler + red `+` cursor crosshair, `ModifierGuard` / `MouseButtonGuard`, `Win+Up` maximize mapping, strict `open_url` allowlist (`http://`/`https://` + 15 `ms-settings:`), `resolve_chromium_profile_dir`, `ConfirmModal` `Cancel` `autoFocus`, `SiteSearch` fast path, `GeminiLiveProvider` persistent cache + zero-token Ping test + Flash cooldown fallback, `1×1` PNG vision probe, quota short-circuit.
- **Single-action-per-turn contract:** Safer than mid-stream multi-action execution; avoids partial mutations before risk checks and works reliably on free/small vision models.

### Adopt (clean Rust/TS re-implementation under MIT license terms)
- **`CUIAutomation8` + `IUIAutomation2` timeouts (`2000 ms`)** — mirrors Freefall `clients/windows/src/win/input.rs:546-556`.
- **`IUIAutomationTextPattern` readback (`GetText` + `GetSelection`) up to `65_536` UTF-16 units** — mirrors `clients/windows/src/win/input.rs:400-467` and `background.rs:21`.
- **40-ancestor fail-closed `is_password_or_under` check** and removing `UIA_ValueValuePropertyId` from `CacheRequest` — mirrors `clients/windows/src/uia.rs:47-50` and `win/input.rs:566-599`.
- **3-stage `ChangeGate`** (byte equality → `96×60` thumbnail MAD → `4×4` cell max diff + `4×48 px` caret-blink suppression + `changed_rect`) — mirrors `src/freefall/capture/gate.py:66-139`.
- **Adaptive `ActOrWait` settling** (churn-area tracking, spinner detection, quiet window, post-ack frame check) — mirrors `src/freefall/brain/settle.py:1-617`.
- **Bounded post-action `ReadbackVerifier`** (text, `_doubled` detection, toggle/value/focus-change readback, skipping password & confirmed destructive actions) — mirrors `src/freefall/brain/readback.py:1-583`.
- **Deterministic `DoneGate`** (no-effect, admits-failure summary, `results_only`, `retyped`, URL/title state checks) — mirrors `done_recheck.py`, `done_proof.py`, `done_state.py`.
- **`recover.py`-style dead-set + tailored `why_text()` feedback** inside `LoopDetector`.
- **Grapheme-cluster-atomic `SendInput` with `TYPE_GAP_MS = 15 ms` adaptive pacing**, pre-type user-modifier guard, inter-chunk abort/`ForegroundChanged` check, and `dwExtraInfo` `EVENT_TAG` stamping — mirrors `clients/windows/src/keys.rs:173-209, 256-360, 466-490` and `act/windows.py:210-222`.
- **`ACTIVE_LOST` fail-safe hook abort + atomic hook counters + 1 s bounded shutdown** — mirrors `clients/windows/src/hooks.rs:59-96`.
- **Visible password-manager window blackout by executable name (pre- & post-capture)** + `dialog_text()` propagation for modal buttons — mirrors `clients/core/src/privacy.rs:79-194, 371-407`.
- **In-memory typed-secret scrubber** for `Done.summary`, `Fail.reason`, `AskUser.question`, and logs — mirrors concept of `clients/core/src/typed.rs` & `typed_text.py`.
- **Gemini Live inline `clientContent.inlineData` frame transport on Turn 2+** + `x-goog-api-key` handshake header attempt — fixes the 0/4 vs 4/4 ordering bug documented in `gemini_live.py:718-726`.
- **Per-model thinking suppression** (`thinkingConfig` with HTTP-400 strip-and-retry, Ollama `think: false` / `reasoning_effort: "none"`, OpenRouter `reasoning: {enabled: false}` mandatory-reasoning retry) + `usage`/`cached_tokens` telemetry + `180–300 s` local timeout + optional `prompt_cache_key`.
- **`plain_note()`-style `sanitize_ui_text()` marker stripping** inside `<untrusted_ui>` fences.

### Rewrite
- **Risk classification & `AllowTask` (`src-tauri/src/safety/mod.rs`):** Replace single keyword list + blanket `allow_task_risk` boolean with typed `RiskClass` enum, UIA hit-test + `dialog_text()` for `ClickXy`, non-overridable hard-deny tier (caret/ZWSP normalized), and confirmation for shell launchers (`powershell`, `cmd`, `wt`).
- **System prompt consolidation (`prompts.rs` + `gemini_live.rs`):** Replace duplicated drifting `SYSTEM_PROMPT` (5,216 chars) and `LIVE_SYSTEM_PROMPT` (3,805 raw / 3,785 unescaped chars) with one `CORE_SYSTEM_PROMPT` (~2,596 chars / ~649 est. tokens) + thin REST/Live adapters + conditional Paint/Settings/Browser addenda.
- **Tauri security policy (`src-tauri/tauri.conf.json`, `src-tauri/capabilities/`):** Replace `"csp": null` and shared all-window capabilities with a strict WebView2 CSP and per-window least-privilege capabilities.

### Adapt
- **Editable control detection & `SetFocus()` fallback (`uia/win32.rs`):** Extend OpenFall's existing `FocusBinding` + `focused_text_input` to inspect `GetFocusedElement()` directly, include `Document`/`Group`/`Custom`/`Pane`, attach `RuntimeId`, and perform one bounded foreground-only `SetFocus()` recovery on wrapper clicks.
- **`LoopDetector` duplicate-submission guard:** Scope `submitted_texts` to `(hwnd, runtime_id, normalized_text)` instead of `(foreground_title_lower, normalized_text)`.
- **SoM annotator (`capture/annotate.rs`):** Replace hard-coded `t >= 930` taskbar heuristic with explicit `is_taskbar: bool` and add visual `[FOCUSED]` ring styling.
- **`SettingsStore::load()` (`storage/mod.rs`):** Preserve corrupt JSON as `.bak` and surface startup privacy warning rather than silently dropping `blocked_window_keywords`.

### Remove
- **Stringly-typed error recovery matching** (`is_recoverable_execution_error` 14-substring matcher and `"Failed to parse valid AgentAction JSON"` check in `orchestrator.rs`; replaced in Phase 4 with typed `ActionOutcome::NotRun`).
- **Blanket `allow_task_risk: bool`** (replaced by `BTreeSet<RiskClass>`).
- **`UIA_ValueValuePropertyId` from `IUIAutomationCacheRequest`** (password-boundary defect).
- **`Serialize` derive on `SttProvider`** (plaintext `api_key` footgun in `audio/stt.rs:30`).
- **Duplicated `LIVE_SYSTEM_PROMPT` prose** and repeated `ms-settings:` URIs in `open_app` tool declaration.
- **Full `observe_blocking()` capture loop inside `pending_web_launch`** (replace with lightweight title/HWND check).
- **Duplicate `DEFAULT_PRESETS` drift** in `src/lib/tauri.ts` (use IPC `list_provider_presets` as single source of truth; minimal fallback only for browser preview mode).
- **Redundant `Page::from_screen(before)` rebuild** and double 8 KB `prev_sample` clones.

### Independently Design
- **Unified `ActionOutcome` + `VerificationStatus` + `TaskState` types** connecting `WindowsAgentEnv`, `AgentOrchestrator`, `ReadbackVerifier`, `DoneGate`, `LoopDetector`, and `TraceDrawer` (with backward-compat `#[serde(default)]` `StepRecord` fields).
- **20-scenario deterministic evaluation suite & offline overhead benchmark** (`bench_agent_loop`) reporting **Measured / Mock / Not Run** strictly separately, plus prompt-injection, CSP, and Win32/Chrome fixture checks.
- **`CORE_SYSTEM_PROMPT` + `<untrusted_ui>` schema** tailored to OpenFall's SoM + ruler + single-action JSON/Live-tool contract and weak/free-tier VLMs.

---

## 3. Conflict Resolutions Across Verified Research Docs (01–10)

| Topic | Divergence across docs 01–10 | Architectural Resolution |
|---|---|---|
| **Prompt `Step History` cap** | `07` proposed shortening `15 → 10`; `08`/`13` rely on `provider_history()` cloning `15` (`provider_history_copies_only_the_visible_tail_without_truncating_the_trace`) | Keep `MAX_HISTORY_STEPS_IN_PROMPT = 15` as the clone cap so the regression invariant holds; render the last `10` rows in the prompt body + `launched=` summary in `TaskState` |
| **Outcome enum shape** | `02` proposed 5-variant `ActionOutcome`; `05` proposed 3-state typing result (`Verified`/`Unverified`/`Contradicted`) | Merge into one `ActionOutcome` enum whose `Ran` variant embeds `VerificationStatus { Verified, Unverified, Contradicted, NotApplicable }` — single contract across all layers |
| **Value char limit** | `05` needs `65_536` UTF-16 units for long-draft verification; `04`/`07` want `80` chars in prompts | Separate constants: `MAX_READBACK_CHARS = 65_536` (verification/readback only) vs `PROMPT_VALUE_CHARS = 80` (LLM serialization) |
| **`SetFocus()` vs non-intrusive focus** | `05` noted baseline never steals focus, yet recommended `SetFocus()` fallback | Allow **at most 1** `SetFocus()` only when `(hwnd, pid, start_time)` already matches foreground, target is verified non-password editable inside that window, and task is not paused/aborted |
| **Second `Decider` / `Escalation` model** | `02` showed optional `EscalationRouter` + `VerifyP`; `06` warned against doubling 20 RPD free-tier spend | **No mandatory second `Decider` or paid verifier call.** `DoneGate` runs deterministically in Rust (`$0`). Optional user-configured `fallback_provider_id` is strictly opt-in for quota failover |
| **SoM vs clean frames** | `04` noted Freefall sends clean frames while OpenFall sends SoM + rulers + crosshair | **Keep OpenFall's SoM + rulers + crosshair** (essential for free/small VLMs); fix `t >= 930` with `is_taskbar: bool` and add `[FOCUSED]` visual highlight |
| **Typing speed vs reliability** | Burst `64`-event `SendInput` vs `15 ms`/char pacing | Cluster-atomic `SendInput` with **adaptive pacing** (`15 ms` gap for `Document`/RichEdit/long drafts; small verified chunks with inter-chunk guards for short text) |
| **`LIVE_SYSTEM_PROMPT` char count** | `07` printed `3,807` chars; `#14` verifier measured **`3,805` raw / `3,785` unescaped** | Use **`3,805` raw / `3,785` unescaped** in `00` and `11` (docs `01`–`10` untouched) |
| **Multi-monitor / WGC / OCR** | `04`/`09` listed WGC + multi-monitor as P2/High | Explicitly **out-of-scope** for this rebuild pass (see Section 5) |

---

## 4. Concrete Phase 1–6 Implementation Plan (Disjoint File Ownership)

Each phase is designed so parallel agents own **strictly disjoint files** with clean interface contracts, passing `pnpm build`, `cargo test --manifest-path src-tauri/Cargo.toml`, and `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` at every phase gate.

```mermaid
flowchart LR
  P1["Phase 1: Core Types & UIA / Problem A"] --> P2["Phase 2: Input Pacing, Settle & ChangeGate"]
  P1 --> P3["Phase 3: Safety, Privacy, Hooks & CSP"]
  P2 --> P4["Phase 4: Readback, DoneGate, TaskState & LoopDetector"]
  P3 --> P4
  P4 --> P5["Phase 5: Providers, Gemini Live Fix & Unified Prompts"]
  P5 --> P6["Phase 6: Trace UI, 20-Scenario Eval, Docs & Graph"]
```

---

### Phase 1 — Shared Types, `CUIAutomation8`, `RuntimeId` & Problem A Core

**Disjoint file ownership:**
- `src-tauri/src/agent/types.rs` *(new)* + `src-tauri/src/agent/mod.rs`
- `src-tauri/src/uia/mod.rs`
- `src-tauri/src/uia/win32.rs`

**Exact Rust structs / traits / changes:**
1. **`src-tauri/src/agent/types.rs` (shared DTOs to break `providers/` ↔ `agent/` coupling):**
   ```rust
   #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
   pub enum VerificationStatus {
       Verified,
       Unverified,
       Contradicted,
       NotApplicable,
   }

   #[derive(Debug, Clone)]
   pub enum ActionOutcome {
       NotRun { reason: NotRunReason, message: String },
       Ran {
           cursor: Option<(i32, i32)>,
           verification: VerificationStatus,
           evidence: String,
           draft_before: Option<String>,
           draft_after: Option<String>,
           doubled_text: bool,
       },
       Refused { risk_class: RiskClass, message: String },
       Stopped { abort_reason: String },
   }

   #[derive(Debug, Clone, Copy, PartialEq, Eq)]
   pub enum NotRunReason {
       ParseError,
       ValidationError,
       StaleTarget,
       ForegroundChanged,
       UnsafeTarget,
       NoVerifiedSubmitTarget,
       UserModifierHeld,
       UipiBlocked,
   }

   #[derive(Debug, Clone, Default, Serialize, Deserialize)]
   pub struct TaskState {
       pub step: usize,
       pub max_steps: usize,
       pub last_outcome: String, // "ok" | "no_change" | "unverified" | "exec_error" | "none"
       pub focused_id: Option<u32>,
       pub launched: Vec<String>,
       pub cursor: Option<(i32, i32)>,
   }
   ```
   - Add backward-compatible fields on `StepRecord` (`#[serde(default)]`): `verification: Option<VerificationStatus>`, `target_runtime_id: Option<Vec<i32>>`, `changed: Option<bool>`, `duration_ms: Option<u64>`.
2. **`src-tauri/src/uia/mod.rs`:**
   - Add `MAX_READBACK_CHARS: usize = 65_536` (separate from `PROMPT_VALUE_CHARS: usize = 80`).
   - Extend `UiElement` with `#[serde(default)] pub runtime_id: Option<Vec<i32>>`, `pub is_taskbar: bool`, `pub automation_id: Option<String>`, `pub dialog_text: Option<String>`, `pub value_state: ValueState` (`KnownEmpty`, `Known(String)`, `Unavailable`, `Protected`), `pub editable_kind: EditableKind` (`None`, `ValuePattern`, `TextPattern`, `UnknownEditable`).
   - Add `WindowIdentity { pub hwnd: isize, pub pid: u32, pub start_time: u64 }`.
   - Upgrade `same_field_holds_draft` to accept `MAX_READBACK_CHARS`, allow vertical bounds growth, and normalize only `\r\n`/`\r` (plus optional RichEdit trailing `\r`).
3. **`src-tauri/src/uia/win32.rs`:**
   - Instantiate **`CUIAutomation8`** and configure `IUIAutomation2` `SetConnectionTimeout(2000)` + `SetTransactionTimeout(2000)` on a persistent reusable worker/thread-local `IUIAutomation` handle (eliminates per-call `CoCreateInstance`).
   - **Remove `UIA_ValueValuePropertyId` from `IUIAutomationCacheRequest`!** Cache `ControlType`, `HasKeyboardFocus`, `Name`, `BoundingRectangle`, `IsPassword`, `AutomationId`, `ClassName`, `IsDialog`, `WindowIsModal`, `ProcessId`, `NativeWindowHandle`, `IsEnabled`, `IsOffscreen` — eliminating the 3 live COM RPCs per cached node and the password-boundary leak.
   - Implement `is_password_or_under(node)` walking up to `40` raw-view same-process ancestors (fail-closed if `IsPassword` query errors).
   - Call **`GetFocusedElement()`** directly in `capture_foreground_elements()`.
   - Broaden editable detection beyond `Edit | ComboBox` to include **`Document | Group | Custom | Pane`** when `HasKeyboardFocus == true`, `!is_password_or_under`, and exposing writable `ValuePattern` or non-read-only `TextPattern` (else `UnknownEditable` only if non-button/link/tab container).
   - Implement **`IUIAutomationTextPattern`** readback (`DocumentRange().GetText(MAX_READBACK_CHARS)` + `GetSelection()` single-range text + `replaced_selection()` helper) with `ValuePattern` fallback only when `!is_password_or_under`.
   - Read **`GetRuntimeId()`** on observed/focused controls and retain it in `FocusBinding`.
   - Implement bounded foreground-only **`FocusBinding::try_set_focus_fallback()`** (checks `WindowIdentity` match + non-password editable + re-reads `GetFocusedElement()`).
   - Implement **`hit_test_risk_context(x, y)`** returning `(role, name, dialog_text)` for `ClickXy` safety gating.
   - Fix `reject_unsafe_fallback()` to fail-closed if `GetFocusedElement()` fails on a known non-editor/password ancestor.
   - Attach `is_taskbar: true` on `Shell_TrayWnd` items and propagate enclosing modal/dialog `dialog_text` (≤200 chars, skipping password nodes).

**Phase 1 exit gate:** `cargo test --lib uia` + `powershell.exe -NoProfile -File tests/windows/uia-fixture.ps1` + `cargo clippy --all-targets -- -D warnings`.

---

### Phase 2 — Input Pacing, `ForegroundChanged`, `ChangeGate` & `ActOrWait` Settling

**Disjoint file ownership:**
- `src-tauri/src/input/mod.rs`, `src-tauri/src/input/win32.rs`
- `src-tauri/src/capture/mod.rs`, `src-tauri/src/capture/annotate.rs`
- `src-tauri/src/capture/gate.rs` *(new)*
- `src-tauri/src/agent/settle.rs` *(new)*

**Exact changes:**
1. **`input/mod.rs` & `input/win32.rs`:**
   - Stamp unique `EVENT_TAG: usize` in `dwExtraInfo` on every `SendInput` keyboard/mouse event (exported `pub const OPENFALL_EVENT_TAG: usize`).
   - Grapheme-cluster-atomic `plan_type_text_clusters()` (surrogate pairs + ZWJ emoji + flags + combining marks — zero new crate if using clean Unicode boundary logic, or verify existing deps first).
   - Adaptive pacing: `TYPE_GAP_MS = 15` between clusters for `Document`/RichEdit/long drafts (>40 chars); small verified chunks (≤8 clusters) with inter-chunk checks: `ForegroundChanged` (`WindowIdentity`), abort callback, and `user_input_count()`.
   - Pre-type user-modifier guard (`GetAsyncKeyState` for `Ctrl`/`Alt`/`Shift`/`Win`) returning `NotRunReason::UserModifierHeld`.
   - Clear UIPI error message when `SendInput` returns `0` against an elevated foreground HWND (`NotRunReason::UipiBlocked`).
   - Warn/refuse embedded `\n` when `press_enter == false` on single-line inputs if unsafe.
2. **`capture/gate.rs` (3-stage `ChangeGate`) & `capture/mod.rs`:**
   - Stage 1: exact raw-byte equality fast path (`changed = false`, zero alloc).
   - Stage 2: `96×60` grayscale thumbnail MAD.
   - Stage 3: `4×4` cell max diff + `4×48 px` caret-blink suppression → returns `ChangeVerdict { changed, score, changed_rect }`.
   - Remove redundant double 8 KB `prev_sample` clones (swap/update in place).
   - Zero `resized` and `jpeg_bytes` via volatile/zeroize helper on privacy blocks and normal drop cleanup.
3. **`capture/annotate.rs`:**
   - Replace `t >= 930` taskbar heuristic with `el.is_taskbar`.
   - Visually distinguish `el.focused_text_input` with a crisp highlight outline (single `sky-400` / contrast rule, matte style).
4. **`agent/settle.rs`:**
   - Adaptive `ActOrWait` settler using `ChangeVerdict.changed_rect`, pre-action `churn_areas` suppression, spinner check (`≤1%` area, aspect `0.5..2.0`, `≥3` repeats in `1 s`), `QUIET_S = 300 ms`, bounded `SETTLE_EXTRA_S = 1000 ms`, abortable via `watch::Receiver<bool>` (no blind `900 ms` sleeps).

**Phase 2 exit gate:** unit tests for grapheme clusters, `ChangeGate` caret suppression + 1-char typing detection, `ActOrWait` churn/spinner settling, `is_taskbar` annotation + Clippy clean.

---

### Phase 3 — Safety Hardening, Privacy Blackout, Watchdog Fail-Safe & WebView2 CSP

**Disjoint file ownership:**
- `src-tauri/src/safety/mod.rs`
- `src-tauri/src/safety/hooks.rs`
- `src-tauri/src/safety/privacy.rs`
- `src-tauri/src/storage/mod.rs`
- `src-tauri/src/audio/stt.rs`
- `src-tauri/tauri.conf.json`
- `src-tauri/capabilities/default.json` (+ per-window `pill.json`, `overlay.json`, `settings.json`)

**Exact changes:**
1. **`safety/mod.rs`:**
   - Introduce `pub enum RiskClass { Send, Delete, Payment, Shell, System, Permission }`.
   - Non-overridable **hard-deny tier** (immune to `confirm_high_risk: false`): `diskpart`, `bcdedit`, `vssadmin delete`, `powershell -EncodedCommand`, `Set-MpPreference -DisableRealtimeMonitoring`, `curl|sh` / `iex`, `reg delete`, after stripping `cmd.exe` `^` caret escapes and invisible Unicode marks (`ZWSP`, soft hyphen, bidi controls).
   - Risk classification for `ClickXy`/`DoubleClickXy`/`RightClickXy` using `hit_test_risk_context(x, y)` `(role, name, dialog_text)`.
   - Require confirmation for `OpenApp("powershell" | "cmd" | "pwsh" | "wt")` and system power/session actions (`Win+L`, Sign out, Restart, Shut down, `consent.exe`) unless explicitly named in immutable `goal` (and always confirm even then).
   - Multilingual high-risk keywords (EN + FR + ES + AR baseline terms for Delete/Send/Pay/Confirm).
   - Right-boundary hygiene where false positives occur.
2. **`safety/hooks.rs`:**
   - Compare `info.dwExtraInfo != OPENFALL_EVENT_TAG` (in addition to safe handling) so third-party injected input still triggers takeover.
   - Replace `HOOK_STATE.try_lock()` on hot paths with `AtomicU64` / `AtomicBool` counters (`USER_INPUT_COUNT`, `ACTIVE_LOST`, `ABORT_REQUESTED`) so emergency Esc presses are never dropped.
   - **Fail-safe abort:** if hook thread exits unexpectedly or `GetMessageW` returns `-1`, set `ACTIVE_LOST = true` and trigger abort immediately.
   - Bounded `1 s` shutdown in `SafetyWatchdog::stop()`.
   - Signal a `tokio::sync::watch` / `Notify` handle so `orchestrator.rs` wakes in `<1 ms` instead of polling every `50 ms`.
3. **`safety/privacy.rs`:**
   - Upgrade from foreground-title-only keyword match to **all visible windows** matched by **executable name** (`1password.exe`, `bitwarden.exe`, `keepassxc.exe`, `keepass.exe`, `dashlane.exe`, `lastpass.exe`, `protonpass.exe`, `credentialuibroker.exe`) + user keywords, returning blackout rects for pre- AND post-capture checks (never leaking side-by-side vaults).
   - Add `TypedSecretScrubber` (bounded ring of up to 512 typed values in memory) to scrub echoed secrets from `Done.summary`, `Fail.reason`, `AskUser.question`, and logs.
4. **`storage/mod.rs`:**
   - Add `#[serde(default)] pub schema_version: u32`, clamp numeric settings on `load()`/`save()`, add optional `#[serde(default)] pub fallback_provider_id: Option<String>`.
   - On corrupt `settings.json`, copy to `settings.json.bak` and expose a startup warning flag so users know `blocked_window_keywords` was reset.
5. **`audio/stt.rs`:**
   - Remove `Serialize, Deserialize` derives from `SttProvider` so plaintext `api_key` cannot be accidentally serialized.
6. **`tauri.conf.json` & `capabilities/`:**
   - Replace `"csp": null` with strict CSP: `"default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src ipc: http://ipc.localhost"`.
   - Split permissions into minimal per-window files: `overlay.json` (event listen only), `pill.json` (core + resize/position + task/voice IPC), `settings.json` (settings/key/provider IPC).
   - Keep `pill.contentProtected: false` and `overlay.contentProtected: true`.

**Phase 3 exit gate:** security unit tests (caret/ZWSP shell obfuscation, `ClickXy` modal `"OK"` delete confirmation, scoped `AllowTask`, `ACTIVE_LOST` hook abort, password-manager exe blackout, `TypedSecretScrubber`, CSP non-null check) + Clippy clean.

---

### Phase 4 — `ReadbackVerifier`, `DoneGate`, `LoopDetector` & Orchestrator Wiring

**Disjoint file ownership:**
- `src-tauri/src/agent/readback.rs` *(new)*
- `src-tauri/src/agent/done_gate.rs` *(new)*
- `src-tauri/src/agent/loop_detector.rs`
- `src-tauri/src/agent/orchestrator.rs`
- `src-tauri/src/lib.rs` (glue in `WindowsAgentEnv`, `AppState`, `pending_web_launch`, `ptt_hotkey`, `VoiceIntent::Steer`)

**Exact changes:**
1. **`agent/readback.rs`:**
   - Bounded polling (`FIRST_READ = 50 ms`, exponential backoff capped at `200 ms`, max `800–1000 ms`) returning `VerificationStatus` (`Verified` / `Unverified` / `Contradicted` / `NotApplicable`).
   - Supports `TextPattern` (with `GetSelection` + `replaced_selection`), `ValuePattern`, `_doubled` detection (`"foo" → "foofoo"`), toggle/checkbox state diff (warns against double-toggle), numeric/slider change, focus-change verification.
   - Skips password fields, `leaves_field` control sequences, and confirmed destructive actions.
2. **`agent/done_gate.rs`:**
   - Deterministic local verification (**zero extra LLM calls**):
     1. Reject `Done` immediately after an unverified/no-effect last action (send back once, then honest unverified status).
     2. Admits-failure summary detector (`"couldn't finish"`, `"unable to"`, `"failed to"`, `"still unsaved"`).
     3. `results_only` check (blocks `Done` claiming only search results are visible for single-target goals).
     4. `retyped` duplicate-append contradiction check.
     5. Browser/URL/title confirmation (reusing `site_search::browser_title_brand`).
3. **`agent/loop_detector.rs`:**
   - Key `submitted_texts` by **`(hwnd, runtime_id, normalized_text)`** (fallback to `foreground_title_lower` only when `runtime_id` is `None`) — fixes false-positive blocking across two distinct fields in one window.
   - Add `dead_actions` set after 2 no-progress turns with tailored `why_text()` feedback.
   - Reuse previous step's `after` `Page` instead of rebuilding `Page::from_screen(before)`.
4. **`agent/orchestrator.rs`:**
   - Wire `ActionOutcome`, `TaskState`, `ReadbackVerifier`, `DoneGate`, `TypedSecretScrubber`, and `BTreeSet<RiskClass>` (`allow_task_risks`, replacing boolean `allow_task_risk`).
   - Replace `CONTROL_POLL_INTERVAL_MS = 50` `select!` polling with `tokio::sync::watch` / `Notify` wakeup.
   - Fix `draft_value_unchanged` to permit vertical bounds growth (`same_field_holds_draft` alignment) and use bounded `readback.rs` polling instead of 1 immediate resample.
   - Replace `pending_web_launch` full `observe_blocking()` loop with lightweight window-title/HWND check.
   - Remove stringly-typed `is_recoverable_execution_error` in favor of `ActionOutcome::NotRun`.
   - Maintain `MAX_HISTORY_STEPS_IN_PROMPT = 15` clone cap (preserves regression test).
5. **`src-tauri/src/lib.rs`:**
   - Wire `WindowsAgentEnv::execute` to return `ActionOutcome` using Phase 1 `FocusBinding` (`RuntimeId` + `TextPattern` + `SetFocus` fallback) and Phase 2 paced `SendInput` + `EVENT_TAG`.
   - Run pre-capture AND post-capture visible-window privacy check before returning any frame.
   - Pass shared `reqwest::Client` from `AppState` into providers (for Phase 5).
   - Wire `initial_settings.ptt_hotkey` (falling back safely to `Ctrl+Space` if invalid/unbound) and route `VoiceIntent::Steer` cleanly while busy (or enqueue as guidance on next step).
   - Emit explicit `TypedSecretScrubber`-filtered text in events and trace.

**Phase 4 exit gate:** all 167 baseline tests updated cleanly + new tests for `ReadbackVerifier`, `DoneGate`, per-field duplicate guard, `RiskClass` scoped `AllowTask`, and `ActionOutcome` routing.

---

### Phase 5 — Provider Pooling, Thinking/Usage, Gemini Live Fix & Unified Prompts

**Disjoint file ownership:**
- `src-tauri/src/providers/mod.rs`
- `src-tauri/src/providers/gemini.rs`
- `src-tauri/src/providers/gemini_live.rs`
- `src-tauri/src/providers/openai_compat.rs`
- `src-tauri/src/providers/prompts.rs`

**Exact changes:**
1. **`providers/mod.rs`:**
   - Accept shared `reqwest::Client` (built once in `AppState`, `Policy::none()`, `10 s` connect) across `GeminiNativeProvider`, `OpenAiCompatProvider`, and `fetch_provider_models()`.
   - Add `pub struct UsageStats { pub input_tokens: Option<u32>, pub output_tokens: Option<u32>, pub cached_tokens: Option<u32> }` and return `(AgentAction, Option<UsageStats>)` (or optional field on response DTO).
   - Raise local-loopback request timeout to `180–300 s` when `is_local_host(&base_url)` is true.
   - Add optional `prompt_cache_key` (SHA-256 opaque ID, zero PII).
   - Support optional `fallback_provider_id` quota failover (reusing Live→Flash cooldown pattern, never mandatory double calls).
2. **`providers/gemini.rs`:**
   - Add per-model `thinkingConfig` suppression (`thinkingBudget: 0` on 2.x Flash, `minimal`/`low` on newer Flash) with **1× HTTP-400 strip-and-retry**; drop `temperature` when unsupported.
   - Parse `usageMetadata` (`promptTokenCount`, `candidatesTokenCount`, `cachedContentTokenCount`).
3. **`providers/openai_compat.rs`:**
   - Send Ollama `think: false` / `reasoning_effort: "none"`; send OpenRouter `reasoning: {enabled: false}` with **1× HTTP-400 mandatory-reasoning retry** (`{effort: "low", exclude: true}` + headroom); handle Kimi `temperature: 1` quirk.
   - Parse `usage` (`prompt_tokens`, `completion_tokens`, `prompt_tokens_details.cached_tokens`).
4. **`providers/gemini_live.rs`:**
   - **P0 Fix:** Send Turn 2+ screenshots inline via `clientContent.inlineData` (eliminating the non-deterministic `realtimeInput.video` ordering documented at Freefall `gemini_live.py:718-726`)!
   - Attempt `x-goog-api-key` WS handshake header (keep `?key=` only as documented fallback if rejected by server).
   - Configure `contextWindowCompression` (`slidingWindow`) when supported so sessions stay healthy past 25 turns.
   - Replace `LIVE_SYSTEM_PROMPT` with `CORE_SYSTEM_PROMPT` + thin Live adapter.
   - Clean up `functionDeclarations`: remove duplicated `ms-settings:` from `open_app`, add fresh-ID warning on `click_element`, append warning on `type_text`, evidence rule on `done`, scroll sign/step clarity.
5. **`providers/prompts.rs`:**
   - Unify into single **`CORE_SYSTEM_PROMPT`** (~2,596 chars / ~649 est. tokens) + REST JSON adapter + Live adapter + conditional `PAINT_ADDENDUM`, `SETTINGS_ADDENDUM`, `BROWSER_PROFILE_ADDENDUM`.
   - Prefix-stable ordering (immutable rules & task first, volatile state/history last) for KV-cache efficiency.
   - Compact **`TaskState`** header line (`step=N/M | last=... | focused=id|none | launched=... | cursor=x,y`).
   - Inline **`[FOCUSED]`** tag directly on focused element lines + distinguish `value=""` (confirmed empty) vs omitted `value` (unavailable/opaque).
   - Wrap untrusted UI data in **`<untrusted_ui>...</untrusted_ui>`** with **`sanitize_ui_text()`** stripping `<|...|>`, `<<SYS>>`, `[INST]`, and escaping closing fence tags.
   - Render last 10 `Step History` lines (while keeping 15 cloned in `provider_history()`).
   - Specific field/range validation error messages from `validate_action()` (improves 1-shot retry on weak/free models).

**Phase 5 exit gate:** unit tests for prompt length/addenda gating, `sanitize_ui_text()` fence-escape tests, `CORE_SYSTEM_PROMPT` parity across REST/Live, `thinkingConfig` 400 retry, `UsageStats` parsing, Gemini Live inline Turn 2+ payload assertion + Clippy clean.

---

### Phase 6 — Trace UI, 20-Scenario Evaluation Suite, Doc Sync & Graph Refresh

**Disjoint file ownership:**
- `src/components/TraceDrawer.tsx`, `src/lib/tauri.ts`, `src/lib/types.ts`, `src/store/agentStore.ts`
- `src-tauri/tests/agent_integration.rs`, `src-tauri/tests/eval_scenarios.rs` *(new)*
- `src-tauri/examples/bench_agent_loop.rs` *(new, offline mock simulator — zero live input)*
- `tests/fixtures/draft-composer.html`, `tests/windows/uia-fixture.ps1`
- `AGENTS.md`, `README.md`, `docs/research/freefall/00-executive-summary.md`, `docs/research/freefall/13-testing-and-benchmarks.md`, `docs/research/freefall/14-implementation-report.md`, `graphify-out/`

**Exact changes:**
1. **Frontend (minimal matte additions only):**
   - Display optional `VerificationStatus` badges (`Verified` / `Unverified` / `Contradicted`) and `cached_tokens` / `duration_ms` in `TraceDrawer.tsx` (`tabular-nums`, muted matte styling — zero glows/gradients).
   - Align `src/lib/tauri.ts` preview fallback presets with `src-tauri/src/providers/mod.rs`.
   - Show subtle privacy-warning banner if `settings.json` was corrupt & backed up.
2. **20-scenario deterministic evaluation suite (`tests/eval_scenarios.rs` + fixtures):**
   - Cover all 20 scenarios from `13-testing-and-benchmarks.md` (Notepad single-type, EN/FR/AR Unicode + ZWJ emoji, Bluetooth nav, display refresh read, browser site search, dynamic focus-switch page, Chrome `contenteditable` + `TextPattern` fixture, Electron-like wrapper `SetFocus`, Antigravity ignored-input/switch modes, target move, same-title split-pane `RuntimeId` switch, async settling + caret blink, already-completed & `results_only` `DoneGate`, per-field duplicate guard, double-Esc + `ACTIVE_LOST`, mouse takeover with `EVENT_TAG`, invalid JSON + field-specific retry, HTTP 429 + `thinkingConfig` 400 retry, disconnect/offline honest error, multi-step workflow + prompt-injection defense + hard-deny shell obfuscation + `ClickXy` modal confirmation + CSP non-null check).
   - Add offline `bench_agent_loop` simulator (modeled on Freefall's `scripts/bench_speed.py`, zero live desktop input, explicitly labeled `kind: simulator`).
3. **Final sync & reporting:**
   - Update `AGENTS.md` (19 IPC commands, `44px` inside `60px` pill note, new modules) and `README.md` (`pill` `contentProtected: false` vs `overlay` `true`).
   - Run `graphify` update so `graphify-out/GRAPH_REPORT.md` matches HEAD.
   - Update `00-executive-summary.md`, `13-testing-and-benchmarks.md`, and `14-implementation-report.md` with **final measured results** (never conflating Mock / Simulator / Fixture / Live).

---

## 5. Explicitly Out-of-Scope for This Rebuild Pass

| Deferred Item | Rationale |
|---|---|
| **Full multi-monitor virtual-desktop rewrite (`EnumDisplayMonitors` + `MOUSEEVENTF_VIRTUALDESK`)** | High regression risk across `PillExclusion`, SoM normalization, and `OverlayWindow` DPI scaling; orthogonal to Problem A, Gemini Live ordering, safety gaps, and verification reliability. Track as a dedicated post-rebuild phase. |
| **`Windows.Graphics.Capture` (WGC) + WIC JPEG replacement** | GDI `BitBlt` + `std::thread::scope` already works reliably on primary monitor with zero extra WinRT/D3D11 complexity. Revisit only if real measurements show GDI capture dominating step latency or GPU-protected apps failing. |
| **OS-level OCR dependency (`Windows.Media.Ocr` / Tesseract)** | Neither OpenFall nor Freefall Windows implements OCR today. Modern VLMs + upgraded `TextPattern`/UIA detection cover nearly all text inputs without new binaries or model downloads. |
| **Mandatory second `Decider` / paid verification model** | Doubles 20 RPD free-tier quota usage, adds latency, and creates a second cloud privacy egress boundary. Deterministic Rust `DoneGate` + `ReadbackVerifier` capture the bulk of Freefall's FD reduction at `$0`. |
| **Python brain sidecar / WebSocket protocol split** | Unnecessary process/IPC overhead; Freefall's own Windows client is less mature than OpenFall's native single-process Rust/Tauri v2 app. |
| **Multi-action streaming (`StreamGuard` / `act_batch`)** | Adds mid-stream partial-execution risk before safety checks; revisit only after Phase 5 telemetry justifies round-trip reduction. |
| **Local `onnx-asr` (~121 MB) voice model bundling** | Heavy download/dependency; keep existing `cpal` + BYOK Whisper/Gemini STT working unchanged. |
| **Cross-process `acting.lock` & Whole-Screen Consent/Dry-Run modal** | Valuable follow-up polish, but lower urgency than P0 password cache hygiene, `ClickXy` risk check, `AllowTask` scoping, hard-deny tier, and hook fail-safe. |
| **Live paid-provider / real-recipient desktop CI runs** | Requires disposable Windows VM, spend-capped test key, and synthetic unsent drafts only — never run against user's live desktop or real chats. |

---

## 6. Release Gate Verification Commands

Every phase must pass before proceeding (and final PR/commit must pass all):

```powershell
pnpm build
node --test tests/agentStore.test.mjs
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
powershell.exe -NoProfile -File tests/windows/uia-fixture.ps1
```

Plus headless browser self-test on `tests/fixtures/draft-composer.html?selftest=1` and manual verification in a disposable desktop profile for live Antigravity / Electron / Gemini Live checks.
