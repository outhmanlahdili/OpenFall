# Graph Report - OpenFall  (2026-12-31)

## Corpus Check
- 86 files · ~130,753 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 3 file(s) not represented in the graph (top: (none) 2, .ico 1)

## Summary
- 2255 nodes · 4725 edges · 124 communities (115 shown, 9 thin omitted)
- Extraction: 95% EXTRACTED · 5% INFERRED · 0% AMBIGUOUS · INFERRED: 250 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `e7777ee2`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- SettingsWindow.tsx
- AgentOrchestrator
- lib.rs
- gemini_live.rs
- uia/win32.rs
- Privacy Blocklist & Integration Tests
- Win32 Input & App Launcher
- GitHub Release Workflow
- Frontend Package Config
- Win32 GDI BitBlt Capture
- Speech-to-Text Client
- GitHub CI Workflow
- Win32 Hook Constants
- Screen Frame Processing
- input/mod.rs
- Settings Store & KeyVault
- AgentAction Enum
- Set-of-Mark Frame Annotator
- Tauri Configuration
- loop_detector.rs
- TypeScript Config
- audio/mod.rs
- .run_task
- hotkey
- .new
- PillWindow.tsx
- Safety Watchdog Lifecycle
- duration
- prompts.rs
- ObservedScreen
- send_inputs
- providers/mod.rs
- gemini.rs
- App.tsx
- AgentPhase State Enum
- MockEnv
- Low-Level Hook Callbacks
- orchestrator.rs
- uia/mod.rs
- openai_compat.rs
- tauri.ts
- capture_agent_screen
- STT Provider Variants
- Tauri Capabilities
- AgentEnvironment
- settle.rs
- OpenFall Crate
- ConfirmModal.tsx
- bench_agent_loop.rs
- UiElement
- RawScreenCapture
- OpenFall
- Contributing to OpenFall
- The 10 Standardized Benchmark Tasks
- .execute_outcome
- [0.1.0]
- FocusBinding
- 00-executive-summary.md
- bug_report.md
- Security Policy
- privacy.rs
- OpenFall — Phase 0 Research & Architecture Benchmarks
- PULL_REQUEST_TEMPLATE.md
- .new
- OpenFall — Deep Research: Open-Source Skydive Alternatives
- feature_request.md
- collect_elements_from_hwnd
- plan_type_text_events
- AGENTS.md — OpenFall
- OpenFall Windows Desktop Benchmark Suite
- TraceDrawer.tsx
- interactive_role
- Freefall Repository Analysis & Licensing Audit
- System Architecture: Freefall, Current OpenFall, and Proposed Target
- 2. Stage-by-Stage Trace & OpenFall Comparison
- 04 — Computer Vision, Observation Pipeline & Screen Grounding
- EvalEnv
- 4. Deep-Dive Technical Comparison
- 07 — Prompt Engineering & Tool Declarations: Freefall v0.6.0 vs OpenFall
- 09 — Performance Architecture & Read-Only Measurements
- 10 — Safety, Privacy & Reliability Audit
- safety/mod.rs
- is_window_eligible_for_maximize
- eval_scenarios.rs
- GeminiLiveConfig
- done_gate.rs
- readback.rs
- 12 — Rebuild Strategy & Phase 1–6 Implementation Plan
- VoiceController
- NotRunReason
- GeminiLiveProvider
- Value
- 2. Subsystem-by-Subsystem Audit
- IUIAutomation
- KeyVault
- read_control
- make_screen
- ScriptedProvider
- run
- agent/mod.rs
- targets_slot
- TypedSecretScrubber
- 00 — Executive Summary: OpenFall × Freefall Next-Gen Research
- classify_voice_intent
- start_hooks
- type_text_paced
- RiskClass
- 1. Repository Overview & Inventory
- overlay.json
- pill.json
- settings.json
- AtomicBool
- exceeds_distance
- 2. Deep Audit of OpenFall Safety & Privacy Controls
- Verification ledger
- 2. Manifests, Dependency Hygiene & Build Gates
- ConfirmDecision
- HookGuard
- should_reset_session_for_turn
- CachedTaskbar

## God Nodes (most connected - your core abstractions)
1. `AgentAction` - 76 edges
2. `UiElement` - 46 edges
3. `AgentOrchestrator` - 40 edges
4. `AgentEnvironment` - 33 edges
5. `EvalEnv` - 30 edges
6. `WindowsAgentEnv` - 29 edges
7. `ObservedScreen` - 28 edges
8. `SettingsWindow()` - 26 edges
9. `MockEnv` - 24 edges
10. `parse_action_json()` - 24 edges

## Surprising Connections (you probably didn't know these)
- `6-Phase Implementation Roadmap` --references--> `VerificationStatus`  [INFERRED]
  docs/research/freefall/00-executive-summary.md → src/lib/types.ts
- `Stage 3: Memory, Task Context & AX-Tree Diffing` --references--> `StepRecord`  [INFERRED]
  docs/research/freefall/03-agent-execution-loop.md → src/lib/types.ts
- `2. Side-by-Side Architecture Comparison` --references--> `StepRecord`  [INFERRED]
  docs/research/freefall/07-prompt-engineering.md → src/lib/types.ts
- `2.3 Deterministic Fixture Regressions (Prior Audit) — **Not Re-Timed Here**` --references--> `StepRecord`  [INFERRED]
  docs/research/freefall/09-performance.md → src/lib/types.ts
- `Phase 1 — Shared Types, `CUIAutomation8`, `RuntimeId` & Problem A Core` --references--> `StepRecord`  [INFERRED]
  docs/research/freefall/12-rebuild-strategy.md → src/lib/types.ts

