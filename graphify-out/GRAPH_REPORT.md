# Graph Report - OpenFall  (2026-12-30)

## Corpus Check
- 76 files · ~74,404 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 3 file(s) not represented in the graph (top: (none) 2, .ico 1)

## Summary
- 1561 nodes · 3182 edges · 88 communities (69 shown, 19 thin omitted)
- Extraction: 95% EXTRACTED · 5% INFERRED · 0% AMBIGUOUS · INFERRED: 153 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `187a2572`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- SettingsWindow.tsx
- AgentOrchestrator
- lib.rs
- Gemini Live WebSocket Client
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
- Double-Esc & Risk Classifier
- PillWindow.tsx
- Safety Watchdog Lifecycle
- duration
- Prompt Builder & JSON Parser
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
- MouseButton
- OpenFall Crate
- ConfirmModal.tsx
- HDC
- UiElement
- CapturedFrame
- OpenFall
- Contributing to OpenFall
- The 10 Standardized Benchmark Tasks
- ensure_dpi_aware
- [0.1.0]
- read_control
- Verification ledger
- bug_report.md
- Security Policy
- check_sensitive_window
- OpenFall — Phase 0 Research & Architecture Benchmarks
- PULL_REQUEST_TEMPLATE.md
- openai_compat.rs
- OpenFall — Deep Research: Open-Source Skydive Alternatives
- feature_request.md
- collect_elements_from_hwnd
- plan_type_text_events
- AGENTS.md — OpenFall
- OpenFall Windows Desktop Benchmark Suite
- TraceDrawer.tsx
- interactive_role
- 01-repository-analysis.md
- 02-architecture.md
- 03-agent-execution-loop.md
- 04-computer-vision.md
- 05-desktop-interaction.md
- 06-provider-architecture.md
- 07-prompt-engineering.md
- 09-performance.md
- 10-safety-and-privacy.md
- 12-rebuild-strategy.md
- is_window_eligible_for_maximize
- BitmapGuard

## God Nodes (most connected - your core abstractions)
1. `AgentAction` - 63 edges
2. `UiElement` - 36 edges
3. `AgentOrchestrator` - 34 edges
4. `AgentEnvironment` - 30 edges
5. `SettingsWindow()` - 26 edges
6. `MockEnv` - 24 edges
7. `PillWindow()` - 23 edges
8. `WindowsAgentEnv` - 22 edges
9. `AppState` - 21 edges
10. `TestEnv` - 21 edges

## Surprising Connections (you probably didn't know these)
- `Comparison and integration matrix` --references--> `FocusBinding`  [EXTRACTED]
  docs/research/freefall/11-comparison-matrix.md → src-tauri/src/uia/win32.rs
- `OpenFall baseline audit` --references--> `execute_blocking()`  [EXTRACTED]
  docs/research/freefall/08-openfall-audit.md → src-tauri/src/agent/orchestrator.rs
- `finish_voice_recording_internal()` --calls--> `classify_voice_intent()`  [INFERRED]
  src-tauri/src/lib.rs → src-tauri/src/audio/mod.rs
- `get_or_build_provider()` --calls--> `build_provider()`  [INFERRED]
  src-tauri/src/lib.rs → src-tauri/src/providers/mod.rs
- `capture_foreground_elements()` --calls--> `filter_and_dedup_elements()`  [INFERRED]
  src-tauri/src/uia/win32.rs → src-tauri/src/uia/mod.rs

