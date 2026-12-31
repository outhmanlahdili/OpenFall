# 09 — Performance Architecture & Read-Only Measurements

> **OpenFall baseline:** [`e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9`](https://github.com/outhmanlahdili/OpenFall/tree/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9)
> **Freefall reference:** v0.6.0 [`fa158a33c32015ba89e0bc81e23e38678ca09824`](https://github.com/walidboulanouar/freefall/tree/fa158a33c32015ba89e0bc81e23e38678ca09824)
> **Measurement honesty rule:** Every number below is explicitly labeled **Measured (this machine)**, **Reported (Freefall repo)**, **Estimated**, or **Not Run**. No live desktop input was injected, no user data was modified, and `examples/bench_pipeline.rs` was **not** executed against the user's live desktop.

---

## 1. Evidence Inventory & Labeling

| Label | Definition |
|---|---|
| **Measured (this machine)** | Safe, read-only command executed directly in this audit session on Windows |
| **Reported (Freefall repo)** | Exact figure recorded in Freefall's [`BENCHMARKS.md`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/BENCHMARKS.md), [`benchmarks/latency/parts.json`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/benchmarks/latency/parts.json), or commit `548a009` (note: most Freefall tables are offline simulator runs with stub delays, *not* real model runs) |
| **Estimated** | Structural count derived directly from source code (e.g., sleep constants, COM calls per node, polling intervals) |
| **Not Run** | Requires controlled test desktop, live API keys, or OS input injection — deferred to Phase 5 validation |

---

## 2. Read-Only Measurements on This Machine

### 2.1 OpenFall Test Execution & Binary / Asset Footprint — **Measured (this machine)**

| Metric | Value | Command / Source |
|---|---|---|
| `cargo test` unit tests (`openfall_lib`) | **154 passed, 0 failed, 0 ignored in 0.22 s** | `cargo test --manifest-path src-tauri/Cargo.toml --quiet` |
| `cargo test` integration tests (`agent_integration.rs`) | **13 passed, 0 failed, 0 ignored in 0.11 s** | Same command |
| `cargo test` total wall time (incremental build + run) | **4,360 ms** | `Stopwatch` around `cargo test` |
| Debug binary size (`target/debug/openfall.exe`) | **28,581,376 bytes (~27.3 MiB)** | `Get-Item` |
| Release binary size (`target/release/openfall.exe`) | **Not Run** (not present on disk) | — |
| Production web bundle total (`dist/`) | **678,410 bytes (~662.5 KiB)** | Recursive `Length` sum |
| Web bundle JS (`dist/assets/index-7LPmJMS7.js`) | **315,876 bytes (~308.5 KiB)** | `Get-ChildItem dist` |
| Web bundle CSS (`dist/assets/index-dZH-psuK.css`) | **44,380 bytes (~43.3 KiB)** | `Get-ChildItem dist` |
| Bundled Inter variable `.woff2` fonts (8 files) | **317,688 bytes (~310.2 KiB)** | Sum of 8 `.woff2` files in `dist/assets/` (largest: `inter-extra` 104,484 B, `latin-ext` 82,588 B, `latin` 49,236 B) |
| `dist/index.html` | **466 bytes** | `Get-ChildItem dist` |

### 2.2 Codebase Size Comparison — **Measured (this machine)**

| Subsystem | OpenFall (lines) | Freefall v0.6.0 (lines) | Notes |
|---|---:|---:|---|
| Safety logic | 836 (`src-tauri/src/safety/*.rs`) | 8,132 (`src/freefall/safety/*.py`) | Freefall includes 15+ language regex banks, system items, permission prompts, egress, acting lock |
| Capture logic | 982 (`src-tauri/src/capture/*.rs`) | 738 (`src/freefall/capture/*.py`) | OpenFall includes Win32 GDI + SoM pixel annotator |
| Windows native client | ~15.7k total Rust (`src-tauri/src/`) | 11,669 (`clients/windows/src/*.rs`) + 8,452 (`clients/core/src/*.rs`) | Freefall splits cross-platform core from Windows WGC/UIA client |

### 2.3 Deterministic Fixture Regressions (Prior Audit) — **Not Re-Timed Here**

From the repository's existing baseline tests (re-confirmed passing in the 167-test run above):
- `draft_outcome_uses_bounded_local_evidence_before_model_done`: pauses after **1** mock provider call when a readable editor stays unchanged (vs 2 calls on pre-`732d5d7` baseline with false `Done`). Delayed update still requires **2** calls.
- `provider_history_copies_only_the_visible_tail_without_truncating_the_trace`: 50-record fixture clones only **15** `StepRecord`s for the prompt (35 fewer cloned records vs pre-`732d5d7` baseline); prompt byte count unchanged because trimming already occurred in `format_context`.

---

## 3. Freefall Benchmark & Caching Architecture — **Reported (Freefall repo)**

Freefall invests heavily in reproducible **offline** performance benchmarking so latency regressions can be caught without spending API credits:

- **[`scripts/bench_speed.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/scripts/bench_speed.py#L1-L40)** — plays recorded WAV fixtures over Freefall's real WebSocket wire into a simulated `FixtureApp` with seeded jitter and fixed stub delays (`--stt-ms`, `--ttft-ms`, `--decide-ms`, `--loop`, `--launch`, `--busy-screen`). Outputs JSON tagged `"kind": "simulator"`, `"not_a_real_model_run": true`.
- **[`benchmarks/speed-release-zero-model.json`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/benchmarks/speed-release-zero-model.json)** — **Reported (Freefall simulator, Apple M1 Pro, Python 3.11.11, 2026-12-17, stub delays 0 ms):** Freefall's own pipeline overhead for `search` action p50 = **7 ms** (done p50 = 162 ms), `answer` answer p50 = **21 ms**, `scroll` action p50 = **4 ms**, `click` action p50 = **26 ms** (p95 = 30 ms).
- **[`benchmarks/speed-release-measured-model.json`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/benchmarks/speed-release-measured-model.json)** — **Reported (Freefall simulator, stub TTFT 1200 ms, decider 400 ms, ±15% jitter):** `search` action p50 = **1,194 ms** (done p50 = 2,178 ms), `click` action p50 = **1,660 ms**, `scroll` action p50 = **6 ms** (local shortcut, 0 model calls).
- **[`benchmarks/latency/parts.json`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/benchmarks/latency/parts.json)** — **Reported (Freefall repo):**
  - **Batched AX reads (`#626`):** cut per-element AX calls from ~11 to 2; macOS test-VM table reads dropped ~2× across 6 screens (`finder-window`: 181.5 → 69.0 ms; `system-settings`: 72.8 → 41.4 ms; `fixture-main`: 6.6 → 3.4 ms).
  - **Three-stage `ChangeGate` (`#643`):** byte-equality fast path dropped idle check from 0.69 → 0.27 ms while fixing 4/8 missed small-change verdicts (typing 1 char, checkbox tick, label update) with caret-blink filtering (`CARET_W = 4`, `CARET_H = 48`).
  - **Failed experiment documented:** sending `step_done` a cropped diff region cut image size (34.3 KB → 1.2 KB) and latency (337 → 219 ms p50) on a real decider, **but dropped accuracy from 40/40 to 35/40** — rejected cleanly!
  - **Failed experiment documented:** replacing unchanged planner screenshots with text `"screen unchanged"` saved 2/8 images in no-op loops but blinded stateless planners — rejected!
  - **Busy-screen animation suppression:** skipping redundant frames when pixel changes stay inside an already-changing rect with unchanged AX table reduced frames/run on `click` from **7.7 → 5.0** and `answer` from **4.9 → 3.0**.
- **KV caching (v0.5.0 commit `548a009`) — Reported (Freefall repo):** in a paired 16-case benchmark, cached cost per task fell **42.8%** and median time fell **12.2 s → 11.6 s**.

> **Important comparability caveat:** Freefall's simulator benchmarks ran on macOS Apple M1 Pro with Python + `FixtureApp`. They are **architectural reference data**, *not* directly comparable to OpenFall's Windows GDI + UIA + live LLM latency.

---

## 4. Architectural Performance Bottlenecks: OpenFall vs Freefall

### 4.1 Fixed Sleeps & Polling Timers — **Estimated from source**

| Location | OpenFall behavior | Latency cost (source constant) | Freefall approach |
|---|---|---|---|
| `lib.rs:234-246` | `settle()` polls foreground ID/title every `16 ms` | Up to `80–900 ms` per action (`OpenApp`/`OpenUrl`: 900 ms cap, `Click`: 90 ms, `TypeText+Enter`: 180 ms) | Event-driven frame/AX arrival + bounded `readback.py` (`0.05 s` first read, `0.1 s` poll, `0.8 s` cap) |
| `lib.rs:379` | `TypeText { press_enter: true }` fixed sleep before `holds_draft` | `40 ms` fixed | Adaptive polling (`FIRST_READ_S = 0.05`, early exit on match) |
| `lib.rs:285-287` | `ensure_pill_clear_of_rect` sleep after `set_position` | `25 ms` fixed per move | Overlay sits outside capture / no pill move wait |
| `lib.rs:438` | `OpenApp` sleep after maximize | `90 ms` fixed | — |
| `input/win32.rs:175,271,274,369,378` | Smooth mouse (1–8 ms × up to 14 steps), double-click (45 ms), drag (30 + 20 ms), hotkey (12 + 12 ms) | `~18–112 ms` mouse, `45 ms` dblclick, `50 ms` drag, `24 ms` hotkey | Background mode posts window messages (0 motion delay); Drive mode posts minimal synthetic events |
| `agent/orchestrator.rs:11,423,781,800` | `CONTROL_POLL_INTERVAL_MS = 50` in `select!` for abort/refresh/confirm/pause | 0–50 ms extra abort/resume jitter + continuous wakeup timers | `asyncio.Event` / `Notify`-style wakeups |
| `agent/orchestrator.rs:346` | `pending_web_launch` full `observe_blocking()` every `200 ms` for up to 5 s | Up to **25 full captures + UIA walks + JPEG encodes** waiting for a browser tab | Lightweight window/title check until ready |
| `agent/site_search.rs:144` | `wait_for_document` polls `browser_search_loaded` every `300 ms` up to 10 s | Up to 33 COM/window scans | Event-driven / shorter backoff |
| `providers/gemini_live.rs:58-59,1076` | `drain_stale_frames` polls up to `64 × 5 ms` | Up to `320 ms` (typically 5 ms timeout on quiet socket) | Async reader task / sequence numbers |

### 4.2 COM Calls & UIA Efficiency

| Dimension | OpenFall (`src-tauri/src/uia/win32.rs`) | Freefall (`clients/windows/src/win/ax.rs`) |
|---|---|---|
| `CUIAutomation` lifetime | **Re-instantiated** via `CoCreateInstance` on every `capture_foreground_elements`, `FocusBinding::bind`, `fallback_focus_is_unsafe`, and `matches_control_at` call | **Held** on `WinAx` struct across calls |
| Cached properties | 6 properties (`ControlType`, `HasKeyboardFocus`, `Name`, `BoundingRectangle`, `IsPassword`, `ValueValue`) | 11 core + 3 optional dialog properties (`ValueValue` intentionally **excluded**) |
| Extra live COM calls per cached `edit`/`combo_box` | **3 live RPCs** inside `focused_text_input` (`CurrentIsPassword`, `GetCurrentPattern(ValuePattern)`, `CurrentIsReadOnly`) ([`uia/win32.rs#L149-L158`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/win32.rs#L149-L158)) | 1 live RPC only when `reads_value(ct, is_pw, under_pw)` is true |
| Pre-click target check | `matches_control_at` spawns COM + `ElementFromPoint` + walks up to `MAX_DEPTH` + optional `FindAllBuildCache` on container row | Live handle index stored in `WinAx.store` |
| Taskbar caching | Cached with 10 s TTL (`TASKBAR_CACHE`) — **good optimization** | Scoped strictly to target app windows (never scans taskbar) |
| Element table deltas | **None** — sends full up-to-64 formatted element list every turn | Supports `ax.elements` `unchanged: true` flag to skip unchanged tables |

### 4.3 Screen Capture, Resize, Diff & JPEG Encoding

| Stage | OpenFall | Freefall (Windows client) |
|---|---|---|
| Capture API | GDI `BitBlt` / `StretchBlt(HALFTONE)` + `GetDIBits` (CPU software scaling, primary monitor only) | `Windows.Graphics.Capture` (D3D11 free-threaded 3-buffer pool, GPU-backed, **only fires when OS reports frame change**) |
| Allocation per frame | `bgra` (`dst_w × dst_h × 4`) + `rgb` (`dst_w × dst_h × 3`) + `sample_hash_bytes` (8 KB) + `jpeg_bytes` + `jpeg_base64` | Reused D3D11 staging/stream state; WIC JPEG encoder |
| Frame diffing | Uniform 8,192-byte RGB triplet sample (`diff_threshold = 0.0012`); misses tiny 1-char changes and has no `changed_rect` | 3-stage `ChangeGate`: exact byte compare → 96×60 thumbnail mean → 4×4 cell max diff + caret-blink suppression + `changed_rect` |
| Output resolution / quality | `1024px` (`Q68`) or `1280px` (`Q74`) for Settings goals | `1280px` long edge, `Q70` |
| Annotation overhead | CPU pixel-by-pixel outlines + 5×7 glyph blits + crosshair on every frame before JPEG encode | Overlay is client-side; raw frames sent un-occluded (model reads text cleanly) |
| Dev profile optimization | `[profile.dev.package.image] opt-level = 3` in [`Cargo.toml#L14-L15`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/Cargo.toml#L14-L15) — **keep!** | WIC hardware/OS JPEG encoder |

### 4.4 Network, Token Payloads & HTTP Connection Reuse

- **HTTP pooling gap:** `GeminiNativeProvider`, `OpenAiCompatProvider`, `fetch_provider_models`, and `SttClient` each construct an independent `reqwest::Client`. For non-Live providers, `start_task` constructs a brand-new provider instance ([`lib.rs#L798`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L798)), forfeiting TCP/TLS keep-alive across tasks.
- **Image + base64 inflation:** Base64 adds **+33% wire size** over raw JPEG bytes on REST and Gemini Live JSON text frames (Freefall sends binary JPEG frames over WebSocket with a 13-byte header `>BdI`!).
- **Prompt tokens per turn (Estimated):**
  - OpenFall sends `SYSTEM_PROMPT` (~5,400 chars / ~1,300 tokens) + `format_context` (up to 64 UI elements + 15 history steps ≈ 1,500–2,500 tokens) + JPEG image (~258–765+ vision tokens depending on model tiling) **statelessly on every REST turn**.
  - Freefall v0.5.0 keeps system prompt + prefix stable for **KV/prompt caching** (reported −42.8% cached cost/task) and omits unchanged AX tables via `unchanged: true`.
- **Concurrent observation:** OpenFall runs `capture_agent_screen` and `uia::capture_for_goal` concurrently inside `std::thread::scope` ([`lib.rs#L152-L170`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L152-L170)) — **preserve this!** It hides UIA latency behind GDI capture.

### 4.5 Thread Management, Blocking Tasks & Clones

- **Per-step `spawn_blocking` threads:** `observe_blocking`, `execute_blocking`, and `wait_for_document` run cleanly on Tokio's blocking pool (never starving async I/O).
- **Audio callback allocation:** `audio/recorder.rs:306-340` allocates a fresh `Vec<f32>` per audio callback chunk on I16/U16 microphones and locks `Mutex<Vec<f32>>`.
- **Redundant clones:**
  - `observe_transition` rebuilds `Page::from_screen(before)` (`BTreeSet<(String, String, String)>` of up to 96 elements) every step instead of carrying forward the previous `after` `Page` ([`loop_detector.rs#L249-L250`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/loop_detector.rs#L249-L250)).
  - `prev_sample.lock().and_then(|g| g.clone())` clones the 8 KB sample hash vector on every `observe_once()` call ([`lib.rs#L141-L145`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L141-L145)) and again when saving it ([`lib.rs#L213-L215`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L213-L215)) — two unnecessary 8 KB copies per step.
  - `provider_history()` already fixed the full-history clone (slices tail at 15 before cloning).
- **Dedicated OS threads (healthy):** 1 hook thread (`openfall-safety-hooks`), 1 ephemeral mic thread (`openfall-audio-recorder` spawned only while recording), 1 scoped UIA thread per observation (consider reusing a persistent STA worker thread holding a single `IUIAutomation` instance!).

---

## 5. Highest-ROI Performance Improvements (Ranked)

| Priority | Change | Expected Impact | Effort |
|---|---|---|---|
| **P0** | Persist a single **STA UIA worker thread** holding a reused `IUIAutomation` instance + eliminate the 3 live COM calls inside cached `focused_text_input` | Eliminates `CoCreateInstance` overhead and cuts per-element cross-process RPCs in dense apps (**Estimated**) | Low–Med |
| **P0** | Replace `pending_web_launch` full `observe_blocking()` loop with lightweight foreground-title / browser-window check | Eliminates up to 25 wasted captures/UIA/JPEG cycles per web launch (**Estimated**) | Low |
| **P1** | Replace `CONTROL_POLL_INTERVAL_MS = 50` polling with `tokio::sync::watch` / `Notify` | Instant abort/resume/confirm wakeup; zero idle polling wakeups (**Estimated**) | Low |
| **P1** | Share a single `reqwest::Client` in `AppState` across providers, model discovery, and STT | Reuses TLS/TCP keep-alive pools across tasks (**Estimated**) | Low |
| **P1** | Adopt Freefall's **3-stage `ChangeGate`** (byte equality → thumbnail → 4×4 cells + caret filter + `changed_rect`) | Catches 1-char typing & checkbox ticks while skipping identical frames faster (**Reported in Freefall `#643`**) | Med |
| **P1** | Add **prompt/KV cache stability** (keep immutable prefix, append compact step deltas, omit unchanged AX tables) | Major input-token/cost reduction (Freefall v0.5.0 **Reported: −42.8% cached cost/task**) | Med |
| **P2** | Evaluate **`Windows.Graphics.Capture` (WGC)** + WIC JPEG encoder as primary capture path with GDI fallback | GPU-backed, change-driven capture; supports modern/hardware-accelerated windows | High |
| **P2** | Add an **offline simulator benchmark** (`bench_agent_loop`) modeled on Freefall's `scripts/bench_speed.py` | Reproducible CI-safe overhead tracking without touching the live desktop or spending tokens | Med |
| **P3** | Move `I16`/`U16` mic buffer conversion to preallocated ring buffer / post-recording conversion | Removes heap allocation + mutex contention from real-time audio callback | Low |

---

## 6. Metrics Explicitly Not Run in This Audit

The following require a disposable Windows test desktop, live provider credentials, or user permission to inject input and were **not** run:
- `cargo run --release --example bench_pipeline` (captures live desktop)
- End-to-end live LLM latency / TTFT / tokens-per-task / USD-per-task across Gemini Live, Gemini 2.5 Flash, OpenRouter, Ollama
- Peak RSS / CPU utilization during active tasks
- Multi-monitor & mixed-DPI (100% / 125% / 150% / 200%) real-app benchmarks
- Release installer (`.exe` / `.msi`) build time and binary size