## Import Cycles
- 1-file cycle: `src-tauri/src/lib.rs -> src-tauri/src/lib.rs`
- 1-file cycle: `src-tauri/src/safety/privacy.rs -> src-tauri/src/safety/privacy.rs`
- 2-file cycle: `src-tauri/src/agent/orchestrator.rs -> src-tauri/src/agent/readback.rs -> src-tauri/src/agent/orchestrator.rs`
- 2-file cycle: `src-tauri/src/uia/mod.rs -> src-tauri/src/uia/win32.rs -> src-tauri/src/uia/mod.rs`
- 2-file cycle: `src-tauri/src/agent/done_gate.rs -> src-tauri/src/agent/mod.rs -> src-tauri/src/agent/done_gate.rs`
- 2-file cycle: `src-tauri/src/agent/done_gate.rs -> src-tauri/src/agent/orchestrator.rs -> src-tauri/src/agent/done_gate.rs`
- 2-file cycle: `src-tauri/src/agent/mod.rs -> src-tauri/src/agent/orchestrator.rs -> src-tauri/src/agent/mod.rs`
- 2-file cycle: `src-tauri/src/agent/mod.rs -> src-tauri/src/agent/readback.rs -> src-tauri/src/agent/mod.rs`
- 2-file cycle: `src-tauri/src/agent/loop_detector.rs -> src-tauri/src/agent/mod.rs -> src-tauri/src/agent/loop_detector.rs`
- 2-file cycle: `src-tauri/src/agent/loop_detector.rs -> src-tauri/src/agent/orchestrator.rs -> src-tauri/src/agent/loop_detector.rs`
- 2-file cycle: `src-tauri/src/providers/gemini.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini.rs`
- 2-file cycle: `src-tauri/src/providers/gemini_live.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini_live.rs`
- 2-file cycle: `src-tauri/src/providers/mod.rs -> src-tauri/src/providers/openai_compat.rs -> src-tauri/src/providers/mod.rs`
- 2-file cycle: `src-tauri/src/safety/mod.rs -> src-tauri/src/safety/privacy.rs -> src-tauri/src/safety/mod.rs`
- 2-file cycle: `src-tauri/src/audio/mod.rs -> src-tauri/src/audio/stt.rs -> src-tauri/src/audio/mod.rs`
- 2-file cycle: `src-tauri/src/audio/mod.rs -> src-tauri/src/audio/recorder.rs -> src-tauri/src/audio/mod.rs`
- 2-file cycle: `src-tauri/src/capture/mod.rs -> src-tauri/src/capture/win32.rs -> src-tauri/src/capture/mod.rs`
- 3-file cycle: `src-tauri/src/providers/gemini.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini_live.rs -> src-tauri/src/providers/gemini.rs`
- 3-file cycle: `src-tauri/src/providers/gemini_live.rs -> src-tauri/src/providers/prompts.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini_live.rs`
- 3-file cycle: `src-tauri/src/providers/gemini.rs -> src-tauri/src/providers/openai_compat.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini.rs`

## Communities (124 total, 9 thin omitted)

### Community 0 - "SettingsWindow.tsx"
Cohesion: 0.13
Nodes (31): Adapt, Phase 3 — Safety Hardening, Privacy Blackout, Watchdog Fail-Safe & WebView2 CSP, deleteApiKey(), getAgentStatus(), getSettings(), hasApiKey(), isTauriRuntime(), listProviderModels() (+23 more)

### Community 1 - "AgentOrchestrator"
Cohesion: 0.12
Nodes (6): AgentOrchestrator, now_ms(), provider_history_copies_only_the_visible_tail_without_truncating_the_trace(), queued_input_respects_pause_resume_stop_and_takeover(), StepRecord, stopping_interrupts_in_flight_provider()

### Community 2 - "lib.rs"
Cohesion: 0.08
Nodes (25): AppState, compute_non_overlapping_pill_pos(), delete_api_key(), find_preset(), get_agent_status(), get_or_build_provider(), get_settings(), list_provider_models() (+17 more)

### Community 3 - "gemini_live.rs"
Cohesion: 0.09
Nodes (19): as_i64_tolerant(), CONNECT_TIMEOUT, draining_preserves_quota_without_echoing_server_data(), format_quota_cooldown(), is_quota_error(), live_provider_rejects_credentialed_or_query_base_urls(), MAX_REUSED_TURNS, MAX_STALE_DRAIN_FRAMES (+11 more)

### Community 4 - "uia/win32.rs"
Cohesion: 0.03
Nodes (9): MAX_DEPTH, MAX_DIALOG_ANCESTORS, MAX_DIALOG_TEXT_CHARS, MAX_FIND_ALL_SCAN, MAX_NAME_CHARS, MAX_PASSWORD_ANCESTORS, MAX_VISITED_NODES, TASKBAR_CACHE_TTL (+1 more)

### Community 5 - "Privacy Blocklist & Integration Tests"
Cohesion: 0.05
Nodes (19): double_esc_emergency_abort_stops_mid_task(), end_to_end_multi_step_task_with_json_recovery(), high_risk_confirm_allow_once_allow_task_and_cancel(), malformed_model_json_transitions_to_error(), RawOutputProvider, RichTestEnv, screen(), ScriptedExecEnv (+11 more)

### Community 6 - "Win32 Input & App Launcher"
Cohesion: 0.05
Nodes (11): has_shell_metachar(), open_app(), open_url(), CREATE_NO_WINDOW, find_installed_app_exe(), find_latest_discord_exe(), open_app(), open_url() (+3 more)

### Community 7 - "GitHub Release Workflow"
Cohesion: 0.07
Nodes (29): env, CARGO_TERM_COLOR, GITHUB_TOKEN, jobs, release-windows, name, on, push (+21 more)

### Community 8 - "Frontend Package Config"
Cohesion: 0.06
Nodes (39): dependencies, @fontsource-variable/inter@^6.0.2, @hugeicons/react@^1.1.11, react@^19.1.0, react-dom@^19.1.0, @tauri-apps/api@^2.5.0, zustand@^5.0.5, description (+31 more)

### Community 9 - "Win32 GDI BitBlt Capture"
Cohesion: 0.05
Nodes (5): BitmapGuard, DPI_INIT, MemoryDcGuard, ScreenDcGuard, SelectedObjectGuard