## Import Cycles
- 1-file cycle: `src-tauri/src/lib.rs -> src-tauri/src/lib.rs`
- 2-file cycle: `src-tauri/src/agent/mod.rs -> src-tauri/src/agent/orchestrator.rs -> src-tauri/src/agent/mod.rs`
- 2-file cycle: `src-tauri/src/audio/mod.rs -> src-tauri/src/audio/stt.rs -> src-tauri/src/audio/mod.rs`
- 2-file cycle: `src-tauri/src/audio/mod.rs -> src-tauri/src/audio/recorder.rs -> src-tauri/src/audio/mod.rs`
- 2-file cycle: `src-tauri/src/capture/mod.rs -> src-tauri/src/capture/win32.rs -> src-tauri/src/capture/mod.rs`
- 2-file cycle: `src-tauri/src/providers/gemini_live.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini_live.rs`
- 2-file cycle: `src-tauri/src/providers/mod.rs -> src-tauri/src/providers/openai_compat.rs -> src-tauri/src/providers/mod.rs`
- 2-file cycle: `src-tauri/src/safety/mod.rs -> src-tauri/src/safety/privacy.rs -> src-tauri/src/safety/mod.rs`
- 2-file cycle: `src-tauri/src/uia/mod.rs -> src-tauri/src/uia/win32.rs -> src-tauri/src/uia/mod.rs`
- 2-file cycle: `src-tauri/src/agent/loop_detector.rs -> src-tauri/src/agent/mod.rs -> src-tauri/src/agent/loop_detector.rs`
- 2-file cycle: `src-tauri/src/agent/loop_detector.rs -> src-tauri/src/agent/orchestrator.rs -> src-tauri/src/agent/loop_detector.rs`
- 2-file cycle: `src-tauri/src/providers/gemini.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini.rs`
- 3-file cycle: `src-tauri/src/providers/gemini.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini_live.rs -> src-tauri/src/providers/gemini.rs`
- 3-file cycle: `src-tauri/src/providers/gemini_live.rs -> src-tauri/src/providers/prompts.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini_live.rs`
- 3-file cycle: `src-tauri/src/providers/gemini.rs -> src-tauri/src/providers/openai_compat.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini.rs`
- 3-file cycle: `src-tauri/src/providers/mod.rs -> src-tauri/src/providers/openai_compat.rs -> src-tauri/src/providers/prompts.rs -> src-tauri/src/providers/mod.rs`
- 3-file cycle: `src-tauri/src/agent/loop_detector.rs -> src-tauri/src/agent/mod.rs -> src-tauri/src/agent/orchestrator.rs -> src-tauri/src/agent/loop_detector.rs`
- 3-file cycle: `src-tauri/src/agent/mod.rs -> src-tauri/src/agent/orchestrator.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/agent/mod.rs`
- 3-file cycle: `src-tauri/src/agent/loop_detector.rs -> src-tauri/src/agent/orchestrator.rs -> src-tauri/src/agent/mod.rs -> src-tauri/src/agent/loop_detector.rs`
- 3-file cycle: `src-tauri/src/providers/gemini.rs -> src-tauri/src/providers/prompts.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini.rs`

## Communities (88 total, 19 thin omitted)

### Community 0 - "SettingsWindow.tsx"
Cohesion: 0.14
Nodes (29): deleteApiKey(), getAgentStatus(), getSettings(), hasApiKey(), isTauriRuntime(), listProviderModels(), listProviderPresets(), previewKeyStorageName() (+21 more)

### Community 1 - "AgentOrchestrator"
Cohesion: 0.11
Nodes (9): AgentOrchestrator, ConfirmDecision, AllowOnce, AllowTask, Cancel, now_ms(), provider_history_copies_only_the_visible_tail_without_truncating_the_trace(), queued_input_respects_pause_resume_stop_and_takeover() (+1 more)

### Community 2 - "lib.rs"
Cohesion: 0.05
Nodes (39): maps_normalized_coords_accurately(), normalized_to_physical(), AppState, compute_non_overlapping_pill_pos(), delete_api_key(), find_preset(), finish_voice_recording_internal(), get_agent_status() (+31 more)

### Community 3 - "Gemini Live WebSocket Client"
Cohesion: 0.05
Nodes (47): as_i64_tolerant(), build_action_tool_declarations(), cfg_host_fix(), CONNECT_TIMEOUT, decode_ws_json(), desktop_turn_emits_single_trigger_without_duplicate_client_content(), desktop_turn_sends_one_generation_trigger_per_observation(), draining_preserves_quota_without_echoing_server_data() (+39 more)

