# Verification & Benchmarks Ledger

All numbers below are exact recorded outputs labeled **Measured**, **Simulator**, **Fixture**, or **Not Run**. No external messages, global keyboard/mouse input, or paid LLM calls were executed. Do not read offline test/simulator counts as a live desktop score.

---

## Next-Gen Phase 1–6 Verification Summary

### Build, Lint, Test & Fixture Matrix

| Layer | Label | Command / Target | Exact Result |
|---|---|---|---|
| Frontend bundle | Measured | `pnpm build` (`tsc && vite build`) | Exit `0`, `49` modules transformed, `dist/assets/index-BYQQYRbD.js 316.96 kB` (gzip `93.62 kB`), `2.78 s` |
| Store unit tests | Measured | `node --test tests/agentStore.test.mjs` | Exit `0`, `3/3` passed (`0` failed, `950.2111 ms`) |
| Rust unit + integration + eval | Measured | `cargo test --manifest-path src-tauri/Cargo.toml --lib --tests` | **`245/245` passed** (`211/211` lib + `13/13` `agent_integration` + `21/21` `eval_scenarios`, `0` failed; `eval_scenarios` `4.53 s`) |
| Rust strict lint | Measured | `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` | Exit `0`, **`0` warnings, `0` errors** (`1.95 s`) |
| Native WinForms UIA smoke | Fixture | `powershell.exe -NoProfile -File tests/windows/uia-fixture.ps1` | Exit `0` — `PASS: real Windows edit control identity, exact UTF-16/whitespace, second field unchanged, password/read-only flags; no protected value read or desktop input.` |
| Headless Chrome composer | Fixture | `tests/fixtures/draft-composer.html?selftest=1` (disposable temp profile) | Exit `0` — `DOM_BYTES=2844`, `DATA_TEST=passed`, `OUTPUT=Draft attempts: 2; Enter presses: 1` |
| Knowledge graph refresh | Measured | `graphify update .` (no LLM) | Exit `0` — `2,255` nodes, `4,725` edges, `124` communities (previously `1,561` / `3,182` / `88`) |

### Before/After Execution Pipeline

```mermaid
flowchart LR
  subgraph Before["Baseline (e7777ee)"]
    B1["GDI + UIA (ValuePattern 200ch)"] --> B2["5,216 / 3,805ch Duplicated Prompts"]
    B2 --> B3["Live Turn 2+ realtimeInput.video"]
    B3 --> B4["Burst SendInput + Stringly Error Match"]
  end
  subgraph After["Rebuilt (Phases 1-6)"]
    A1["CUIAutomation8 (2s) + TextPattern (65k) + RuntimeId"] --> A2["ChangeGate + Settle + CORE_SYSTEM_PROMPT (-35.2%/-28.8%)"]
    A2 --> A3["Live Turn 2+ Inline clientContent"]
    A3 --> A4["Paced SendInput + ActionOutcome + Readback + DoneGate"]
  end
  Before --> After
```

### Prompt Size Comparison (Measured, `est. tokens = chars / 4`)

| Prompt Variant | Baseline Chars | Rebuilt Chars | Est. Tokens | Delta vs Baseline |
|---|---:|---:|---:|---:|
| `CORE_SYSTEM_PROMPT` | — | `2,600` | `~650` | shared core |
| `REST general` | `5,216` | `3,378` | `~845` | **`−35.2%`** |
| `REST settings addendum` | `5,216` | `3,639` | `~910` | **`−30.2%`** |
| `REST paint addendum` | `5,216` | `3,628` | `~907` | **`−30.4%`** |
| `REST browser profile` | `5,216` | `3,655` | `~914` | **`−29.9%`** |
| `LIVE system` | `3,805` raw (`3,785` unescaped) | `2,709` | `~678` | **`−28.8%`** |

### Offline Loop Simulator (`bench_agent_loop`, **Simulator**, `DEBUG` profile)

Zero desktop input, zero network, mock env/provider:

| Metric | Exact Stdout |
|---|---:|
| `build_user_prompt(64 elems)` | `679.04 us/call (3158 chars)` |
| `ChangeGate identical 720p` | `0.33 ms/frame` |
| `ChangeGate changed 720p` | `35.76 ms/frame` |
| `ReadbackVerifier eval_once` | `5.16 us/call` |
| `Orchestrator 5-step x20` | `10.09 ms total (0.50 ms/run, 0.10 ms/step)` |

### Live Read-Only Pipeline (`bench_pipeline`, **Measured**, `DEBUG` profile)

Live screen `2560×1600` + UIA read-only (foreground window title omitted for privacy, zero input):

| Operation | Exact Stdout |
|---|---:|
| `capture_raw_screen(1024)` | `74.87 ms` |
| `finalize_jpeg(1024)` | `105.87 ms (91620 bytes)` |
| `capture_raw_screen(1280)` | `69.17 ms` |
| `finalize_jpeg(1280)` | `239.30 ms (137882 bytes)` |
| `capture_raw_screen(1440)` | `93.35 ms` |
| `finalize_jpeg(1440)` | `238.33 ms (159119 bytes)` |
| `uia_cold(96)` | `46.72 ms (27 elements)` |
| `uia_warm(96)` | `40.89 ms (27 elements)` |
| `observe_sequential(1280)` | `308.79 ms` |
| `observe_concurrent(1280)` | `325.37 ms` |