### Community 10 - "Speech-to-Text Client"
Cohesion: 0.08
Nodes (24): format_stt_http_error(), formats_stt_http_errors_with_cooldown_and_redaction(), gemini_stt_skips_thought_parts_and_reports_block_reason(), GEMINI_TRANSCRIPTION_PROMPT, GeminiCandidate, GeminiContent, GeminiPart, GeminiPromptFeedback (+16 more)

### Community 11 - "GitHub CI Workflow"
Cohesion: 0.08
Nodes (25): concurrency, cancel-in-progress, group, env, CARGO_TERM_COLOR, jobs, windows-ci, name (+17 more)

### Community 12 - "Win32 Hook Constants"
Cohesion: 0.08
Nodes (5): DOUBLE_ESC_WINDOW_MS, LAST_ESC_MS_PLUS_1, MOUSE_ANCHOR_POS, MOUSE_TAKEOVER_PX, USER_INPUT_COUNT

### Community 13 - "Screen Frame Processing"
Cohesion: 0.16
Nodes (14): bgra_to_rgb(), build_raw_capture(), build_raw_capture_prescaled(), clear_sensitive_zeroes_pixels_and_hash(), compute_sample_hash(), converts_bgra_to_rgb(), DEFAULT_BYTE_TOLERANCE, detects_frame_diff_ratio() (+6 more)

### Community 14 - "input/mod.rs"
Cohesion: 0.08
Nodes (39): chromium_profile_handles_unicode_emails_space_flag_and_tight_fuzzy(), DEFAULT_TYPE_CHUNK_CLUSTERS, detects_embedded_newlines_for_single_line_guard(), detects_win_up_maximize_hotkey_strictly(), fuzzy_profile_matches(), has_embedded_newline(), is_combining_or_extend(), is_regional_indicator() (+31 more)

### Community 15 - "Settings Store & KeyVault"
Cohesion: 0.12
Nodes (12): AppSettings, CURRENT_SETTINGS_SCHEMA_VERSION, settings_store_clamps_numeric_fields_on_load_and_save(), settings_store_concurrent_saves_leave_valid_json_and_no_tmp_files(), settings_store_corrupt_json_backs_up_and_warns(), settings_store_loads_utf8_bom_json(), settings_store_missing_file_returns_defaults(), settings_store_partial_json_fills_defaults() (+4 more)

### Community 16 - "AgentAction Enum"
Cohesion: 0.08
Nodes (19): AgentAction, AskUser, ClickElement, ClickXy, Done, DoubleClickXy, Drag, Fail (+11 more)

### Community 17 - "Set-of-Mark Frame Annotator"
Cohesion: 0.22
Nodes (23): annotate_frame(), annotate_frame_draws_ruler_elements_and_cursor(), annotate_frame_handles_empty_and_out_of_bounds_safely(), annotate_frame_highlights_focused_text_input_with_sky400_ring_and_badge(), annotate_frame_skips_collapsed_offscreen_badges_and_uses_dark_digits(), annotate_frame_uses_is_taskbar_flag_not_y_threshold(), DIGITS_5X7, draw_cursor_crosshair() (+15 more)

### Community 18 - "Tauri Configuration"
Cohesion: 0.11
Nodes (18): app, security, windows, withGlobalTauri, build, beforeBuildCommand, beforeDevCommand, devUrl (+10 more)

### Community 19 - "loop_detector.rs"
Cohesion: 0.07
Nodes (37): action_bucket_signature(), blocks_blind_xy_guesses_after_two_stalled_coordinate_clicks(), browser_minor_click_churn_does_not_reset_stalled_clicks(), canonical_app_launch_key(), canonicalizes_app_launch_aliases_and_uses_word_boundaries(), caps_history_at_twelve(), contains_word_ci(), DEAD_ACTION_THRESHOLD (+29 more)

### Community 20 - "TypeScript Config"
Cohesion: 0.11
Nodes (17): compilerOptions, allowImportingTsExtensions, isolatedModules, jsx, lib, module, moduleDetection, moduleResolution (+9 more)

### Community 21 - "audio/mod.rs"
Cohesion: 0.09
Nodes (19): downsample_48k_stereo_and_44k1_mono_to_16k(), downsample_averages_stereo_and_preserves_16k_length(), downsample_handles_empty_and_zero_params(), encode_wav_writes_valid_16k_mono_pcm_header_and_samples(), rms_level_handles_empty_silence_signal_and_clamping(), append_capped(), append_capped_respects_limit(), boxcar_downsampling_averages_impulse_instead_of_dropping_it() (+11 more)

### Community 22 - ".run_task"
Cohesion: 0.24
Nodes (18): allow_task_is_scoped_to_risk_class(), blocks_fourth_unchanged_click_and_over_budget_actions(), confirmation_request_includes_resolved_target_label(), direct_search_opens_one_url_and_stops_even_if_a_folder_has_focus(), discards_action_planned_before_pause(), done_gate_rejects_premature_done_once_and_delivers_steering_note(), draft_outcome_uses_bounded_local_evidence_before_model_done(), happy_path_multi_step_completion() (+10 more)

### Community 23 - "hotkey"
Cohesion: 0.19
Nodes (12): hotkey(), is_extended_vk(), press_key(), type_text(), hotkey(), key_flags_for_vk(), key_input(), ModifierGuard (+4 more)

### Community 24 - ".new"
Cohesion: 0.29
Nodes (5): double_esc_ignores_slow_presses(), double_esc_resets_instead_of_firing_if_clock_goes_backwards(), double_esc_triggers_on_exact_boundary_and_resets(), double_esc_triggers_within_window(), DoubleEscDetector

### Community 25 - "PillWindow.tsx"
Cohesion: 0.14
Nodes (21): ConfirmModal(), openSettingsWindow(), pauseTask(), resizePill(), respondConfirmation(), resumeTask(), startTask(), startVoiceRecording() (+13 more)

### Community 26 - "Safety Watchdog Lifecycle"
Cohesion: 0.14
Nodes (4): active_lost_fail_safe_aborts_and_notifies_when_armed(), handle_hook_thread_exit(), SafetyWatchdog, watchdog_abort_lifecycle()