### Community 4 - "uia/win32.rs"
Cohesion: 0.04
Nodes (7): CachedTaskbar, MAX_DEPTH, MAX_FIND_ALL_SCAN, MAX_NAME_CHARS, MAX_VISITED_NODES, TASKBAR_CACHE, TASKBAR_CACHE_TTL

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
Cohesion: 0.08
Nodes (27): description, devDependencies, tailwindcss@^4.1.8, @tailwindcss/vite@^4.1.8, @tauri-apps/cli@^2.5.0, @types/react@^19.1.0, @types/react-dom@^19.1.0, typescript@^5.8.3 (+19 more)

### Community 10 - "Speech-to-Text Client"
Cohesion: 0.09
Nodes (24): DEFAULT_GROQ_BASE_URL, DEFAULT_GROQ_MODEL, format_stt_http_error(), formats_stt_http_errors_with_cooldown_and_redaction(), gemini_stt_skips_thought_parts_and_reports_block_reason(), GEMINI_TRANSCRIPTION_PROMPT, GeminiCandidate, GeminiContent (+16 more)

### Community 11 - "GitHub CI Workflow"
Cohesion: 0.08
Nodes (25): concurrency, cancel-in-progress, group, env, CARGO_TERM_COLOR, jobs, windows-ci, name (+17 more)

### Community 12 - "Win32 Hook Constants"
Cohesion: 0.08
Nodes (5): GetCurrentThreadId(), HOOK_STATE, HookGuard, HookState, start_hooks()

### Community 13 - "Screen Frame Processing"
Cohesion: 0.13
Nodes (14): bgra_to_rgb(), build_raw_capture(), clear_sensitive_zeroes_pixels_and_hash(), compute_sample_hash(), converts_bgra_to_rgb(), DEFAULT_BYTE_TOLERANCE, detects_frame_diff_ratio(), frame_diff_ratio() (+6 more)

### Community 14 - "input/mod.rs"
Cohesion: 0.13
Nodes (27): chromium_profile_handles_unicode_emails_space_flag_and_tight_fuzzy(), detects_win_up_maximize_hotkey_strictly(), fuzzy_profile_matches(), is_safe_profile_dir_key(), is_safe_profile_text(), is_win_up_maximize_hotkey(), lerp_cursor_path(), levenshtein_distance() (+19 more)

### Community 15 - "Settings Store & KeyVault"
Cohesion: 0.09
Nodes (13): AppSettings, KeyVault, .MAX_PROVIDER_ID_LEN, .SERVICE_NAME, settings_store_concurrent_saves_leave_valid_json_and_no_tmp_files(), settings_store_corrupt_json_returns_defaults(), settings_store_loads_utf8_bom_json(), settings_store_missing_file_returns_defaults() (+5 more)

### Community 16 - "AgentAction Enum"
Cohesion: 0.09
Nodes (18): OpenFall baseline audit, AgentAction, AskUser, ClickElement, ClickXy, Done, DoubleClickXy, Drag (+10 more)

### Community 17 - "Set-of-Mark Frame Annotator"
Cohesion: 0.28
Nodes (17): annotate_frame(), annotate_frame_draws_ruler_elements_and_cursor(), annotate_frame_handles_empty_and_out_of_bounds_safely(), annotate_frame_skips_collapsed_offscreen_badges_and_uses_dark_digits(), DIGITS_5X7, draw_cursor_crosshair(), draw_number_badge(), draw_rect_outline() (+9 more)

### Community 18 - "Tauri Configuration"
Cohesion: 0.11
Nodes (18): app, security, windows, withGlobalTauri, build, beforeBuildCommand, beforeDevCommand, devUrl (+10 more)

### Community 19 - "loop_detector.rs"
Cohesion: 0.08
Nodes (34): action_bucket_signature(), blocks_blind_xy_guesses_after_two_stalled_coordinate_clicks(), browser_minor_click_churn_does_not_reset_stalled_clicks(), canonical_app_launch_key(), canonicalizes_app_launch_aliases_and_uses_word_boundaries(), caps_history_at_twelve(), contains_word_ci(), DEFAULT_HISTORY_CAP (+26 more)

