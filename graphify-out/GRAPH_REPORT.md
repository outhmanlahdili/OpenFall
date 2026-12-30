# Graph Report - OpenFall  (2026-12-30)

## Corpus Check
- Corpus is ~43,432 words - fits in a single context window. You may not need a graph.

## Summary
- 1064 nodes · 2190 edges · 49 communities (39 shown, 10 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 84 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Community Hubs (Navigation)
- React Frontend & Overlay UI
- Agent Orchestrator Core
- Tauri IPC & App Shell
- Gemini Live WebSocket Client
- Windows UIAutomation Walker
- Privacy Blocklist & Integration Tests
- Win32 Input & App Launcher
- GitHub Release Workflow
- Frontend Package Config
- Win32 GDI BitBlt Capture
- Speech-to-Text Client
- GitHub CI Workflow
- Win32 Hook Constants
- Screen Frame Processing
- Input Validation & Helpers
- Settings Store & KeyVault
- AgentAction Enum
- Set-of-Mark Frame Annotator
- Tauri Configuration
- Loop Detector
- TypeScript Config
- Audio Capture Dependencies
- Voice Controller
- Keyboard & Scroll Dispatch
- Double-Esc & Risk Classifier
- Audio Resampling & WAV
- Safety Watchdog Lifecycle
- HTTP Provider Timeouts
- Prompt Builder & JSON Parser
- VisionProvider Trait
- Mouse Coordinates & Drag
- Provider Retry & Backoff
- Gemini Native REST Provider
- Mouse Click Dispatch
- AgentPhase State Enum
- DPI Awareness & Screen Meta
- Low-Level Hook Callbacks
- AudioRecorder Worker
- Voice Intent Classifier
- OpenAI-Compatible Provider
- Hook Thread State
- GDI DC RAII Guards
- STT Provider Variants
- Tauri Capabilities
- CapturedFrame Finalizer
- GDI Bitmap Guard
- OpenFall Crate

## God Nodes (most connected - your core abstractions)
1. `AgentAction` - 53 edges
2. `AgentOrchestrator` - 30 edges
3. `UiElement` - 27 edges
4. `AgentEnvironment` - 24 edges
5. `MockEnv` - 23 edges
6. `PillWindow()` - 22 edges
7. `SettingsWindow()` - 22 edges
8. `AppState` - 21 edges
9. `TestEnv` - 21 edges
10. `GeminiLiveConfig` - 20 edges

## Surprising Connections (you probably didn't know these)
- `finish_voice_recording_internal()` --calls--> `classify_voice_intent()`  [INFERRED]
  src-tauri/src/lib.rs → src-tauri/src/audio/mod.rs
- `downsample_handles_empty_and_zero_params()` --calls--> `downsample_to_16k_mono()`  [INFERRED]
  src-tauri/src/audio/mod.rs → src-tauri/src/audio/recorder.rs
- `downsample_averages_stereo_and_preserves_16k_length()` --calls--> `downsample_to_16k_mono()`  [INFERRED]
  src-tauri/src/audio/mod.rs → src-tauri/src/audio/recorder.rs
- `downsample_48k_stereo_and_44k1_mono_to_16k()` --calls--> `downsample_to_16k_mono()`  [INFERRED]
  src-tauri/src/audio/mod.rs → src-tauri/src/audio/recorder.rs
- `capture_raw_screen()` --calls--> `current_timestamp_ms()`  [INFERRED]
  src-tauri/src/capture/win32.rs → src-tauri/src/capture/mod.rs

## Import Cycles
- 2-file cycle: `src-tauri/src/agent/loop_detector.rs -> src-tauri/src/agent/mod.rs -> src-tauri/src/agent/loop_detector.rs`
- 2-file cycle: `src-tauri/src/agent/mod.rs -> src-tauri/src/agent/orchestrator.rs -> src-tauri/src/agent/mod.rs`
- 2-file cycle: `src-tauri/src/providers/gemini.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini.rs`
- 2-file cycle: `src-tauri/src/providers/gemini_live.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini_live.rs`
- 2-file cycle: `src-tauri/src/providers/mod.rs -> src-tauri/src/providers/openai_compat.rs -> src-tauri/src/providers/mod.rs`
- 2-file cycle: `src-tauri/src/safety/mod.rs -> src-tauri/src/safety/privacy.rs -> src-tauri/src/safety/mod.rs`
- 2-file cycle: `src-tauri/src/audio/mod.rs -> src-tauri/src/audio/stt.rs -> src-tauri/src/audio/mod.rs`
- 3-file cycle: `src-tauri/src/providers/gemini.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini_live.rs -> src-tauri/src/providers/gemini.rs`
- 3-file cycle: `src-tauri/src/providers/gemini.rs -> src-tauri/src/providers/prompts.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini.rs`
- 3-file cycle: `src-tauri/src/agent/loop_detector.rs -> src-tauri/src/agent/mod.rs -> src-tauri/src/agent/orchestrator.rs -> src-tauri/src/agent/loop_detector.rs`
- 3-file cycle: `src-tauri/src/agent/mod.rs -> src-tauri/src/agent/orchestrator.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/agent/mod.rs`
- 3-file cycle: `src-tauri/src/providers/gemini_live.rs -> src-tauri/src/providers/prompts.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini_live.rs`
- 3-file cycle: `src-tauri/src/providers/mod.rs -> src-tauri/src/providers/openai_compat.rs -> src-tauri/src/providers/prompts.rs -> src-tauri/src/providers/mod.rs`
- 4-file cycle: `src-tauri/src/agent/mod.rs -> src-tauri/src/agent/orchestrator.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini.rs -> src-tauri/src/agent/mod.rs`
- 4-file cycle: `src-tauri/src/providers/gemini.rs -> src-tauri/src/providers/prompts.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini_live.rs -> src-tauri/src/providers/gemini.rs`
- 4-file cycle: `src-tauri/src/agent/mod.rs -> src-tauri/src/agent/orchestrator.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini_live.rs -> src-tauri/src/agent/mod.rs`
- 4-file cycle: `src-tauri/src/agent/mod.rs -> src-tauri/src/agent/orchestrator.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/openai_compat.rs -> src-tauri/src/agent/mod.rs`
- 5-file cycle: `src-tauri/src/agent/mod.rs -> src-tauri/src/agent/orchestrator.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini_live.rs -> src-tauri/src/providers/gemini.rs -> src-tauri/src/agent/mod.rs`
- 5-file cycle: `src-tauri/src/agent/mod.rs -> src-tauri/src/agent/orchestrator.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini.rs -> src-tauri/src/providers/prompts.rs -> src-tauri/src/agent/mod.rs`
- 5-file cycle: `src-tauri/src/agent/mod.rs -> src-tauri/src/agent/orchestrator.rs -> src-tauri/src/providers/mod.rs -> src-tauri/src/providers/gemini_live.rs -> src-tauri/src/providers/prompts.rs -> src-tauri/src/agent/mod.rs`

## Communities (49 total, 10 thin omitted)

### Community 0 - "React Frontend & Overlay UI"
Cohesion: 0.06
Nodes (80): dependencies, lucide-react@^0.511.0, react@^19.1.0, react-dom@^19.1.0, @tauri-apps/api@^2.5.0, zustand@^5.0.5, lucide-react, react (+72 more)

### Community 1 - "Agent Orchestrator Core"
Cohesion: 0.06
Nodes (29): AgentStatus, ActiveGuard, AgentEnvironment, AgentOrchestrator, blocks_fourth_unchanged_click_and_over_budget_actions(), ConfirmDecision, AllowOnce, AllowTask (+21 more)

### Community 2 - "Tauri IPC & App Shell"
Cohesion: 0.05
Nodes (39): AppState, delete_api_key(), find_preset(), finish_voice_recording_internal(), get_agent_status(), get_or_build_provider(), get_settings(), has_api_key() (+31 more)

### Community 3 - "Gemini Live WebSocket Client"
Cohesion: 0.06
Nodes (33): as_i64_tolerant(), build_action_tool_declarations(), cfg_host_fix(), CONNECT_TIMEOUT, decode_ws_json(), extract_server_text(), extracts_server_text_from_model_turn_and_output_transcription(), extracts_tool_calls_from_all_three_wire_locations() (+25 more)

### Community 4 - "Windows UIAutomation Walker"
Cohesion: 0.05
Nodes (23): capture_foreground_elements(), filter_and_dedup_elements(), filter_dedups_near_centers_prefers_named_caps_and_renumbers(), filter_drops_empty_non_inputs_and_keeps_empty_edits(), filter_drops_giant_and_tiny_rects(), make_el(), normalize_rect(), normalizes_and_clips_rects() (+15 more)

### Community 5 - "Privacy Blocklist & Integration Tests"
Cohesion: 0.08
Nodes (16): allows_safe_window_titles_and_blank_titles(), check_sensitive_window(), DEFAULT_BLOCKED_WINDOW_KEYWORDS, ignores_empty_user_keywords(), is_sensitive_window(), matches_all_default_keywords_case_insensitively(), matches_user_keywords_with_whitespace_trimming(), double_esc_emergency_abort_stops_mid_task() (+8 more)

### Community 6 - "Win32 Input & App Launcher"
Cohesion: 0.07
Nodes (5): CREATE_NO_WINDOW, find_installed_app_exe(), find_latest_discord_exe(), parse_version_dir(), UNICODE_BATCH_EVENTS

### Community 7 - "GitHub Release Workflow"
Cohesion: 0.07
Nodes (29): env, CARGO_TERM_COLOR, GITHUB_TOKEN, jobs, release-windows, name, on, push (+21 more)

### Community 8 - "Frontend Package Config"
Cohesion: 0.09
Nodes (27): description, devDependencies, tailwindcss@^4.1.8, @tailwindcss/vite@^4.1.8, @tauri-apps/cli@^2.5.0, @types/react@^19.1.0, @types/react-dom@^19.1.0, typescript@^5.8.3 (+19 more)

### Community 10 - "Speech-to-Text Client"
Cohesion: 0.12
Nodes (16): GEMINI_TRANSCRIPTION_PROMPT, GeminiCandidate, GeminiContent, GeminiPart, GeminiResponse, MAX_ERROR_BODY_CHARS, normalize_base_url(), normalize_gemini_base_url() (+8 more)

### Community 11 - "GitHub CI Workflow"
Cohesion: 0.08
Nodes (25): concurrency, cancel-in-progress, group, env, CARGO_TERM_COLOR, jobs, windows-ci, name (+17 more)

### Community 13 - "Screen Frame Processing"
Cohesion: 0.14
Nodes (13): bgra_to_rgb(), build_raw_capture(), capture_raw_screen(), compute_sample_hash(), converts_bgra_to_rgb(), DEFAULT_BYTE_TOLERANCE, detects_frame_diff_ratio(), frame_diff_ratio() (+5 more)

### Community 14 - "Input Validation & Helpers"
Cohesion: 0.16
Nodes (18): has_shell_metachar(), lerp_cursor_path(), maps_physical_to_absolute_mouse_coords(), motion_params_clamp_speed_percent(), open_app(), open_url(), parse_virtual_key(), parses_named_virtual_keys_case_insensitively() (+10 more)

### Community 15 - "Settings Store & KeyVault"
Cohesion: 0.18
Nodes (7): AppSettings, settings_store_corrupt_json_returns_defaults(), settings_store_missing_file_returns_defaults(), settings_store_partial_json_fills_defaults(), settings_store_roundtrip_temp_file(), SettingsStore, unique_temp_settings_path()

### Community 16 - "AgentAction Enum"
Cohesion: 0.10
Nodes (16): AgentAction, AskUser, ClickElement, ClickXy, Done, DoubleClickXy, Drag, Fail (+8 more)

### Community 17 - "Set-of-Mark Frame Annotator"
Cohesion: 0.29
Nodes (16): annotate_frame(), annotate_frame_draws_ruler_elements_and_cursor(), annotate_frame_handles_empty_and_out_of_bounds_safely(), DIGITS_5X7, draw_cursor_crosshair(), draw_number_badge(), draw_rect_outline(), draw_ruler_ticks() (+8 more)

### Community 18 - "Tauri Configuration"
Cohesion: 0.11
Nodes (18): app, security, windows, withGlobalTauri, build, beforeBuildCommand, beforeDevCommand, devUrl (+10 more)

### Community 19 - "Loop Detector"
Cohesion: 0.20
Nodes (8): caps_history_at_twelve(), DEFAULT_HISTORY_CAP, detects_three_identical_actions(), detects_three_unchanged_frames_with_different_actions(), LoopDetector, REPEAT_THRESHOLD, resets_cleanly(), stops_alternating_cycles_only_without_progress()

### Community 20 - "TypeScript Config"
Cohesion: 0.11
Nodes (17): compilerOptions, allowImportingTsExtensions, isolatedModules, jsx, lib, module, moduleDetection, moduleResolution (+9 more)

### Community 22 - "Voice Controller"
Cohesion: 0.15
Nodes (7): TranscribingGuard, VoiceController, VoiceState, Idle, Recording, Transcribing, SttClient

### Community 23 - "Keyboard & Scroll Dispatch"
Cohesion: 0.18
Nodes (13): hotkey(), is_extended_vk(), press_key(), scroll(), type_text(), hotkey(), key_flags_for_vk(), key_input() (+5 more)

### Community 24 - "Double-Esc & Risk Classifier"
Cohesion: 0.21
Nodes (10): allows_safe_actions_and_missing_labels(), distance_check_uses_euclidean_threshold(), double_esc_ignores_slow_presses(), double_esc_triggers_on_exact_boundary_and_resets(), double_esc_triggers_within_window(), DoubleEscDetector, exceeds_distance(), flags_all_risky_keywords_case_insensitively() (+2 more)

### Community 25 - "Audio Resampling & WAV"
Cohesion: 0.18
Nodes (13): downsample_48k_stereo_and_44k1_mono_to_16k(), downsample_averages_stereo_and_preserves_16k_length(), downsample_handles_empty_and_zero_params(), encode_wav_writes_valid_16k_mono_pcm_header_and_samples(), rms_level_handles_empty_silence_signal_and_clamping(), compute_rms_level(), downsample_to_16k_mono(), encode_wav_16k_mono() (+5 more)

### Community 26 - "Safety Watchdog Lifecycle"
Cohesion: 0.17
Nodes (4): reset_detectors(), reset_mouse_anchor(), SafetyWatchdog, watchdog_abort_lifecycle()

### Community 27 - "HTTP Provider Timeouts"
Cohesion: 0.19
Nodes (7): MAX_ATTEMPTS, REQUEST_TIMEOUT_SECS, MAX_ATTEMPTS, protects_custom_provider_keys(), REQUEST_TIMEOUT_SECS, validate_base_url(), SYSTEM_PROMPT

### Community 28 - "Prompt Builder & JSON Parser"
Cohesion: 0.24
Nodes (12): extract_json_objects(), MAX_ELEMENTS_IN_PROMPT, MAX_HISTORY_STEPS_IN_PROMPT, parse_action_json(), parse_clean_json_action(), parse_empty_response_returns_error(), parse_invalid_json_returns_error(), parse_markdown_fenced_json_action() (+4 more)

### Community 29 - "VisionProvider Trait"
Cohesion: 0.28
Nodes (6): BoxFuture, ModelRequest, build_live_user_prompt(), build_user_prompt(), build_user_prompt_includes_context_and_hint(), format_context()

### Community 30 - "Mouse Coordinates & Drag"
Cohesion: 0.25
Nodes (9): maps_normalized_coords_accurately(), normalized_to_physical(), click_at_cursor(), drag(), get_cursor_pos(), move_mouse_smooth(), drag(), get_cursor_pos() (+1 more)

### Community 31 - "Provider Retry & Backoff"
Cohesion: 0.29
Nodes (4): backoff_delay(), http_failure(), respects_limits_and_quota(), retry_delay()

### Community 33 - "Mouse Click Dispatch"
Cohesion: 0.29
Nodes (9): click(), MouseButton, Left, Middle, Right, button_flags(), click(), click_at_cursor() (+1 more)

### Community 34 - "AgentPhase State Enum"
Cohesion: 0.20
Nodes (10): AgentPhase, Acting, Confirming, Done, Error, Idle, Listening, Observing (+2 more)

### Community 35 - "DPI Awareness & Screen Meta"
Cohesion: 0.22
Nodes (9): current_timestamp_ms(), ensure_dpi_aware(), foreground_id(), get_screen_dimensions(), physical_to_normalized(), capture_raw_screen(), ensure_dpi_aware(), foreground_window_title() (+1 more)

### Community 36 - "Low-Level Hook Callbacks"
Cohesion: 0.33
Nodes (5): keyboard_hook_proc(), mouse_hook_proc(), post_quit(), trigger_from_hook(), current_timestamp_ms()

### Community 38 - "Voice Intent Classifier"
Cohesion: 0.28
Nodes (9): classify_voice_intent(), classify_voice_intent_covers_commands_busy_and_idle(), normalize_command_phrase(), VoiceIntent, NewTask, Pause, Resume, Steer (+1 more)

### Community 40 - "Hook Thread State"
Cohesion: 0.28
Nodes (4): GetCurrentThreadId(), HOOK_STATE, HookState, start_hooks()

### Community 41 - "GDI DC RAII Guards"
Cohesion: 0.25
Nodes (3): MemoryDcGuard, ScreenDcGuard, SelectedObjectGuard

### Community 42 - "STT Provider Variants"
Cohesion: 0.29
Nodes (4): SttProvider, GeminiFlashAudio, GroqWhisper, OpenAiCompatWhisper

### Community 43 - "Tauri Capabilities"
Cohesion: 0.33
Nodes (5): description, identifier, permissions, $schema, windows

### Community 44 - "CapturedFrame Finalizer"
Cohesion: 0.47
Nodes (5): build_captured_frame(), builds_jpeg_frame_and_detects_change(), capture_screen(), CapturedFrame, capture_screen()

## Knowledge Gaps
- **44 isolated node(s):** `openfall`, `Idle`, `Listening`, `Observing`, `Thinking` (+39 more)
  These have ≤1 connection - possible missing edges. (Counts symbols only; 353 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **10 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `UiElement` connect `Windows UIAutomation Walker` to `Agent Orchestrator Core`, `Tauri IPC & App Shell`, `Screen Frame Processing`, `Set-of-Mark Frame Annotator`, `Prompt Builder & JSON Parser`, `VisionProvider Trait`, `Mouse Coordinates & Drag`, `Provider Retry & Backoff`, `CapturedFrame Finalizer`?**
  _High betweenness centrality (0.095) - this node is a cross-community bridge._
- **What connects `openfall`, `Idle`, `Listening` to the rest of the system?**
  _44 weakly-connected nodes found - possible missing edges._
- **Should `React Frontend & Overlay UI` be split into smaller, more focused modules?**
  _Cohesion score 0.05845464725643897 - nodes in this community are weakly interconnected._
- **Why does `AgentAction` connect `AgentAction Enum` to `Agent Orchestrator Core`, `Tauri IPC & App Shell`, `Gemini Live WebSocket Client`, `Windows UIAutomation Walker`, `Loop Detector`, `Double-Esc & Risk Classifier`, `HTTP Provider Timeouts`, `Prompt Builder & JSON Parser`, `VisionProvider Trait`, `Mouse Coordinates & Drag`, `Provider Retry & Backoff`?**
  _High betweenness centrality (0.081) - this node is a cross-community bridge._
- **Should `Agent Orchestrator Core` be split into smaller, more focused modules?**
  _Cohesion score 0.055381400208986416 - nodes in this community are weakly interconnected._
- **Why does `AgentOrchestrator` connect `Agent Orchestrator Core` to `Tauri IPC & App Shell`?**
  _High betweenness centrality (0.034) - this node is a cross-community bridge._
- **Should `Tauri IPC & App Shell` be split into smaller, more focused modules?**
  _Cohesion score 0.05 - nodes in this community are weakly interconnected._