### Community 27 - "duration"
Cohesion: 0.28
Nodes (3): fmt_ms(), main(), median()

### Community 28 - "prompts.rs"
Cohesion: 0.08
Nodes (37): ModelRequest, BROWSER_PROFILE_ADDENDUM, build_live_user_prompt(), build_rest_system_prompt(), build_user_prompt_includes_task_state_focused_value_states_and_fences(), conditional_addenda_gate_strictly_by_goal_and_window(), CORE_SYSTEM_PROMPT, core_system_prompt_budget_and_parity() (+29 more)

### Community 29 - "ObservedScreen"
Cohesion: 0.23
Nodes (7): ObservedScreen, ReadbackResult, folder_or_unsubmitted_text_cannot_verify_a_search(), has_browser_tab(), search_encodes_only_the_requested_query(), SiteSearch, matches_search_url()

### Community 30 - "send_inputs"
Cohesion: 0.13
Nodes (22): click(), click_at_cursor(), drag(), maps_physical_to_absolute_mouse_coords(), MouseButton, Left, Middle, Right (+14 more)

### Community 31 - "providers/mod.rs"
Cohesion: 0.15
Nodes (22): clean_openrouter_label(), cooldown_and_advice_classify_quota_overload_and_vision_errors(), extract_cooldown_secs(), failure_advice(), fetch_provider_models(), http_failure(), is_quota_exhausted_body(), is_zero_price() (+14 more)

### Community 32 - "gemini.rs"
Cohesion: 0.11
Nodes (13): empty_gemini_candidates_returns_recoverable_parse_error(), extract_gemini_text(), extract_gemini_usage(), GeminiNativeProvider, MAX_ATTEMPTS, maybe_strip_unsupported_config(), parses_gemini_usage_metadata(), thinking_config_and_400_strip_retry_logic() (+5 more)

### Community 33 - "App.tsx"
Cohesion: 0.29
Nodes (7): react, App(), resolveRole(), WindowRole, onEvent(), ClickRipple, OverlayWindow()

### Community 34 - "AgentPhase State Enum"
Cohesion: 0.17
Nodes (11): AgentPhase, Acting, Confirming, Done, Error, Idle, Listening, Observing (+3 more)

### Community 35 - "MockEnv"
Cohesion: 0.18
Nodes (3): ActiveGuard, ConfirmRequest, MockEnv

### Community 36 - "Low-Level Hook Callbacks"
Cohesion: 0.24
Nodes (7): keyboard_hook_proc(), mouse_hook_proc(), pack_point(), post_quit(), record_esc_press(), unpack_point(), current_timestamp_ms()

### Community 37 - "orchestrator.rs"
Cohesion: 0.20
Nodes (11): browser_name_in_document_or_other_browser_tab_is_not_completion(), CONTROL_FALLBACK_POLL_MS, DEFAULT_MAX_STEPS, DISPATCH_CANCELLED, draft_value_unchanged(), focused_field_switch_is_progress_but_geometry_or_id_churn_is_not(), generalized_completion_verifies_read_only_goals_without_hardcoding(), goal_visibly_satisfied() (+3 more)

### Community 38 - "uia/mod.rs"
Cohesion: 0.13
Nodes (24): compatible_target_handles_wrappers_hover_drift_and_rejects_mismatch(), enter_requires_the_exact_new_draft_in_the_original_readable_field(), filter_and_dedup_elements(), filter_dedups_near_centers_prefers_named_caps_and_renumbers(), filter_drops_empty_non_inputs_and_keeps_empty_edits(), filter_drops_giant_and_tiny_rects(), is_compatible_target(), make_el() (+16 more)

### Community 39 - "openai_compat.rs"
Cohesion: 0.12
Nodes (20): detects_local_hosts_and_assigns_timeouts(), is_local_host(), request_timeout_for(), adjusts_openrouter_mandatory_reasoning_and_strips_ollama_think(), applies_kimi_temperature_and_cache_key_rules(), empty_openai_content_is_recoverable_and_refusal_is_reported(), extract_inline_error(), extract_openai_message_content() (+12 more)

### Community 40 - "tauri.ts"
Cohesion: 0.27
Nodes (17): 1. Executive Summary, ConfirmModalProps, DEFAULT_PRESETS, DEFAULT_SETTINGS, DEFAULT_STATUS, OpenFallEventMap, AgentStatus, AppSettings (+9 more)

### Community 41 - "capture_agent_screen"
Cohesion: 0.20
Nodes (10): current_timestamp_ms(), ensure_dpi_aware(), foreground_title(), get_screen_dimensions(), target_dimensions(), capture_agent_screen(), ensure_dpi_aware(), foreground_window_title() (+2 more)

### Community 42 - "STT Provider Variants"
Cohesion: 0.29
Nodes (4): SttProvider, GeminiFlashAudio, GroqWhisper, OpenAiCompatWhisper

### Community 43 - "Tauri Capabilities"
Cohesion: 0.33
Nodes (5): description, identifier, permissions, $schema, windows

### Community 44 - "AgentEnvironment"
Cohesion: 0.12
Nodes (8): AgentEnvironment, execute_blocking(), format_action_detail(), resolve_target_label(), resolve_target_runtime_id(), trace_action_detail(), typed_content_is_not_echoed_into_trace_but_approval_is_informed(), abort_notify()

### Community 45 - "settle.rs"
Cohesion: 0.06
Nodes (43): CARET_MAX_H, CARET_MAX_W, CELL_SIZE, ChangeGate, ChangeVerdict, DEFAULT_MAD_THRESHOLD, diff_bounding_rect(), downsample_thumb_into() (+35 more)

### Community 49 - "ConfirmModal.tsx"
Cohesion: 0.32
Nodes (7): @hugeicons/core-free-icons@^4.5.2, @hugeicons/core-free-icons, ModelPicker(), handleOptionKeyDown(), selectModel(), ModelPickerProps, ModelOption