### Community 20 - "TypeScript Config"
Cohesion: 0.11
Nodes (17): compilerOptions, allowImportingTsExtensions, isolatedModules, jsx, lib, module, moduleDetection, moduleResolution (+9 more)

### Community 21 - "audio/mod.rs"
Cohesion: 0.05
Nodes (33): classify_voice_intent(), classify_voice_intent_covers_commands_busy_and_idle(), downsample_48k_stereo_and_44k1_mono_to_16k(), downsample_averages_stereo_and_preserves_16k_length(), downsample_handles_empty_and_zero_params(), encode_wav_writes_valid_16k_mono_pcm_header_and_samples(), normalize_command_phrase(), rms_level_handles_empty_silence_signal_and_clamping() (+25 more)

### Community 22 - ".run_task"
Cohesion: 0.22
Nodes (17): blocks_fourth_unchanged_click_and_over_budget_actions(), confirmation_request_includes_resolved_target_label(), direct_search_opens_one_url_and_stops_even_if_a_folder_has_focus(), discards_action_planned_before_pause(), draft_outcome_uses_bounded_local_evidence_before_model_done(), happy_path_multi_step_completion(), high_risk_allow_once_executes_and_cancel_stops(), immediate_abort_exits_without_calling_provider() (+9 more)

### Community 23 - "hotkey"
Cohesion: 0.21
Nodes (11): hotkey(), is_extended_vk(), press_key(), type_text(), hotkey(), key_flags_for_vk(), key_input(), ModifierGuard (+3 more)

### Community 24 - "Double-Esc & Risk Classifier"
Cohesion: 0.14
Nodes (15): allows_safe_actions_and_missing_labels(), contains_risky_keyword(), distance_check_uses_euclidean_threshold(), double_esc_ignores_slow_presses(), double_esc_resets_instead_of_firing_if_clock_goes_backwards(), double_esc_triggers_on_exact_boundary_and_resets(), double_esc_triggers_within_window(), DoubleEscDetector (+7 more)

### Community 25 - "PillWindow.tsx"
Cohesion: 0.14
Nodes (21): ConfirmModal(), openSettingsWindow(), pauseTask(), resizePill(), respondConfirmation(), resumeTask(), startTask(), startVoiceRecording() (+13 more)

### Community 26 - "Safety Watchdog Lifecycle"
Cohesion: 0.17
Nodes (4): reset_detectors(), reset_mouse_anchor(), SafetyWatchdog, watchdog_abort_lifecycle()

### Community 27 - "duration"
Cohesion: 0.28
Nodes (3): fmt_ms(), main(), median()

### Community 28 - "Prompt Builder & JSON Parser"
Cohesion: 0.17
Nodes (19): ModelRequest, build_live_user_prompt(), build_user_prompt(), build_user_prompt_includes_context_and_hint(), extract_json_objects(), format_context(), MAX_ELEMENTS_IN_PROMPT, MAX_HISTORY_STEPS_IN_PROMPT (+11 more)

### Community 29 - "ObservedScreen"
Cohesion: 0.27
Nodes (6): browser_title_brand(), folder_or_unsubmitted_text_cannot_verify_a_search(), has_browser_tab(), search_encodes_only_the_requested_query(), SiteSearch, matches_search_url()

### Community 30 - "send_inputs"
Cohesion: 0.20
Nodes (12): drag(), get_cursor_pos(), move_mouse_smooth(), scroll(), drag(), get_cursor_pos(), mouse_input(), mouse_move_absolute() (+4 more)

### Community 31 - "providers/mod.rs"
Cohesion: 0.14
Nodes (26): backoff_delay(), build_provider(), clean_openrouter_label(), cooldown_and_advice_classify_quota_overload_and_vision_errors(), extract_cooldown_secs(), failure_advice(), fetch_provider_models(), http_failure() (+18 more)