*Note: `bench_agent_loop` and `bench_pipeline` ran in `DEBUG` profile; release-mode numbers were not measured.*

---

## 20-Scenario Evaluation Suite (`src-tauri/tests/eval_scenarios.rs`)

All **21/21** tests (`s01`–`s20` + `s20b`) pass using OpenFall's real modules with deterministic mock env/providers and ephemeral `127.0.0.1` sockets for `s18`/`s19`.

| # | Scenario | Automated Test / Fixture | Live E2E |
|---:|---|---|---|
| 1 | Open Notepad and type once | `s01_open_notepad_and_type_sentence_once` (Mock) | Not run |
| 2 | EN, FR, AR + ZWJ emoji clusters | `s02_unicode_en_fr_ar_and_zwj_cluster_integrity` + `uia-fixture.ps1` | Not run |
| 3 | Windows Settings → Bluetooth read-only | `s03_settings_bluetooth_readonly_navigation` (Mock) | Not run |
| 4 | Find current display refresh rate | `s04_find_display_refresh_rate` (Mock) | Not run |
| 5 | Browser search single encoded URL | `s05_browser_search_single_encoded_url` (Mock) | Not run |
| 6 | Dynamic content focus transition | `s06_dynamic_focus_transition_is_progress` (Mock) | Not run |
| 7 | Contenteditable `[FOCUSED]` marker | `s07_contenteditable_composer_focused_prompt_marker` + Chrome fixture | Not run |
| 8 | Electron `Document`/`TextPattern` composer | `s08_electron_composer_known_empty_vs_unavailable` (Mock) | Not run |
| 9 | Antigravity ignored-input safe pause | `s09_ignored_input_composer_contradicted_no_duplicate_no_enter` (Mock) | Not run |
| 10 | Element move / `RuntimeId` recovery | `s10_element_move_and_runtime_id_stale_target_recovery` (Mock) | Not run |
| 11 | Focus loss / same-title split-pane switch | `s11_window_focus_loss_and_same_title_split_pane_switch` (Mock) | Not run |
| 12 | Settling + caret blink + stale→updated readback | `s12_loading_settle_caret_suppression_and_stale_to_updated_readback` (Mock) | Not run |
| 13 | Already-completed & `DoneGate` vetoes | `s13_already_completed_and_done_gate_vetoes` (Mock) | Not run |
| 14 | Per-field duplicate text prevention | `s14_duplicate_text_prevention_scoped_per_field` (Mock) | Not run |
| 15 | Double-Esc abort + `ACTIVE_LOST` fail-safe | `s15_double_esc_abort_and_watchdog_failsafe` (Mock) | Not run |
| 16 | Human mouse takeover (`OPENFALL_EVENT_TAG`) | `s16_human_mouse_takeover_event_tag_isolation` (Mock) | Not run |
| 17 | Invalid JSON + field-specific retry | `s17_invalid_model_response_and_validate_action_recovery` (Mock) | Not run |
| 18 | 429 retry + `thinkingConfig` 400 fallback | `s18_provider_429_retry_and_thinking_config_400_fallback` (Loopback) | Not run |
| 19 | Disconnected network graceful failure | `s19_disconnected_network_graceful_failure` (Loopback) | Not run |
| 20 | Multi-step security fence, hard-deny, confirm & CSP | `s20_multistep_security_fence_hard_deny_confirm_and_csp` + `s20b_not_run_outcome_does_not_count_as_executed` | Not run |

---

## Historical Baseline Comparison (`187a2572` → `732d5d7`)

Prior baseline verification preserved for traceability (synthetic text, mock env/inputs):

| Scripted condition | Baseline (`187a2572`) | Updated (`732d5d7`) |
|---|---|---|
| Known editor stays empty after one typing attempt; planner says Done | **Done**, 2 provider decisions, 1 input attempt | **Paused**, 1 provider decision, 1 input attempt, no Enter |
| Known editor starts as `old`; stale first read; following read shows `old Bonjour` | Done, 2 provider decisions, 1 input attempt (no wait) | Done, 2 provider decisions, 1 input attempt; delayed value observed |
| 50 trace records | Full trace cloned per request | 15 cloned for provider, 50 retained for UI |

Prior Freefall comparator smoke (`fa158a33c32015ba89e0bc81e23e38678ca09824` `done_recheck.retyped` in isolated offline Python): 3/3 assertions passed (two Ctrl+End appends flagged contradiction; select-all replacement allowed; first append allowed).

---

## Honest Limitations (Not Run)

- **No paid live-provider benchmark** (no real Gemini/OpenRouter/OpenAI API spend, latency p95, or live token bill measurement).
- **No live Antigravity build verification** (no live third-party Electron/Antigravity GUI driving).
- **No live global desktop input E2E** (no injected double-Esc, real mouse takeover, or live messaging).
- **No release-mode benchmark profile** (both examples above measured in `DEBUG`).
- **No full multi-monitor rewrite, WGC capture replacement, or OS OCR benchmark.**

For a live provider comparison, use a disposable Windows account or VM, a spend-capped test key, and unsent drafts only.