### Community 50 - "bench_agent_loop.rs"
Cohesion: 0.09
Nodes (7): approx_tokens(), BASELINE_LIVE_SYSTEM_CHARS, BASELINE_REST_SYSTEM_CHARS, main(), MockEnv, MockProvider, build_live_system_prompt()

### Community 51 - "UiElement"
Cohesion: 0.13
Nodes (14): find_focused_editable(), capture_for_goal(), capture_foreground_elements(), EditableKind, None, TextPattern, UnknownEditable, ValuePattern (+6 more)

### Community 52 - "RawScreenCapture"
Cohesion: 0.16
Nodes (11): build_captured_frame(), builds_jpeg_frame_and_detects_change(), capture_raw_screen(), capture_screen(), captured_frame_clear_sensitive_and_take_sample_hash_work(), CapturedFrame, RawScreenCapture, zero_sensitive_bytes() (+3 more)

### Community 53 - "OpenFall"
Cohesion: 0.17
Nodes (12): Architecture Summary, Build Windows Installers (`.exe` / `.msi`), BYOK Free & Fast Model Comparison, Documentation, First-Time Setup, Key Features, License, OpenFall (+4 more)

### Community 54 - "Contributing to OpenFall"
Cohesion: 0.18
Nodes (11): Architecture Overview, Code of Conduct & License, Contributing to OpenFall, Good First Issues (Curated Roadmap), Local Windows Development Setup, Module Map, Prerequisites, Pull Request & Testing Checklist (+3 more)

### Community 55 - "The 10 Standardized Benchmark Tasks"
Cohesion: 0.18
Nodes (11): 10. Multi-Step Research — Browser to Saved Note, 1. Notepad — Create & Save a Note, 2. Calculator — Multi-Step Expression, 3. File Explorer — Folder Navigation & Rename, 4. Windows Settings — Search & Non-Destructive Lookup, 5. Chrome / Browser — Search & Open First Organic Result, 6. VS Code — Find, Edit & Save a File, 7. LibreOffice Calc / CSV — Open & Summarize Column (+3 more)

### Community 56 - ".execute_outcome"
Cohesion: 0.11
Nodes (7): foreground_id(), maps_normalized_coords_accurately(), normalized_to_physical(), physical_to_normalized(), get_cursor_pos(), WindowsAgentEnv, hit_test_risk_context()

### Community 57 - "[0.1.0]"
Cohesion: 0.22
Nodes (8): [0.1.0], Added, Changelog, Documentation, Known Limitations, Planned, Security, [Unreleased]

### Community 58 - "FocusBinding"
Cohesion: 0.21
Nodes (7): check_foreground_identity(), current_window_identity(), WindowIdentity, ComGuard, current_window_identity(), FocusBinding, TlsAutomation

### Community 59 - "00-executive-summary.md"
Cohesion: 0.33
Nodes (3): Implementation report, Remaining limits, Run

### Community 60 - "bug_report.md"
Cohesion: 0.25
Nodes (7): Actual Behavior, Environment, Expected Behavior, Logs & Screenshots, Safety & Overlay Behavior, Steps to Reproduce, Summary

### Community 61 - "Security Policy"
Cohesion: 0.25
Nodes (8): Built-In Mitigations, Computer-Use Threat Model, How to Report, Recommendations for Users, Response Targets, Responsible Vulnerability Disclosure, Security Policy, Supported Versions

### Community 62 - "privacy.rs"
Cohesion: 0.10
Nodes (20): allows_safe_window_titles_and_blank_titles(), BlockedWindowMatch, blocks_password_manager_executables_case_insensitively(), check_sensitive_window(), check_visible_sensitive_windows(), DEFAULT_BLOCKED_EXES, DEFAULT_BLOCKED_WINDOW_KEYWORDS, enum_proc() (+12 more)

### Community 63 - "OpenFall — Phase 0 Research & Architecture Benchmarks"
Cohesion: 0.29
Nodes (7): 1. Free & Fast BYOK Vision Model Matrix, 2. Windows Screen Capture Comparison, 3. Hybrid Grounding Strategy, 4. Tauri v2 Multi-Window Overlay Architecture, 5. Safety & Emergency Stop Design, 6. Benchmark Suite (To Execute in Phase 5), OpenFall — Phase 0 Research & Architecture Benchmarks

### Community 64 - "PULL_REQUEST_TEMPLATE.md"
Cohesion: 0.29
Nodes (6): Related Issues, Safety & Privacy Checklist, Screenshots / Screen Recording, Summary, Testing & Verification, Type of Change

### Community 65 - ".new"
Cohesion: 0.19
Nodes (10): strips_v1beta_and_rejects_bad_model_names(), validates_base_url_and_redacts_debug(), build_provider(), is_local_url(), ProviderKind, GeminiNative, OpenaiCompatible, ProviderPreset (+2 more)

### Community 66 - "OpenFall — Deep Research: Open-Source Skydive Alternatives"
Cohesion: 0.33
Nodes (5): 1. Why Opensky Works With Gemini Live While OpenFall Hit Quota (`code 1011`), 2. How Top Open-Source Skydive Alternatives Work, 3. Concrete Upgrade Plan for OpenFall v0.2 (Adopting the Best Patterns), OpenFall — Deep Research: Open-Source Skydive Alternatives, What caused OpenFall to burn quota immediately:

### Community 67 - "feature_request.md"
Cohesion: 0.33
Nodes (5): Additional Context, Affected Area, Alternatives Considered, Problem Statement, Proposed Solution

### Community 68 - "collect_elements_from_hwnd"
Cohesion: 0.29
Nodes (4): build_cache_request(), build_interactive_condition(), collect_elements_from_hwnd(), matches_control_at()

### Community 69 - "plan_type_text_events"
Cohesion: 0.47
Nodes (5): plan_type_text_events(), plans_type_text_events_with_crlf_and_surrogates(), TextKeyEvent, UnicodeUnits, Vk

### Community 70 - "AGENTS.md — OpenFall"
Cohesion: 0.40
Nodes (4): AGENTS.md — OpenFall, Architecture & Module Map, Commands, Hard Invariants & Conventions