### Community 32 - "gemini.rs"
Cohesion: 0.15
Nodes (3): GeminiNativeProvider, BoxFuture, VisionProvider

### Community 33 - "App.tsx"
Cohesion: 0.13
Nodes (17): dependencies, @fontsource-variable/inter@^6.0.2, react@^19.1.0, react-dom@^19.1.0, @tauri-apps/api@^2.5.0, zustand@^5.0.5, @fontsource-variable/inter, react (+9 more)

### Community 34 - "AgentPhase State Enum"
Cohesion: 0.17
Nodes (11): AgentPhase, Acting, Confirming, Done, Error, Idle, Listening, Observing (+3 more)

### Community 35 - "MockEnv"
Cohesion: 0.15
Nodes (3): ActiveGuard, ConfirmRequest, MockEnv

### Community 36 - "Low-Level Hook Callbacks"
Cohesion: 0.33
Nodes (5): keyboard_hook_proc(), mouse_hook_proc(), post_quit(), trigger_from_hook(), current_timestamp_ms()

### Community 37 - "orchestrator.rs"
Cohesion: 0.12
Nodes (16): browser_name_in_document_or_other_browser_tab_is_not_completion(), CONTROL_POLL_INTERVAL_MS, DEFAULT_MAX_STEPS, DISPATCH_CANCELLED, draft_value_unchanged(), focused_field_switch_is_progress_but_geometry_or_id_churn_is_not(), generalized_completion_verifies_read_only_goals_without_hardcoding(), goal_visibly_satisfied() (+8 more)

### Community 38 - "uia/mod.rs"
Cohesion: 0.17
Nodes (20): compatible_target_handles_wrappers_hover_drift_and_rejects_mismatch(), enter_requires_the_exact_new_draft_in_the_original_readable_field(), filter_and_dedup_elements(), filter_dedups_near_centers_prefers_named_caps_and_renumbers(), filter_drops_empty_non_inputs_and_keeps_empty_edits(), filter_drops_giant_and_tiny_rects(), make_el(), MAX_OBSERVED_VALUE_CHARS (+12 more)

### Community 39 - "openai_compat.rs"
Cohesion: 0.21
Nodes (5): empty_openai_content_is_recoverable_and_refusal_is_reported(), extract_inline_error(), extract_openai_message_content(), has_openai_connection_reply(), OpenAiCompatProvider

### Community 40 - "tauri.ts"
Cohesion: 0.35
Nodes (14): DEFAULT_PRESETS, DEFAULT_SETTINGS, DEFAULT_STATUS, OpenFallEventMap, AgentStatus, AppSettings, ConfirmRequest, OverlayActivePayload (+6 more)

### Community 41 - "capture_agent_screen"
Cohesion: 0.23
Nodes (9): build_raw_capture_prescaled(), capture_raw_screen(), foreground_title(), RawScreenCapture, target_dimensions(), capture_agent_screen(), capture_raw_screen(), foreground_window_title() (+1 more)

### Community 42 - "STT Provider Variants"
Cohesion: 0.29
Nodes (4): SttProvider, GeminiFlashAudio, GroqWhisper, OpenAiCompatWhisper

### Community 43 - "Tauri Capabilities"
Cohesion: 0.33
Nodes (5): description, identifier, permissions, $schema, windows

### Community 44 - "AgentEnvironment"
Cohesion: 0.13
Nodes (5): AgentEnvironment, format_action_detail(), resolve_target_label(), trace_action_detail(), typed_content_is_not_echoed_into_trace_but_approval_is_informed()

### Community 45 - "MouseButton"
Cohesion: 0.31
Nodes (9): click(), click_at_cursor(), MouseButton, Left, Middle, Right, button_flags(), click() (+1 more)

### Community 49 - "ConfirmModal.tsx"
Cohesion: 0.21
Nodes (11): @hugeicons/core-free-icons@^4.5.2, @hugeicons/react@^1.1.11, @hugeicons/core-free-icons, @hugeicons/react, ConfirmModalProps, ModelPicker(), handleOptionKeyDown(), selectModel() (+3 more)

