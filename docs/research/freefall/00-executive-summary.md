# 00 — Executive Summary: OpenFall × Freefall Next-Gen Research

> **Status:** Research, Architecture & **Phases 1–6 Implementation Complete** (docs `01`–`12` verified against pinned SHAs; Phase 6A UI, Phase 6B 20-scenario eval & benchmarks, and Phase 6C doc/graph sync complete; final release gate runs next).
>
> **Pinned Sources:**
> - **OpenFall baseline** (Apache-2.0): [`e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9`](https://github.com/outhmanlahdili/OpenFall/tree/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9) (tag `baseline-pre-nextgen`)
> - **Freefall reference** (MIT, v0.6.0): [`fa158a33c32015ba89e0bc81e23e38678ca09824`](https://github.com/walidboulanouar/freefall/tree/fa158a33c32015ba89e0bc81e23e38678ca09824)
>
> **Navigation:** [Comparison Matrix (11)](11-comparison-matrix.md) • [Rebuild Strategy & Plan (12)](12-rebuild-strategy.md) • [Verification Ledger (13)](13-testing-and-benchmarks.md) • [Implementation Report (14)](14-implementation-report.md)

---

## Strategic Decision

**Keep OpenFall's single-process Tauri v2 / Rust / React 19 architecture. Do NOT rewrite or port Freefall's Python brain.**

Source inspection of Freefall v0.6.0 revealed a sharp platform asymmetry: Freefall is **macOS-first** (`app/` SwiftUI client), while `clients/windows/` is a headless CLI with no overlay, no voice, no GUI, and explicitly refuses `--mode drive` (`clients/core/src/runner.rs:78-80`). OpenFall already had the stronger native Windows product shell (`PillWindow`, click-through `OverlayWindow`, `Ctrl+Space` voice, Windows Credential Manager `KeyVault`, Gemini Live session reuse, and 167/167 passing baseline tests).

Freefall's headline reliability leap (`25.5%` / 30 strict false dones in v0.3.1 → `93.2%` / **1/412 strict FD** in v0.6.0, upstream-reported) came **not** from a smarter model or a dual-process split, but from four engineering disciplines OpenFall has now cleanly re-implemented inside `src-tauri/src/` under Freefall's MIT license: **deterministic readback & completion gates, adaptive settling, hard local safety boundaries, and KV-cache / prompt discipline.**

---

## Four Root Causes Uncovered & Addressed

### 1. Problem A — Rich `ContentEditable` / Electron Composers ("clicks input, cannot type")
Baseline commits `187a257` and `732d5d7` fixed missing focus reporting, live `FocusBinding` (`CompareElements`), `press_enter=true` refusal on unverified fields, and draft trace redaction. Antigravity, VS Code, Slack, and web chat composers still broke because baseline excluded `Document`/`Group`/`Custom`/`Pane`, read `ValuePattern` only (capped at `200` chars), lacked `CUIAutomation8` timeouts and `GetRuntimeId()`, and sent `64`-event `SendInput` bursts. **Rebuilt:** persistent `CUIAutomation8` (`2000 ms` timeouts), `GetFocusedElement()`, `GetRuntimeId()`, `Document`/`Group`/`Custom`/`Pane` + `IUIAutomationTextPattern` (`65_536` chars), bounded foreground-only `SetFocus()` fallback, and cluster-atomic `15 ms`-paced `SendInput`.

### 2. Gemini Live Turn 2+ Frame Ordering Bug
Baseline `GeminiLiveProvider::desktop_turn()` sent Turn 1 screenshots inline via `clientContent.inlineData`, but sent Turn 2+ via `realtimeInput.video` alongside `toolResponse`. Freefall documents (`gemini_live.py:718-726`) non-deterministic ordering (**0/4 vs 4/4 pointing accuracy** when inline). **Rebuilt:** Turn 2+ screenshots now travel inline via `clientContent.turns[0].parts[0].inlineData` (`turnComplete: false`) before `toolResponse`, with `x-goog-api-key` handshake attempt and `contextWindowCompression` retry fallback.

### 3. Critical Safety, Privacy & Watchdog Gaps
Source audit (`08`, `10`) identified concrete security defects, now closed:
- **Blanket `AllowTask` boolean** replaced with `RiskClass`-scoped `allow_task_risks: BTreeSet<RiskClass>`.
- **`ClickXy` / modal / shell gaps** closed with `uia::hit_test_risk_context` (`dialog_text`), confirmation on shell launchers, and a non-overridable caret/ZWSP-normalized hard-deny tier.
- **Password cache leak** closed by removing `UIA_ValueValuePropertyId` from `CacheRequest` and adding a 40-ancestor fail-closed `is_password_or_under` check.
- **Foreground-only privacy check** upgraded to pre- & post-capture visible-window executable-name blackout + in-memory `TypedSecretScrubber`.
- **Watchdog & WebView2** hardened with `OPENFALL_EVENT_TAG`, atomic hook counters, `ACTIVE_LOST` fail-safe abort, strict CSP (`default-src 'self'; ...`), and split per-window capabilities (`default`/`pill`/`overlay`/`settings`).

### 4. Wasted Tokens, Prompt Drift & Missing KV-Cache / Telemetry
Duplicated `SYSTEM_PROMPT` (`5,216` chars) and `LIVE_SYSTEM_PROMPT` (`3,805` raw / `3,785` unescaped chars) have been unified into **`CORE_SYSTEM_PROMPT` (`2,600` chars / ~650 est. tokens)** + thin REST/Live adapters + conditional Paint/Settings/Browser addenda, `<untrusted_ui>` fences with `sanitize_ui_text()`, inline `[FOCUSED]`, and `TaskState`. `shared_http_client()` pooling, `thinkingConfig` / Ollama `think: false` / OpenRouter `reasoning` strip-and-retry, and `UsageStats` parsing are now wired.

---

## Final Verified Phase 1–6 Results

| Layer | Label | Exact Result |
|---|---|---|
| Frontend build (`pnpm build`) | Measured | Exit `0` — `49` modules, `dist/assets/index-BYQQYRbD.js 316.96 kB` (gzip `93.62 kB`), `2.78 s` |
| Frontend store tests (`node --test tests/agentStore.test.mjs`) | Measured | Exit `0` — **`3/3` passed** (`950.21 ms`) |
| Rust tests (`cargo test --manifest-path src-tauri/Cargo.toml --lib --tests`) | Measured | **`245/245` passed** (`211` lib + `13` `agent_integration` + `21` `eval_scenarios`, `0` failed) |
| Rust lint (`cargo clippy --all-targets -- -D warnings`) | Measured | Exit `0` — **`0` warnings, `0` errors** (`1.95 s`) |
| Native Windows UIA (`tests/windows/uia-fixture.ps1`) | Fixture | Exit `0` — real WinForms identity, UTF-16/whitespace, read-only/password flags, zero desktop input |
| Headless Chrome (`draft-composer.html?selftest=1`) | Fixture | Exit `0` — `data-test="passed"`, `Draft attempts: 2; Enter presses: 1` |
| `bench_agent_loop` (5-step × 20, `DEBUG`) | Simulator | `10.09 ms` total (`0.50 ms/run`, `0.10 ms/step`); `ChangeGate` identical `0.33 ms`, changed `35.76 ms` |
| `bench_pipeline` (read-only `2560×1600`, `DEBUG`) | Measured | `capture_raw_screen(1024)` `74.87 ms`, `finalize_jpeg(1024)` `105.87 ms` (`91,620 B`), `uia_warm(96)` `40.89 ms` |
| Prompt size (`REST general` / `LIVE system`) | Measured | **`3,378` chars (`−35.2%` vs `5,216`)** / **`2,709` chars (`−28.8%` vs `3,805`)** |
| Knowledge graph (`graphify update .`, no LLM) | Measured | Exit `0` — **`2,255` nodes, `4,725` edges, `124` communities** |

*Doc drift flagged at baseline is now resolved (`AGENTS.md`: 19 IPC commands, `44px` inside `60px` pill, new modules & invariants; `README.md`: `pill` `contentProtected: false` vs `overlay` `true`; `graphify-out/` refreshed).*

## Honest Limitations & Out-of-Scope

- **No paid live-provider benchmark** (no real-world API cost/accuracy/latency p95 run).
- **No live Antigravity build verification** (tested via synthetic UIA/Chrome fixtures and deterministic mock orchestrator only).
- **No full multi-monitor rewrite** (`MOUSEEVENTF_VIRTUALDESK` deferred).
- **No `Windows.Graphics.Capture` (WGC) replacement** (GDI `BitBlt` retained).
- **No OS-level OCR dependency** (`Windows.Media.Ocr` / Tesseract not added).
- **No mandatory second `Decider`/paid verifier, Python sidecar, multi-action streaming, or `onnx-asr` bundling.**

See [`13-testing-and-benchmarks.md`](13-testing-and-benchmarks.md) for full stdout tables and the 20-scenario matrix, and [`14-implementation-report.md`](14-implementation-report.md) for the complete module-by-module report.