### Community 72 - "OpenFall Windows Desktop Benchmark Suite"
Cohesion: 0.40
Nodes (5): Methodology & Environment Template, Model & Provider Comparison Table, OpenFall Windows Desktop Benchmark Suite, Per-Task Results Matrix (Copy per Run), Scoring Rubric

### Community 73 - "TraceDrawer.tsx"
Cohesion: 0.36
Nodes (6): formatDuration(), formatRelativeTime(), getVerificationMeta(), TraceDrawer(), TraceDrawerProps, VERIFICATION_META

### Community 74 - "interactive_role"
Cohesion: 0.67
Nodes (3): extended_role(), interactive_role(), INTERACTIVE_TYPES

### Community 75 - "Freefall Repository Analysis & Licensing Audit"
Cohesion: 0.22
Nodes (7): 3. Licensing (`LICENSE`) & Reuse Conditions, 4. Advertised vs Actually Implemented Features (Parity Audit), 5. Entry Points & Primary Call Paths, 6. Recent Git History Highlights (v0.4.0 → v0.5.0 → v0.6.0), Freefall Entry Points, Freefall Repository Analysis & Licensing Audit, OpenFall Entry Points

### Community 76 - "System Architecture: Freefall, Current OpenFall, and Proposed Target"
Cohesion: 0.18
Nodes (10): 1. Freefall Architecture (Client-Brain Split), 2. Current OpenFall Architecture (Baseline `e7777ee`), 3. Proposed OpenFall Target Architecture, Architectural Principles (Minimal, Incremental, Zero-Bloat), Freefall Architectural Strengths & Trade-offs, Integration Checklist (No Breaking Changes), Key Current OpenFall Data Flows, Key Freefall Subsystem Boundaries (+2 more)

### Community 77 - "2. Stage-by-Stage Trace & OpenFall Comparison"
Cohesion: 0.17
Nodes (11): 1. End-to-End Lifecycle Diagram, 2. Stage-by-Stage Trace & OpenFall Comparison, Agent Execution Loop: End-to-End Trace & Comparison, Stage 1: Submission, Task Splitting, and Concurrency Lock, Stage 2: Initial Frame Wait, Privacy Hold & Grounding, Stage 3: Memory, Task Context & AX-Tree Diffing, Stage 4: Planning, Model Escalation & Streamed Dispatch, Stage 5: Action Verification & Settling Pipeline (+3 more)

### Community 78 - "04 — Computer Vision, Observation Pipeline & Screen Grounding"
Cohesion: 0.08
Nodes (23): 04 — Computer Vision, Observation Pipeline & Screen Grounding, 1. Observation Pipeline Comparison, 2. Subsystem-by-Subsystem Source Comparison, 3. Deep Dive: Change Gating, Caret Filtering & Screenshot Timing, 4. Accessibility (UIA) Grounding & Element Extraction, 5. Grounding & Annotation Tradeoffs, 6. Recommended Upgrades for OpenFall, Freefall's Three-Tier `ChangeGate` + `FrameRing` (+15 more)

### Community 80 - "4. Deep-Dive Technical Comparison"
Cohesion: 0.12
Nodes (16): 06 — Provider Architecture: Freefall v0.6.0 vs OpenFall, 1. Executive Summary, 2.1 Freefall Provider & Decide Modules (`fa158a3`), 2.2 OpenFall Provider Modules (`e7777ee`), 2. Source Inventory, 3.1 Model Request Lifecycle, 3.2 Provider Orchestration (OpenFall with Key Redaction & Fallbacks), 3. Diagrams (+8 more)

### Community 81 - "07 — Prompt Engineering & Tool Declarations: Freefall v0.6.0 vs OpenFall"
Cohesion: 0.17
Nodes (11): 07 — Prompt Engineering & Tool Declarations: Freefall v0.6.0 vs OpenFall, 1. Executive Summary & Measured Prompt Sizes, 2. Side-by-Side Architecture Comparison, 3. Concrete Weaknesses in OpenFall's Current Prompting, 4.1 Single Shared Core Prompt (`CORE_SYSTEM_PROMPT`) + Thin Adapters, 4.2 Canonical `CORE_SYSTEM_PROMPT` Draft, 4.3 Token-Efficient, Injection-Hardened Per-Turn Context Format, 4.4 Weak / Free-Tier Model Compatibility Checklist (+3 more)

### Community 82 - "09 — Performance Architecture & Read-Only Measurements"
Cohesion: 0.12
Nodes (15): 09 — Performance Architecture & Read-Only Measurements, 1. Evidence Inventory & Labeling, 2.1 OpenFall Test Execution & Binary / Asset Footprint — **Measured (this machine)**, 2.2 Codebase Size Comparison — **Measured (this machine)**, 2.3 Deterministic Fixture Regressions (Prior Audit) — **Not Re-Timed Here**, 2. Read-Only Measurements on This Machine, 3. Freefall Benchmark & Caching Architecture — **Reported (Freefall repo)**, 4.1 Fixed Sleeps & Polling Timers — **Estimated from source** (+7 more)

### Community 83 - "10 — Safety, Privacy & Reliability Audit"
Cohesion: 0.25
Nodes (6): 08 — OpenFall Source-Level Audit & Preserved Invariants, 3. Product Experience & Workflow Invariants That MUST Be Preserved, 10 — Safety, Privacy & Reliability Audit, 1. Executive Summary Matrix, 3. Notable Freefall v0.5.0 / v0.6.0 Safety Innovations Worth Adopting, 4. Prioritized Hardening Plan

### Community 84 - "safety/mod.rs"
Cohesion: 0.14
Nodes (21): allows_safe_actions_and_missing_labels(), check_hard_denied_text(), classify_risk(), classify_risk_catches_click_xy_modal_ok_with_dialog_text(), classify_risk_catches_shell_launchers_and_system_actions(), classify_risk_supports_multilingual_keywords(), classify_text_risk(), contains_risky_keyword() (+13 more)