### Community 50 - "HDC"
Cohesion: 0.25
Nodes (3): MemoryDcGuard, ScreenDcGuard, SelectedObjectGuard

### Community 51 - "UiElement"
Cohesion: 0.26
Nodes (8): capture_for_goal(), capture_foreground_elements(), invalidate_taskbar_cache(), is_compatible_target(), UiElement, capture_foreground_elements(), invalidate_taskbar_cache(), matches_control_at()

### Community 52 - "CapturedFrame"
Cohesion: 0.47
Nodes (5): build_captured_frame(), builds_jpeg_frame_and_detects_change(), capture_screen(), CapturedFrame, capture_screen()

### Community 53 - "OpenFall"
Cohesion: 0.17
Nodes (12): Architecture Summary, Build Windows Installers (`.exe` / `.msi`), BYOK Free & Fast Model Comparison, Documentation, First-Time Setup, Key Features, License, OpenFall (+4 more)

### Community 54 - "Contributing to OpenFall"
Cohesion: 0.18
Nodes (11): Architecture Overview, Code of Conduct & License, Contributing to OpenFall, Good First Issues (Curated Roadmap), Local Windows Development Setup, Module Map, Prerequisites, Pull Request & Testing Checklist (+3 more)

### Community 55 - "The 10 Standardized Benchmark Tasks"
Cohesion: 0.18
Nodes (11): 10. Multi-Step Research — Browser to Saved Note, 1. Notepad — Create & Save a Note, 2. Calculator — Multi-Step Expression, 3. File Explorer — Folder Navigation & Rename, 4. Windows Settings — Search & Non-Destructive Lookup, 5. Chrome / Browser — Search & Open First Organic Result, 6. VS Code — Find, Edit & Save a File, 7. LibreOffice Calc / CSV — Open & Summarize Column (+3 more)

### Community 56 - "ensure_dpi_aware"
Cohesion: 0.50
Nodes (4): ensure_dpi_aware(), get_screen_dimensions(), ensure_dpi_aware(), get_screen_dimensions()

### Community 57 - "[0.1.0]"
Cohesion: 0.22
Nodes (8): [0.1.0], Added, Changelog, Documentation, Known Limitations, Planned, Security, [Unreleased]

### Community 58 - "read_control"
Cohesion: 0.26
Nodes (8): truncate_chars(), browser_search_loaded(), ComGuard, FocusBinding, focused_text_input(), read_control(), try_read_cached_value(), try_read_value()

### Community 59 - "Verification ledger"
Cohesion: 0.14
Nodes (10): OpenFall × Freefall: reliability before a rewrite, Comparison and integration matrix, Before/after on the same fixture, Engineering and native checks, Independent Freefall comparator smoke, Requested scenario coverage, Verification ledger, Implementation report (+2 more)

### Community 60 - "bug_report.md"
Cohesion: 0.25
Nodes (7): Actual Behavior, Environment, Expected Behavior, Logs & Screenshots, Safety & Overlay Behavior, Steps to Reproduce, Summary

### Community 61 - "Security Policy"
Cohesion: 0.25
Nodes (8): Built-In Mitigations, Computer-Use Threat Model, How to Report, Recommendations for Users, Response Targets, Responsible Vulnerability Disclosure, Security Policy, Supported Versions

### Community 62 - "check_sensitive_window"
Cohesion: 0.54
Nodes (7): allows_safe_window_titles_and_blank_titles(), check_sensitive_window(), DEFAULT_BLOCKED_WINDOW_KEYWORDS, ignores_empty_user_keywords(), is_sensitive_window(), matches_all_default_keywords_case_insensitively(), matches_user_keywords_with_whitespace_trimming()

### Community 63 - "OpenFall — Phase 0 Research & Architecture Benchmarks"
Cohesion: 0.29
Nodes (7): 1. Free & Fast BYOK Vision Model Matrix, 2. Windows Screen Capture Comparison, 3. Hybrid Grounding Strategy, 4. Tauri v2 Multi-Window Overlay Architecture, 5. Safety & Emergency Stop Design, 6. Benchmark Suite (To Execute in Phase 5), OpenFall — Phase 0 Research & Architecture Benchmarks

