# System Architecture: Freefall, Current OpenFall, and Proposed Target

> **Reference SHAs:** Freefall `fa158a33c32015ba89e0bc81e23e38678ca09824` (v0.6.0) · OpenFall `e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9`.
>
> This document maps subsystems and data flows across (a) Freefall's decoupled client-brain architecture, (b) OpenFall's current single-process Tauri v2 architecture, and (c) the proposed next-gen OpenFall architecture that integrates Freefall's strongest reliability primitives **without** adding a second runtime or breaking OpenFall's native Windows Tauri UX.

---

## 1. Freefall Architecture (Client-Brain Split)

Freefall splits **reasoning/safety/verification** (Python brain) from **OS observation/execution** (native Swift or Rust clients) over a single loopback WebSocket contract: `ws://127.0.0.1:8765/v1/session` ([`protocol/README.md:3-6`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/protocol/README.md#L3-L6)).

```mermaid
flowchart TD
  subgraph Client["Native OS Client (Swift app/ or Rust clients/windows,linux)"]
    UI["CLI / Menu Bar UI / Overlay (macOS only)"]
    Consent["Consent Gate & Disclosure (client-consent.json)"]
    Cap["Capture Backend (SCK / WGC / X11 / Wayland)"]
    AX["Accessibility Reader (AX / UIA / AT-SPI)"]
    Act["Executor (Background Patterns or Drive SendInput)"]
    Hooks["KillSwitch & InputArbiter (Esc x2, LL Hooks)"]
  end

  subgraph Wire["Loopback WebSocket (freefall-protocol.v1.json)"]
    Owner["HMAC-SHA256 Owner Proof (FREEFALL_OWNER_TOKEN)"]
    Frames["Binary Media Frames (13-byte header + JPEG)"]
    Envelopes["JSON Envelopes (type, id, session, ts, data)"]
  end

  subgraph Brain["Python Brain (src/freefall/)"]
    Sess["Session Server (server/session.py)"]
    Ring["FrameRing & ElementStore (capture/ring.py, elements.py)"]
    Loop["Brain Loop (brain/loop.py)"]
    Prompt["Prompt & AX Diff Builder (brain/prompt.py)"]
    Prov["Planner Providers & Escalation (providers/, brain/escalation.py)"]
    Guard["StreamGuard & LineParser (brain/stream_guard.py, commands.py)"]
    Gate["WireGate Safety & Floor Rules (safety/gate.py)"]
    Dec["Decider Models (decide/: step_done, wait, risk)"]
    Sink["WireSink Dispatcher (server/dispatch.py)"]
    Verify["Settle, Readback, Recover & Done Gates (brain/*.py)"]
    Live["Live Voice / STT / MCP (live/, audio/, mcp/)"]
  end

  UI --> Consent --> Owner
  Owner --> Sess
  Cap --> Frames --> Ring
  AX --> Envelopes --> Ring
  Hooks -->|"computer.input.nack"| Sess
  Sess --> Loop
  Live --> Loop
  Ring --> Prompt
  Ring --> Verify
  Loop --> Prompt --> Prov --> Guard --> Sink
  Sink --> Gate
  Gate --> Dec
  Dec --> Gate
  Gate -->|"computer.commands"| Envelopes --> Act
  Act -->|"command result + observed"| Envelopes --> Sink
  Sink --> Verify --> Loop
```

### Key Freefall Subsystem Boundaries

1. **Startup & Owner Proof:** Clients launched with a bundled brain pass a 32-byte `FREEFALL_OWNER_TOKEN` via environment; `session.create` sends an HMAC-SHA256 challenge over a fresh nonce and refuses all brain commands until `session.created` proves the same token ([`clients/windows/README.md:145-161`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/README.md#L145-L161)). A second Freefall instance attempting to connect receives close reason `"serves only the app that started it"` and exits `3` ([`clients/core/src/session.rs:60-72`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/core/src/session.rs#L60-L72)).
2. **Lazy Task-Path Loading:** `server/session.py:44-97` defers importing PIL, `BrainConfig`, `SessionBrain`, `WireGate`, `WireSink`, HTTP clients, and STT modules (`load_task_modules()`) until *after* replying with `session.created`, letting clients start screen capture concurrently.
3. **Wire Schema Strictness:** Every text frame matches `Envelope` in `protocol/freefall-protocol.v1.json` with `additionalProperties: false`, validated against Python, Swift, and Rust tests (`make test-protocol`).
4. **Decoupled Media vs Control:** Binary frames carry a 13-byte header (`>BdI`: kind, timestamp, sequence) into `FrameRing`. Element tables arrive separately with `frame_seq` and `read_t`, enabling timestamp-ordered freshness checks (`ring.shows_after`, `table_proof.race`).
5. **Mode Enforcement on *Both* Sides:** Even if the brain malfunctions, `clients/core/src/safety.rs:116-135` (`check_mode`) independently refuses acting lines in `guide` mode, refuses commands without a bound target in `background` mode, and refuses `drive` without consent.
6. **Three-Way Model Separation:** Freefall separates (a) the **Planner** (streaming line generator or tool-call batcher), (b) the **Escalation Planner** (optional stronger model triggered by `brain/escalation.py`), and (c) the **Decider** (small fast predicate model for risk scoring, `step_done`, `page_loading`, `sheet_opening`, `agent_acting`).
7. **Rust Brain Migration (in progress):** `clients/brain/{pycompat,gate,lines}` already port Python regex semantics, the safety gate, and the command line grammar to Rust with cross-language parity fixtures.

### Freefall Architectural Strengths & Trade-offs

- **Strengths:** Process isolation, strict schema contract, cross-OS client reuse, parallelized `table_proof` vs `step_done` racing, clean fake-backend testing of every OS decision without touching real desktops, robust privacy fail-closed guarantees (`Private mode`).
- **Trade-offs:** Dual-process overhead (Python interpreter + Rust/Swift binary + WebSocket serialization), high complexity in `src/freefall/brain/loop.py` (13,935 lines), Windows client lacks GUI/overlay/voice and refuses `drive` mode today.

---

## 2. Current OpenFall Architecture (Baseline `e7777ee`)

OpenFall is a **single-process Tauri v2 desktop application** on Windows with a Rust control plane (`src-tauri/src/`) and a multi-window React 19 / TypeScript / Tailwind v4 / Zustand UI (`src/`).

```mermaid
flowchart TD
  subgraph UI["React 19 Multi-Window UI (src/)"]
    Pill["PillWindow.tsx (contentProtected: false, ResizeObserver)"]
    Overlay["OverlayWindow.tsx (contentProtected: true, click-through)"]
    Settings["SettingsWindow.tsx (hides on close, BYOK)"]
    Modals["ConfirmModal.tsx & TraceDrawer.tsx"]
    Store["Zustand Store (src/store/agentStore.ts)"]
  end

  subgraph IPC["Tauri v2 IPC & Events (src-tauri/src/lib.rs)"]
    Cmds["19 IPC Commands (start_task, voice, keys, settings...)"]
    Events["Events (agent:status, agent:step, agent:confirm, overlay:*, voice:*)"]
    Slot["task_slot Mutex (prevents duplicate launches)"]
    Tray["System Tray & Ctrl+Space Global Shortcut"]
  end

  subgraph Core["Rust Control Plane (src-tauri/src/)"]
    Orch["AgentOrchestrator (agent/orchestrator.rs)"]
    Site["SiteSearch Fast Path (agent/site_search.rs)"]
    LoopD["LoopDetector (agent/loop_detector.rs)"]
    Env["WindowsAgentEnv (lib.rs)"]
    Cap["Capture GDI BitBlt + SoM (capture/*.rs)"]
    UIA["UIAutomation Walker + FocusBinding (uia/*.rs)"]
    Input["SendInput + safe open_app/open_url (input/*.rs)"]
    Safe["SafetyWatchdog + Risk + Privacy Blocklist (safety/*.rs)"]
    Audio["cpal Recorder + STT (audio/*.rs)"]
    Vault["SettingsStore JSON + KeyVault keyring (storage/mod.rs)"]
  end

  subgraph Models["External / Local Model Providers (providers/)"]
    Live["GeminiLiveProvider (persistent BidiGenerateContent WS)"]
    Gem["GeminiNativeProvider (REST, temp 0.0)"]
    OAI["OpenAiCompatProvider (OpenRouter, Groq, Ollama, Custom)"]
  end

  Pill --> Cmds
  Settings --> Cmds
  Modals --> Cmds
  Tray --> Audio
  Cmds --> Slot --> Orch
  Cmds --> Vault
  Cmds --> Audio
  Orch --> Events --> Store
  Store --> Pill
  Store --> Overlay
  Store --> Modals
  Orch --> Site
  Orch --> LoopD
  Orch --> Env
  Orch --> Live
  Orch --> Gem
  Orch --> OAI
  Env --> Cap
  Env --> UIA
  Env --> Input
  Env --> Safe
  Safe -->|"is_aborted() / abort_reason()"| Orch
  Vault --> Live
  Vault --> Gem
  Vault --> OAI
```

### Key Current OpenFall Data Flows

1. **Single Observation Snapshot (`WindowsAgentEnv::observe_once`, [`src-tauri/src/lib.rs:140-231`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L140-L231)):**
   - Spawns `uia::capture_for_goal(screen_w, screen_h, 96, goal)` and `capture::capture_agent_screen(prev, width, 0.0012, pill_hwnd)` concurrently via `std::thread::scope`.
   - Applies sensitive-window privacy blocklist (`safety::check_sensitive_window`), zeroing raw frame buffers before drop if matched.
   - Verifies foreground HWND and screen dimensions did not change mid-capture (retries once in `observe()` if torn).
   - Computes cursor normalized position, runs Set-of-Mark JPEG annotation (`raw.finalize_jpeg`), stores sample hash in `prev_sample`, and emits `ObservedScreen`.
2. **Action Dispatch (`execute_blocking`, [`src-tauri/src/agent/orchestrator.rs:881-904`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/orchestrator.rs#L881-L904)):**
   - Passes only the relevant `UiElement` (matched `id` for `ClickElement`, or `focused_text_input` for `TypeText`) into `spawn_blocking`.
   - Checks `stop_requested`, `env.is_aborted()`, and `needs_refresh` immediately before invoking `env.execute`.
3. **Target & Draft Binding (`WindowsAgentEnv::execute`, [`src-tauri/src/lib.rs:344-379`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L344-L379)):**
   - For `TypeText { text, press_enter }`, binds `uia::FocusBinding` from the observed `focused_text_input`.
   - If `press_enter == true` and no verified writable field exists, refuses **before typing**.
   - After `input::type_text(text)`, waits `40ms` and verifies `field.holds_draft(text, w, h)` before pressing Enter — failing **non-recoverably** if unverified so partial text is never replayed or accidentally submitted.
4. **Live Provider Persistence:** `AppState.live_provider` ([`src-tauri/src/lib.rs:58`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L58)) caches the `GeminiLiveProvider` WebSocket across tasks and `test_provider_connection` to protect the 20 RPD free-tier quota.
5. **Single-Process Safety:** `SafetyWatchdog` installs `WH_KEYBOARD_LL` / `WH_MOUSE_LL` hooks in-process, feeding `is_aborted()` / `abort_reason()` directly to `AgentOrchestrator`, polled every `50ms` (`CONTROL_POLL_INTERVAL_MS`).

### Key Structural Gaps vs Freefall

| Gap Area | Current OpenFall Limitation | Freefall Equivalent |
|---|---|---|
| **No Structured Post-Action Readback** | Only checks `draft_value_unchanged` on `TypeText { press_enter: false }` and `holds_draft` on `press_enter: true`; clicks, toggles, sliders, and menu presses have no AX readback | `brain/readback.py` (text, change, toggle, value, label-toggle readback with bounded polling) |
| **No Independent Done Verification** | Trusts model-emitted `AgentAction::Done` unless `SiteSearch` or narrow `goal_visibly_satisfied` matches | `done_proof.py` + `done_state.py` + `done_recheck.py` + `done_plan.py` + decider `step_done` |
| **Fixed Short Settle Windows** | Fixed `settle(view.0, 80..900, 40..140)` checking only `foreground_id` and `foreground_title` — blind to in-window page loads, spinners, DOM updates, or Electron re-renders | `brain/settle.py` (`ActOrWait` with churn filtering, spinner detection, busy roles, `quiet_s`, `OPEN_S`, bounded cap) |
| **No Model-Agnostic Verifier/Escalation** | Single provider handles all turns; no cheap verifier call or sticky escalation on repeated stalls | `decide/` predicate verifier + `brain/escalation.py` (sticky switch with turn budget) |
| **No KV-Cache Prefix / AX Diffing** | Sends full annotated screenshot + full element list on every step (`history` truncated to last N steps inside prompt) | Stable system prefix + `diff_element_lines` anchored across turns until window/size change or `AX_REANCHOR_TURNS` |
| **Fragile UIA Identity** | `ObservedScreen` / `UiElement` compares `(role, name, bounds)` rather than `RuntimeId` + `HWND` + `PID`; Electron/Chromium contenteditable fields can lack `ValuePattern` | Cached UIA props, `NativeWindowHandle` + `ProcessId`, `TextPattern`/`ValuePattern` readback, `is_password` ancestry |
| **One Action Per Turn** | Every single OS action costs a full round-trip + fresh screenshot + model inference | Safe multi-line streaming (with `StreamGuard`) or native tool-call batches (up to 6 actions, gated per-action) |
| **No Unverified-Action Outcome State** | `execute()` returns `Result<Option<(i32,i32)>, String>`; ambiguous failures must rely on exact error-string matching (`is_recoverable_execution_error`) | Typed outcome enum distinguishing `not_run` / `ran_verified` / `ran_unverified` / `refused` / `stopped` |

---

## 3. Proposed OpenFall Target Architecture

The target architecture keeps OpenFall's **single-process Tauri v2 + native Windows Rust** footprint — **no Python sidecar, no WebSocket split, no regression to React UI, settings, voice, or BYOK flow** — while introducing Freefall's verification, settling, typed outcomes, and prompt/cache discipline cleanly inside `src-tauri/src/`.

```mermaid
flowchart TD
  subgraph UI["Existing React 19 UI (unchanged shell + richer trace)"]
    Pill["PillWindow.tsx (capture-visible to user, excluded in capture)"]
    Overlay["OverlayWindow.tsx (contentProtected, ripples, status)"]
    Settings["SettingsWindow.tsx (BYOK + optional verifier/escalation slot)"]
    Modals["ConfirmModal.tsx (10s timeout option) & TraceDrawer.tsx"]
  end

  subgraph IPC["Tauri v2 IPC (src-tauri/src/lib.rs)"]
    Cmds["Existing 19 Commands + structured outcome events"]
  end

  subgraph Obs["Enhanced Observation Layer (capture/ + uia/)"]
    Cap["GDI BitBlt (or optional WGC) + Dirty Rects + Churn Filter"]
    UIA2["UIA Cache Request + RuntimeId/HWND + TextPattern/ValuePattern"]
    Focus["FocusSnapshot (GetFocusedElement + IsPassword ancestry)"]
    Diff["AxAnchorDiff (anchor turn + +/~/- delta, reanchor on window change)"]
    Privacy["Privacy Blocklist + Buffer Zeroization + Untrusted Data Fencing"]
  end

  subgraph Agent["Upgraded Agent Engine (agent/)"]
    Orch["AgentOrchestrator (typed ActionOutcome state machine)"]
    Fast["Deterministic Fast Paths (SiteSearch, NavGoal, InstantOpen)"]
    Settle["ActOrWait Settler (churn/spinner/busy + fresh post-ack frame)"]
    Readback["ReadbackVerifier (text, toggle, slider, change, label-swap)"]
    DoneGate["DoneGate (contradictions + state rules + optional verifier call)"]
    Recover["LoopDetector + Recover (no-progress dead-set + reason feedback)"]
    Route["Optional EscalationRouter (sticky switch on stall/refusal/midpoint)"]
  end

  subgraph Exec["Hardened Windows Execution Worker (input/ + uia/)"]
    Bind["TargetBinding (HWND + RuntimeId + PID + bounds drift check)"]
    ExecW["Execute (UIA Pattern / Chunked Unicode SendInput / Pre-Submit Guard)"]
    Safe["SafetyWatchdog (Esc x2, mouse takeover, risk gate, modifier guard)"]
  end

  subgraph Prov["Provider Layer (providers/)"]
    Prefix["Stable Prompt Prefix (KV-cache friendly + untrusted tags)"]
    Live["GeminiLiveProvider (persistent WS)"]
    Native["GeminiNative / OpenAiCompat / Ollama (optional tool batch)"]
    VerifyP["Optional Lightweight Verifier (same or smaller BYOK key)"]
  end

  Pill --> Cmds --> Orch
  Settings --> Cmds
  Modals --> Cmds
  Orch --> Obs
  Cap --> Privacy
  UIA2 --> Focus --> Diff --> Privacy
  Privacy --> Prefix --> Route
  Route --> Live
  Route --> Native
  Orch --> Fast
  Orch --> Safe
  Safe --> Bind --> ExecW
  ExecW -->|"Typed ActionOutcome"| Settle --> Readback
  Readback --> Recover
  Readback --> DoneGate
  DoneGate --> VerifyP
  VerifyP --> DoneGate
  Recover --> Orch
  DoneGate --> Orch
  Orch --> IPC --> UI
```

### Architectural Principles (Minimal, Incremental, Zero-Bloat)

1. **Stay Single-Process Rust:** Unlike Freefall's Python+Rust split, OpenFall already runs UIA, GDI capture, `SendInput`, hooks, and async Tokio HTTP/WS in one lean binary with zero IPC schema overhead or owner-token complexity.
2. **Typed `ActionOutcome` at the Worker Boundary:** Replace stringly-typed error matching (`is_recoverable_execution_error` / `err.contains("Failed to parse...")`) with a structured enum:
   - `NotRun { reason }` (safe to replan; nothing posted)
   - `RanVerified { evidence }` (progress confirmed by readback or frame/table change)
   - `RanUnverified { reason }` (input was posted; **never blindly replay text or submit**)
   - `Refused { policy_reason }` (blocked by safety gate / privacy / mode)
   - `Stopped { abort_reason }` (Esc×2, user takeover, or refresh)
3. **Strict Identity Binding (`TargetBinding`):** Carry `hwnd`, `pid`, `runtime_id`, `role`, `name`, `bounds`, and `is_password` through `ObservedScreen` -> `execute_blocking` -> `FocusBinding`, checking both before typing and (for `press_enter: true`) before pressing Enter.
4. **Separate Fast Paths from General Planning:** Keep `SiteSearch` and expand deterministic `done_state` / `readback` checks in Rust (`$0`, `<50ms`) while letting vision models focus on ambiguous multi-step UI navigation.
5. **Additive Provider Hooks:** Do **not** force users to configure a second API key. When only one BYOK key (or Gemini Live) is configured, `DoneGate` uses free deterministic UIA/frame evidence and optionally asks the existing model only on high-risk or ambiguous completions.
6. **KV-Cache & Token Discipline:** Split `ModelRequest` into a byte-stable system prefix (instructions + action schema) and a compact per-turn user delta (`AxAnchorDiff` + `TaskState` summary + recent trace + current screenshot), reducing free-tier TPM/RPD pressure dramatically.

### Integration Checklist (No Breaking Changes)

| Component | Change Type | Risk |
|---|---|---|
| `src/windows/{PillWindow,OverlayWindow,SettingsWindow}.tsx` | Unchanged shell; optional UI slot for verifier/escalation toggle & structured outcome badges in `TraceDrawer.tsx` | Low |
| `src-tauri/src/storage/mod.rs` | Optional additive fields with `#[serde(default)]` | Low |
| `src-tauri/src/uia/{mod,win32}.rs` | Add `runtime_id`, `hwnd`, `pid`, `is_password`, `TextPattern` readback, contenteditable role detection | Medium |
| `src-tauri/src/capture/{mod,win32}.rs` | Track `changed_rect` + `captured_ms` for `ActOrWait` churn/spinner detection | Low–Medium |
| `src-tauri/src/agent/{mod,orchestrator,loop_detector}.rs` | Add `ActionOutcome`, `settle.rs`, `readback.rs`, `done_gate.rs`, typed retry classification | Medium |
| `src-tauri/src/providers/{mod,prompts,gemini,gemini_live,openai_compat}.rs` | Stable KV-cache prefix, AX diff formatting, optional `EscalationRouter` | Low–Medium |