### Community 85 - "is_window_eligible_for_maximize"
Cohesion: 0.50
Nodes (4): is_window_eligible_for_maximize(), maximize_eligibility_blocks_own_hidden_minimized_and_zero_pid(), maximize_foreground_if_resizable(), maximize_foreground_if_resizable()

### Community 86 - "eval_scenarios.rs"
Cohesion: 0.10
Nodes (10): focus_change_verification_distinguishes_focus_gain_from_no_effect(), verify_focus_change(), build_user_prompt(), make_edit(), s06_dynamic_focus_transition_is_progress(), s07_contenteditable_composer_focused_prompt_marker(), s08_electron_composer_known_empty_vs_unavailable(), s09_ignored_input_composer_contradicted_no_duplicate_no_enter() (+2 more)

### Community 88 - "GeminiLiveConfig"
Cohesion: 0.14
Nodes (8): build_action_tool_declarations(), cfg_host_fix(), desktop_turn_emits_single_trigger_without_duplicate_client_content(), desktop_turn_sends_inline_client_content_and_one_trigger_per_observation(), gemini_live_agent_setup_uses_audio_transcription_and_all_tools(), gemini_live_config_normalizes_model_and_urls(), GeminiLiveConfig, live_setup_enables_sliding_window_compression_and_cleans_tools()

### Community 89 - "done_gate.rs"
Cohesion: 0.17
Nodes (19): admits_failure(), browser_title_mismatch(), claims_results_only(), clean_completion_passes_all_checks(), DoneGate, DoneGateInput, DoneVerdict, Allow (+11 more)

### Community 90 - "readback.rs"
Cohesion: 0.19
Nodes (18): delayed_stale_then_updated_draft_verifies_without_resend(), doubled_text_is_detected_as_contradicted_immediately(), FIRST_READ_MS, ignored_draft_is_contradicted_after_bounded_backoff(), is_doubled_text(), is_toggle_role(), make_edit_screen(), MAX_BACKOFF_MS (+10 more)

### Community 91 - "12 — Rebuild Strategy & Phase 1–6 Implementation Plan"
Cohesion: 0.11
Nodes (20): 11 — Comparison Matrix: Freefall v0.6.0 vs OpenFall, Summary of Priority Counts, 12 — Rebuild Strategy & Phase 1–6 Implementation Plan, 1. Strategic Decision, 2. Categorized Architectural Decisions, 3. Conflict Resolutions Across Verified Research Docs (01–10), 4. Concrete Phase 1–6 Implementation Plan (Disjoint File Ownership), 5. Explicitly Out-of-Scope for This Rebuild Pass (+12 more)

### Community 92 - "VoiceController"
Cohesion: 0.13
Nodes (7): TranscribingGuard, VoiceController, VoiceState, Idle, Recording, Transcribing, AudioRecorder

### Community 93 - "NotRunReason"
Cohesion: 0.11
Nodes (19): ActionOutcome, NotRun, Ran, Refused, Stopped, NotRunReason, ForegroundChanged, NoVerifiedSubmitTarget (+11 more)

### Community 94 - "GeminiLiveProvider"
Cohesion: 0.19
Nodes (5): decode_ws_json(), GeminiLiveProvider, LiveSession, WsStream, redact_secret()

### Community 95 - "Value"
Cohesion: 0.21
Nodes (13): extract_server_text(), extracts_server_text_from_model_turn_and_output_transcription(), extracts_tool_calls_from_all_three_wire_locations(), message_has_audio(), parse_function_call_obj(), record_frame_keys(), sanitize_server_error(), single_tool_call() (+5 more)

### Community 96 - "2. Subsystem-by-Subsystem Audit"
Cohesion: 0.13
Nodes (15): 2.10 Frontend `src/` (12 files, 3,379 non-blank lines), 2.11 Tauri Configuration & Security (`tauri.conf.json`, `capabilities/default.json`), 2.12 Tests (`src-tauri/tests/agent_integration.rs` + inline unit tests), 2.13 Knowledge Graph (`graphify-out/GRAPH_REPORT.md`), 2.1 `src-tauri/src/lib.rs` (1,141 non-blank lines / 1,238 total), 2.2 `src-tauri/src/agent/` (`orchestrator.rs`, `loop_detector.rs`, `site_search.rs`, `mod.rs`), 2.3 `src-tauri/src/capture/` (`mod.rs`, `win32.rs`, `annotate.rs`), 2.4 `src-tauri/src/uia/` (`mod.rs`, `win32.rs`) (+7 more)

### Community 97 - "IUIAutomation"
Cohesion: 0.22
Nodes (13): invalidate_taskbar_cache(), truncate_chars(), browser_search_loaded(), capture_foreground_elements(), create_uia_instance(), extract_dialog_text(), fallback_focus_is_unsafe(), find_enclosing_dialog_text() (+5 more)

### Community 98 - "KeyVault"
Cohesion: 0.22
Nodes (6): has_api_key(), resolve_provider_api_key(), resolve_stt_provider(), KeyVault, .MAX_PROVIDER_ID_LEN, .SERVICE_NAME

### Community 99 - "read_control"
Cohesion: 0.23
Nodes (10): cached_bool(), current_bool(), is_dialog_or_modal(), is_non_editable_role(), read_control(), read_editable_text(), read_runtime_id(), SafeArrayGuard (+2 more)

### Community 100 - "make_screen"
Cohesion: 0.38
Nodes (10): make_screen(), s01_open_notepad_and_type_sentence_once(), s03_settings_bluetooth_readonly_navigation(), s04_find_display_refresh_rate(), s05_browser_search_single_encoded_url(), s14_duplicate_text_prevention_scoped_per_field(), s15_double_esc_abort_and_watchdog_failsafe(), s19_disconnected_network_graceful_failure() (+2 more)

### Community 101 - "ScriptedProvider"
Cohesion: 0.19
Nodes (5): MockHttpResponse, s17_invalid_model_response_and_validate_action_recovery(), s18_provider_429_retry_and_thinking_config_400_fallback(), ScriptedProvider, spawn_local_http_sequence()