### Community 64 - "PULL_REQUEST_TEMPLATE.md"
Cohesion: 0.29
Nodes (6): Related Issues, Safety & Privacy Checklist, Screenshots / Screen Recording, Summary, Testing & Verification, Type of Change

### Community 65 - "openai_compat.rs"
Cohesion: 0.12
Nodes (15): empty_gemini_candidates_returns_recoverable_parse_error(), extract_gemini_text(), MAX_ATTEMPTS, REQUEST_TIMEOUT_SECS, strips_v1beta_and_rejects_bad_model_names(), validates_base_url_and_redacts_debug(), is_local_host(), sensitive_header_value() (+7 more)

### Community 66 - "OpenFall — Deep Research: Open-Source Skydive Alternatives"
Cohesion: 0.33
Nodes (5): 1. Why Opensky Works With Gemini Live While OpenFall Hit Quota (`code 1011`), 2. How Top Open-Source Skydive Alternatives Work, 3. Concrete Upgrade Plan for OpenFall v0.2 (Adopting the Best Patterns), OpenFall — Deep Research: Open-Source Skydive Alternatives, What caused OpenFall to burn quota immediately:

### Community 67 - "feature_request.md"
Cohesion: 0.33
Nodes (5): Additional Context, Affected Area, Alternatives Considered, Problem Statement, Proposed Solution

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
Cohesion: 0.50
Nodes (3): formatRelativeTime(), TraceDrawer(), TraceDrawerProps

### Community 85 - "is_window_eligible_for_maximize"
Cohesion: 0.50
Nodes (4): is_window_eligible_for_maximize(), maximize_eligibility_blocks_own_hidden_minimized_and_zero_pid(), maximize_foreground_if_resizable(), maximize_foreground_if_resizable()

## Knowledge Gaps
- **44 isolated node(s):** `AllowOnce`, `AllowTask`, `Cancel`, `AskUser`, `ClickElement` (+39 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 549 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **19 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AgentAction` connect `AgentAction Enum` to `AgentOrchestrator`, `lib.rs`, `Gemini Live WebSocket Client`, `loop_detector.rs`, `.run_task`, `Double-Esc & Risk Classifier`, `Prompt Builder & JSON Parser`, `providers/mod.rs`, `gemini.rs`, `MockEnv`, `orchestrator.rs`, `AgentEnvironment`, `openai_compat.rs`?**
  _High betweenness centrality (0.055) - this node is a cross-community bridge._
- **What connects `AllowOnce`, `AllowTask`, `Cancel` to the rest of the system?**
  _44 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `SettingsWindow.tsx` be split into smaller, more focused modules?**
  _Cohesion score 0.13911290322580644 - nodes in this community are weakly interconnected._
- **Why does `UiElement` connect `UiElement` to `lib.rs`, `uia/win32.rs`, `Screen Frame Processing`, `AgentAction Enum`, `Set-of-Mark Frame Annotator`, `Prompt Builder & JSON Parser`, `ObservedScreen`, `providers/mod.rs`, `orchestrator.rs`, `uia/mod.rs`, `AgentEnvironment`, `CapturedFrame`, `read_control`, `collect_elements_from_hwnd`?**
  _High betweenness centrality (0.052) - this node is a cross-community bridge._
- **Should `AgentOrchestrator` be split into smaller, more focused modules?**
  _Cohesion score 0.11067193675889328 - nodes in this community are weakly interconnected._
- **Why does `AgentOrchestrator` connect `AgentOrchestrator` to `lib.rs`, `AgentAction Enum`, `.run_task`, `MockEnv`, `orchestrator.rs`, `AgentEnvironment`?**
  _High betweenness centrality (0.029) - this node is a cross-community bridge._
- **Should `lib.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.051582278481012656 - nodes in this community are weakly interconnected._