### Community 102 - "run"
Cohesion: 0.27
Nodes (10): default_ptt_shortcut(), finish_voice_recording_internal(), open_settings_window(), parse_ptt_shortcut(), resize_pill(), run(), setup_tray(), spawn_voice_level_callback() (+2 more)

### Community 103 - "agent/mod.rs"
Cohesion: 0.25
Nodes (3): ReadbackPollConfig, ReadbackVerifier, TaskState

### Community 104 - "targets_slot"
Cohesion: 0.24
Nodes (8): abort_notify(), ABORT_NOTIFY, HOOK_TARGETS, HookTargets, set_agent_active(), signal_abort(), targets_slot(), trigger_from_hook()

### Community 105 - "TypedSecretScrubber"
Cohesion: 0.29
Nodes (4): typed_secret_scrubber_bounds_capacity_and_redacts_longest_first(), TypedSecretScrubber, .DEFAULT_CAPACITY, .MIN_SECRET_LEN_CHARS

### Community 106 - "00 — Executive Summary: OpenFall × Freefall Next-Gen Research"
Cohesion: 0.22
Nodes (9): 00 — Executive Summary: OpenFall × Freefall Next-Gen Research, 1. Problem A — Rich `ContentEditable` / Electron Composers ("clicks input, cannot type"), 2. Gemini Live Turn 2+ Frame Ordering Bug, 3. Critical Safety, Privacy & Watchdog Gaps, 4. Wasted Tokens, Prompt Drift & Missing KV-Cache / Telemetry, 6-Phase Implementation Roadmap, Four Root Causes Uncovered, Measured Baseline (This Machine — Read-Only) (+1 more)

### Community 107 - "classify_voice_intent"
Cohesion: 0.28
Nodes (9): classify_voice_intent(), classify_voice_intent_covers_commands_busy_and_idle(), normalize_command_phrase(), VoiceIntent, NewTask, Pause, Resume, Steer (+1 more)

### Community 108 - "start_hooks"
Cohesion: 0.29
Nodes (4): DoneSignal, GetCurrentThreadId(), reset_detectors(), start_hooks()

### Community 109 - "type_text_paced"
Cohesion: 0.33
Nodes (4): is_user_modifier_held(), type_text_paced(), TypePacing, is_user_modifier_held()

### Community 110 - "RiskClass"
Cohesion: 0.29
Nodes (7): RiskClass, Delete, Payment, Permission, Send, Shell, System

### Community 111 - "1. Repository Overview & Inventory"
Cohesion: 0.33
Nodes (6): 1. Repository Overview & Inventory, Contrast with OpenFall Inventory, macOS Swift Package (`app/`), Python Brain Module Map (`src/freefall/`), Rust Workspace (`clients/`), Top-Level Directory Counts

### Community 112 - "overlay.json"
Cohesion: 0.33
Nodes (5): description, identifier, permissions, $schema, windows

### Community 113 - "pill.json"
Cohesion: 0.33
Nodes (5): description, identifier, permissions, $schema, windows

### Community 114 - "settings.json"
Cohesion: 0.33
Nodes (5): description, identifier, permissions, $schema, windows

### Community 115 - "AtomicBool"
Cohesion: 0.33
Nodes (5): ABORT_REQUESTED, ACTIVE_LOST, AGENT_ACTIVE, ESC_IS_DOWN, MOUSE_ANCHOR_SET

### Community 116 - "exceeds_distance"
Cohesion: 0.33
Nodes (4): distance_check_uses_euclidean_threshold(), exceeds_distance(), mouse_takeover_detector_tracks_anchor_and_resets_when_inactive(), MouseTakeoverDetector

### Community 117 - "2. Deep Audit of OpenFall Safety & Privacy Controls"
Cohesion: 0.40
Nodes (5): 2.1 High-Risk Action Gate (`src-tauri/src/safety/mod.rs`), 2.2 Hardware Watchdog (`src-tauri/src/safety/hooks.rs`), 2.3 Privacy, Credentials & Screen Protection, 2.4 Prompt-Injection Defense Against Untrusted Screen Content, 2. Deep Audit of OpenFall Safety & Privacy Controls

### Community 118 - "Verification ledger"
Cohesion: 0.40
Nodes (5): Before/after on the same fixture, Engineering and native checks, Independent Freefall comparator smoke, Requested scenario coverage, Verification ledger

### Community 119 - "2. Manifests, Dependency Hygiene & Build Gates"
Cohesion: 0.50
Nodes (4): 2. Manifests, Dependency Hygiene & Build Gates, `clients/Cargo.toml` (Rust Clients & Partial Rust Brain), `Makefile` CI & Security Gates, `pyproject.toml` (Python Brain)

### Community 120 - "ConfirmDecision"
Cohesion: 0.50
Nodes (4): ConfirmDecision, AllowOnce, AllowTask, Cancel

## Knowledge Gaps
- **78 isolated node(s):** `openfall`, `Allow`, `Idle`, `Listening`, `Observing` (+73 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 784 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **9 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `default_presets()` connect `lib.rs` to `providers/mod.rs`, `tauri.ts`, `.new`?**
  _High betweenness centrality (0.178) - this node is a cross-community bridge._
- **What connects `openfall`, `Allow`, `Idle` to the rest of the system?**
  _78 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `SettingsWindow.tsx` be split into smaller, more focused modules?**
  _Cohesion score 0.1265597147950089 - nodes in this community are weakly interconnected._
- **Why does `1. Executive Summary` connect `tauri.ts` to `lib.rs`, `10 — Safety, Privacy & Reliability Audit`?**
  _High betweenness centrality (0.177) - this node is a cross-community bridge._
- **Should `AgentOrchestrator` be split into smaller, more focused modules?**
  _Cohesion score 0.11594202898550725 - nodes in this community are weakly interconnected._
- **Why does `AppSettings` connect `tauri.ts` to `SettingsWindow.tsx`, `2. Subsystem-by-Subsystem Audit`?**
  _High betweenness centrality (0.092) - this node is a cross-community bridge._
- **Should `lib.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.0841813135985199 - nodes in this community are weakly interconnected._