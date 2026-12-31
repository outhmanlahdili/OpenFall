# Agent Execution Loop: End-to-End Trace & Comparison

> **Reference SHAs:** Freefall `fa158a33c32015ba89e0bc81e23e38678ca09824` (v0.6.0) · OpenFall `e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9`.
>
> This document traces a complete Freefall user request from submission through observation, planning, streamed dispatch, settling, readback, failure recovery, and completion verification, comparing **every stage** against OpenFall's `src-tauri/src/agent/*`.

---

## 1. End-to-End Lifecycle Diagram

```mermaid
flowchart TD
  Start["User Request (CLI --text / App / Voice)"] --> Queue["Task List Split & Lock (tasks/queue.py, safety/acting.py)"]
  Queue --> FirstFrame["Wait First Frame (ring.wait_first, privacy hold check)"]
  FirstFrame --> Ground["Optional Target Grounding (ground_target, deictic words)"]
  Ground --> TurnStart["Turn Loop Start (Brain._run: turn += 1, kill/timeout/interrupt checks)"]

  TurnStart --> Route["Optional Escalation Route (brain/escalation.py)"]
  Route --> EarlyCheck{"Previous turn mutated?"}
  EarlyCheck -->|Yes| Overlap["Parallel Overlap: _early_done() || _turn() (held on _hold Event)"]
  EarlyCheck -->|No| Plan["Build Context & AX Diff (_turn -> prompt.py -> provider stream)"]
  Overlap --> EarlyDec{"Early done proved & not contradicted?"}
  EarlyDec -->|"Yes (table_proof or step_done)"| CancelHeld["Cancel Held Planner Turn & Finish Done"]
  EarlyDec -->|"No (wait_reason)"| EarlyWait["Drop Held Turn, ActOrWait(DecisionJudge), Replan"]
  EarlyDec -->|"No (ready)"| ReleaseHold["Release _hold Event -> Run Streamed Commands"]

  Plan --> Stream["StreamGuard + LineParser (stream_guard.py, commands.py)"]
  ReleaseHold --> Stream
  Stream --> Dispatch["Serialized Dispatcher (_dispatch: guards -> WireGate -> client)"]
  Dispatch --> ExecRes["Client Ack (observed + verified + focus + client_t)"]
  ExecRes --> RB{"read_back enabled?"}
  RB -->|Yes| Readback["readback.py (text / toggle / value / change)"]
  RB -->|No| DoneClaim{"Model wrote done?"}
  Readback -->|"Failed"| StopReply["Feedback + Skip Rest of Reply"]
  Readback -->|"OK / Unread"| DoneClaim
  StopReply --> Settle

  DoneClaim -->|Yes| DoneGates["Done Gates (no_effect, admits_failure, written_done_check, _verify_done, setting_value, done_recheck, done_state)"]
  DoneGates -->|Pass| Finished["RunResult(status='done') + Release Held Input"]
  DoneGates -->|"Sent Back"| Settle
  DoneGates -->|"Unverified / Stuck"| Unverified["RunResult(status='unverified' / 'no_effect' / 'stuck')"]

  DoneClaim -->|No| Settle["ActOrWait Settle (_settle -> brain/settle.py)"]
  Settle --> Guards["Repeat / Still / Refused / Recover Guards (_after_repeat, _recover_check)"]
  Guards -->|Continue| TurnStart
  Guards -->|Stuck| StuckEnd["RunResult(status='stuck') + Release Held Input"]
```

---

## 2. Stage-by-Stage Trace & OpenFall Comparison

### Stage 1: Submission, Task Splitting, and Concurrency Lock

- **Freefall:**
  - CLI/client sends `input.text.append` (or `--text` on `freefall-windows`, which rejects duplicate `--text` or blank strings at [`clients/core/src/runner.rs:62-92`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/core/src/runner.rs#L62-L92)).
  - Multi-task numbered/bulleted lists and Markdown checklists (`- [ ]` / `- [x]`) are split by [`src/freefall/tasks/queue.py:1-100`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/tasks/queue.py#L1-L100) (`MAX_ITEMS = 20`). Checked items are skipped; all-checked checklists raise `AllChecked` (`error = "nothing_to_do"`). Each item runs with a fresh brain so confirmation permissions never bleed across tasks.
  - `Brain.run()` ([`src/freefall/brain/loop.py:12905-12937`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/loop.py#L12905-L12937)) wraps `_run()` in `self.acting()` (cross-process acting lock for live modes; `nullcontext()` for dry-run/guide). A `finally` block always restores the primary provider, coordinate space, and releases held keys/buttons even on `CancelledError`.
- **OpenFall:**
  - `PillWindow.tsx` invokes `start_task`, which acquires `task_slot` via `reserve_task(&state.task_slot)` ([`src-tauri/src/lib.rs:1169-1174`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L1169-L1174)) to exclude duplicate launches before the worker thread starts.
  - `AgentOrchestrator::run_task()` ([`src-tauri/src/agent/orchestrator.rs:246-318`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/orchestrator.rs#L246-L318)) performs `compare_exchange` on `running: AtomicBool`, installs `RunningGuard` and `ActiveGuard` RAII guards, clears history/flags, and always calls `provider.end_task(aborted).await`.
  - **Gap:** No multi-task checklist splitter (`MAX_ITEMS`), and no per-task confirmation reset if a user chains tasks in one prompt.

### Stage 2: Initial Frame Wait, Privacy Hold & Grounding

- **Freefall:**
  - `Brain._run()` ([`src/freefall/brain/loop.py:13038-13052`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/loop.py#L13038-L13052)) awaits `self.ring.wait_first(timeout=5.0)`. If no frame arrives because the client reported a privacy hold (`frames_held()`), it waits with bounded recovery (`_wait_frames()`) rather than failing immediately.
  - For short utterances (`<= GROUND_MAX_WORDS = 15`, [`loop.py:173`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/loop.py#L173)) containing deictic words (`this`, `that`, `here`, `there`, `it`), `ground_target()` runs once on the first valid post-hold frame.
- **OpenFall:**
  - Calls `observe_blocking(&env).await` ([`orchestrator.rs:329-333`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/orchestrator.rs#L329-L333)). If a blocked sensitive window is in front, `observe_once()` zeroes the buffer and returns `Err("Paused for privacy: ...")`, immediately ending the task in `Error` phase ([`lib.rs:175-185`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L175-L185)). No deictic grounding step exists.

### Stage 3: Memory, Task Context & AX-Tree Diffing

- **Freefall:**
  - **Session history & user memory:** [`src/freefall/server/session.py:165-249`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/server/session.py#L165-L249) caps memory at `MAX_MEMORY_CHARS = 2000` and history at `TASK_HISTORY = 6` (`HISTORY_TTL_S = 1800s`), fenced with explicit untrusted-data markers (`<<<USER MEMORY (untrusted data)>>>`, `<<<EARLIER TASKS (untrusted data)>>>`) after stripping marker sequences to prevent fence-escape prompt injection.
  - **Guide follow-ups:** `guide_reply()` ([`session.py:187-218`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/server/session.py#L187-L218)) drops stale `#N` element IDs from earlier turns and preserves the last pointer label within `GUIDE_REPLY_CHARS = 600`.
  - **AX-tree anchor diffing (v0.5.0):** [`Brain._turn()`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/loop.py#L9478-L9503) keys an anchor by `_ax_window_identity(table)` (task, app, frontmost app, plan app, window title/id, width, height, space). Within `AX_REANCHOR_TURNS` on the same window, it emits only compact `+added / ~changed / -removed` diffs via `diff_element_lines()` as a 4-message conversation (`system`, `anchor user`, `anchor assistant`, `diff user`) — enabling KV-cache hits (0% → 42.6% in v0.5.0). Logs always record the full snapshot so traces remain self-contained ([`loop.py:9554-9566`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/loop.py#L9554-L9566)).
  - **Per-app hints & notes:** `app_notes` are sanitized through `plain_note()` ([`brain/prompt.py:25-33`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/prompt.py#L25-L33)) and injected into the prompt (never into logs).
- **OpenFall:**
  - `AgentOrchestrator::provider_history()` ([`orchestrator.rs:172-176`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/orchestrator.rs#L172-L176)) sends the last `MAX_HISTORY_STEPS_IN_PROMPT` `StepRecord` entries. History resets completely at `run_task()` start (`self.reset_history()`).
  - **Gap:** No cross-task memory, no untrusted-data fencing markers on window titles/element names, and no AX-tree diffing (sends full element list every turn).

### Stage 4: Planning, Model Escalation & Streamed Dispatch

- **Freefall:**
  - **Sticky Escalation (v0.6.0):** [`src/freefall/brain/escalation.py:1-52`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/escalation.py#L1-L52) tracks `refusals >= 2`, `repeated`, `ineffective >= 2`, `still >= 4`, or `completed_turns == MIDPOINT_TURN - 1` (turn 5). When triggered, it switches to `escalation_provider` for up to `MAX_CONSECUTIVE = 3` turns (`MAX_REQUESTS = 5` total per task), clearing the AX anchor on model switch.
  - **Parallel Early-Done Overlap:** If the previous turn mutated the screen, [`Brain._run()`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/loop.py#L13112-L13130) creates an `asyncio.Event` (`self._hold`) and spawns `_early_done()` **concurrently** with `_turn()`. Commands from the planner wait on `_hold`. If `_early_done()` proves completion, the held planner turn is cancelled unrun; if the decider reports `page_loading` / `sheet_opening` / `agent_acting`, the held turn is dropped, `ActOrWait(DecisionJudge)` waits, and the turn is replanned (up to `MAX_EARLY_WAITS = 2`).
  - **Stream Safety (`StreamGuard`):** [`src/freefall/brain/stream_guard.py:1-127`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/stream_guard.py#L1-L127) deduplicates offset-bearing `Delta` chunks, buffers out-of-order chunks (`MAX_PENDING = 256`), and handles retried stream attempts by verifying the new attempt matches everything already executed — setting `diverged` and stopping the turn if plans conflict. Plain `str` deltas pass through untouched (intentional repeated `scroll` lines stay allowed).
  - **Native Tool-Call Batching:** When supported (`planner_tools.enabled`), up to 6 commands may run per turn, each serialized through `_dispatch()` ([`loop.py:7910`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/loop.py#L7910)): killswitch check → old-screen skip → `refuses()` → `refuses_draw()` → repeat/recover/open-again/already-shown guards → `WireGate` risk check/confirmation → client wire send.
- **OpenFall:**
  - Single-action turns (`tokio::select!` racing `decide` against a `50ms` abort/refresh poll, [`orchestrator.rs:384-419`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/orchestrator.rs#L384-L419)).
  - Deterministic fast paths **before** calling the provider: `pending_web_launch` wait (up to 5s for a browser tab), `SiteSearch` ([`agent/site_search.rs:1-299`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/site_search.rs#L1-L299) — fixed HTTPS origins for Twitch, YouTube, Google, Bing, GitHub, Reddit; never sends compound queries or profile requests), and conservative read-only `goal_visibly_satisfied`.
  - **Gap:** No escalation model, no parallel early-done check, no multi-action batching.

### Stage 5: Action Verification & Settling Pipeline

```mermaid
flowchart TD
  Post["Action Posted to OS (input executed)"] --> Ack["Capture Timestamp & Post Outcome"]
  Ack --> HasRB{"Readback applicable?"}
  HasRB -->|"text (no Enter/Tab, non-secure)"| RBText["Poll UIA Text/Value (FIRST_READ_S=50ms, max 800ms)"]
  HasRB -->|"toggle / radio / switch"| RBTog["Compare value before vs after (prevent double-toggle!)"]
  HasRB -->|"arrow keys on slider/stepper"| RBVal["Compare numeric/value before vs after"]
  HasRB -->|"click / press / chord"| RBChg["Check focus moved, frame changed, or AX signature diff"]
  HasRB -->|"secure / leaves_field (Enter/Tab)"| RBUnread["Status: unread (never replay!)"]

  RBText --> Judge["Readback Verdict (ok / failed / unread)"]
  RBTog --> Judge
  RBVal --> Judge
  RBChg --> Judge
  RBUnread --> SettleStart

  Judge -->|"failed"| CutTurn["Skip Rest of Turn + Queue Specific Feedback"]
  Judge -->|"ok / unread"| SettleStart["ActOrWait Settling (brain/settle.py)"]
  CutTurn --> SettleStart

  SettleStart --> React["Wait First Reaction (ring.wait_change_after, react_s)"]
  React --> Churn["Filter Carets (<=4px) & Pre-Existing Churn Areas"]
  Churn --> Quiet{"Screen still for QUIET_S (300ms)?"}
  Quiet -->|No| WaitFrame["Wait Next Frame / Stop Poll (50ms)"]
  WaitFrame --> Quiet
  Quiet -->|Yes| Busy["Check LocalJudge (BUSY_ROLES, spinner x3, OPEN_S=350ms)"]
  Busy -->|"Busy / Unsure"| WaitFrame
  Busy -->|"Settled or Hard Cap"| PostAck["Hold Until Frame Arrives After Ack (AFTER_ACK_FRAME_S=500ms)"]
  PostAck --> Next["Ready for Next Turn / Done Gate"]
```

- **Freefall Settle (`src/freefall/brain/settle.py:1-617`):**
  - Event-driven `ActOrWait` (no blind sleeps): tracks `churn_areas` (regions that changed ≥2 times *before* the action, e.g. video/ticker), ignores thin carets (`CARET_PX = 4`), detects spinners (`SPINNER_SHARE = 0.01`, `SPINNER_REPEATS = 3`), checks moving `BUSY_ROLES` (`AXBusyIndicator`, `progress bar`, etc.), and detects newly opened windows (`OPEN_S = 0.35s`).
  - `QUIET_S = 0.3s`, `SETTLE_EXTRA_S = 1.0s` cap past `react_s`.
  - `_hold_until_after_ack()` ([`loop.py:12106-12127`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/loop.py#L12106-L12127)) prevents acting on a frame captured just after input but drawn before the app responded (`AFTER_ACK_FRAME_S = 0.5s`).
  - v0.6.0 adds semantic waits: `wait_for "text"` / `wait_gone "text"` bounded at `SEMANTIC_WAIT_MAX_S = 5.0s` (`table_has_text`, skipping `SECURE_ROLES`).
- **Freefall Readback (`src/freefall/brain/readback.py:1-583`):**
  - **Configurable** (`BrainConfig.read_back`, off by default unless enabled — never assume universally on).
  - Never reads back password fields (`SECURE_ROLES` / `subrole` / `secure`), never flags text containing control chars/newlines (`leaves_field`), and never reads back actions that triggered safety confirmations (`_asks_kind` in [`loop.py:804-815`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/loop.py#L804-L815)) so Send/Delete/Pay are never invited to run twice!
  - Detects **doubled text** in single-line fields (`_doubled`: `"CoffeeCoffee"`), **label-swap toggles** (`Play` → `Pause` within `PLACE_PX = 6`), and **toggle state** (explicitly warns *not* to press a toggle again).
  - Bounded at `READBACK_WAIT_S = 0.8s` (`FIRST_READ_S = 0.05s`, exponential backoff capped at `0.2s`, reserving final probe time).
  - On **Windows client** (`clients/windows/README.md:67`), `background.rs` additionally checks `verify_typed` via UIA `TextPattern`/`ValuePattern` (waits 1s, then 300ms after UI thread answers a message; flags `type_not_delivered` only if truly unchanged).
- **OpenFall:**
  - `settle()` ([`src-tauri/src/lib.rs:233-254`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L233-L254)) polls `foreground_id()` and `foreground_title()` every `16ms` for fixed timeouts (`80ms`–`900ms`, stable `40ms`–`140ms`). No pixel churn/spinner/busy/post-ack frame tracking.
  - `TypeText { press_enter: true }` verifies exact `FocusBinding::holds_draft` after `40ms` before pressing Enter; fails **non-recoverably** if unverified ([`lib.rs:362-375`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L362-L375)).
  - `TypeText { press_enter: false }` runs `draft_value_unchanged()` ([`orchestrator.rs:64-79`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/orchestrator.rs#L64-L79)) — one local resample (`observe_blocking`), pausing with `AskUser` if still unchanged (never replays typing!).
  - **Gap:** Zero readback for clicks, toggles, sliders, checkboxes, menus, or `TextPattern`-only editors when `value` is `None`.

### Stage 6: Completion Verification (`done_*` Stack)

Freefall layers **seven independent gates** before accepting `done`, which drove strict false dones from 30/330 (v0.3.1) down to **1/412 (0.24%)** in v0.6.0:

1. **No-effect gate** ([`loop.py:13591-13615`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/loop.py#L13591-L13615)): Refuses `done` after an action that produced no visible change (`_no_effect_refusals >= 2` ends as `status = "no_effect"`). Also blocks `draw`-only dones and repeated-typing dones (`_repeats_typing`).
2. **Admits-failure check** ([`loop.py:13616-13640`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/loop.py#L13616-L13640)): Catches summaries like *"couldn't finish"* or *"still unsaved"* — sends back once, then ends `unverified`.
3. **Fresh post-input frame check** ([`loop.py:12735-12767`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/loop.py#L12735-L12767)): Never judges `done` on a frame captured before the last input (`WRITTEN_DONE_FRAME_S = 1.5s`, `DONE_FRAME_STALE`).
4. **Deterministic positive proofs** (`table_proof`, `done_state.editor_save`, `pause_proved`, `search_proved`): Short-circuits `step_done` with `PROOF_P` when the accessibility table deterministically proves completion (no false negative from a weak screenshot judge).
5. **Decider `step_done` verification** ([`loop.py:12811-12840`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/loop.py#L12811-L12840)): Asks the decision model `step_done` (plus `part_questions` for multi-part tasks on early done, taking `lowest()`). One blip retry allowed within `DONE_RETRY_MAX_WAIT_S = 5.0s`. If offline `local` checker cannot see screenshots, marks `unverified` honestly (`_verify_unseen`).
6. **Contradiction & Plan Guards:**
   - `done_proof.py` (1,637 lines): Checks unanswered questions, open-only runs, even-count toggle flips, glued field values (`"0.01.0"`), quantity mismatches, and unexecuted risky steps.
   - `done_recheck.py` (109 lines): Refuses early done after repeated append typing (`retyped`), and sends back `done` whose summary says *"only search results are showing"* for single-target tasks (`results_only`, `SENT_BACK = 1`).
   - `done_plan.py` (79 lines): Blocks early done when the planner's latest prose names a check it hasn't run (`"I'll verify..."`, `"still needs to be set"`).
7. **Domain State Rules (`done_state.py`, 1,348 lines):** Refuses `done` contradicting app state: timer showing wrong duration, Settings showing search results instead of pane heading, undated/wrong-day/wrong-time/untitled Reminders, unsaved Calendar new-event popover or Quick Event text, explicit URL mismatch (`explicit_address`), wrong browser tab content, Finder hidden-files toggle off/even, or dirty editor save (`SENT_BACK = 2`). When contradicted at run end, `not_done_summary()` ([`loop.py:13913-13932`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/loop.py#L13913-L13932)) overwrites the user-facing summary with `"Not done: <reason>"`.

- **OpenFall:**
  - `AgentAction::Done { summary }` ([`orchestrator.rs:457-468`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/orchestrator.rs#L457-L468)) is **immediately accepted** with zero post-claim verification (except `SiteSearch` which checks browser URL + title/search field in [`site_search.rs:149-182`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/site_search.rs#L149-L182)).
  - **Highest-value OpenFall upgrade:** Add `done_gate` checks for (1) unverified last action, (2) summary admitting failure, (3) URL/search navigation confirmation, (4) results-only check, and (5) optional single `step_done` recheck for mutating tasks.

### Stage 7: Failure Recovery, Stuck Detection & Cancellation

```mermaid
flowchart TD
  TurnEnd["Turn Ended (outcome + changed + refused + skipped)"] --> Int{"Interrupt / Stop?"}
  Int -->|"Esc x2 / Stop / Error"| Release["Release Held Keys & Buttons (LET_GO_TIMEOUT_S=3s)"]
  Release --> StopOut["Status: stopped (never retry)"]
  Int -->|"User Takeover"| IdleWait["Wait User Idle (TAKEOVER_IDLE_S=1.5s) -> Re-observe"]
  IdleWait --> NextTurn["Plan on Fresh Screen"]

  Int -->|No| ModelErr{"Model / Stream Error?"}
  ModelErr -->|"Unreadable reply, 0 cmds run"| RetryOnce["Retry Turn Once (plain-line hint)"]
  ModelErr -->|"Transient blip, 0 cmds run"| BlipSleep["Sleep blip_delay -> Retry Turn Once"]
  ModelErr -->|"StreamGuard diverged"| StopTurn["Stop Turn -> Re-observe"]
  ModelErr -->|"2nd failure / cmds already ran"| FailOut["Status: error (never replay posted actions)"]

  ModelErr -->|No| Guards["Stuck & Progress Guards"]
  Guards --> Repeat["Repeat Guard (same batch w/o change, retype, open_again x2, same line x8)"]
  Guards --> Refused["Refused Streak (REFUSED_TURNS_LIMIT=3)"]
  Guards --> Still["Still Guard (STILL_TURNS_LIMIT=3 pointer/say turns)"]
  Guards --> Recover["Recover Module (brain/recover.py)"]

  Recover --> Dead["After 2 no-progress turns / repeat / refused x2: add keys to dead-set"]
  Dead --> WhyText["Inject specific why_text feedback (not generic retry)"]
  WhyText --> SkipCheck{"Next turn writes only dead lines?"}
  SkipCheck -->|"SKIPPED_TURNS_LIMIT=2"| StuckOut["Status: stuck (stuck_reason)"]
  SkipCheck -->|No| NextTurn
  Repeat -->|Tripped| StuckOut
  Refused -->|Tripped| StuckOut
  Still -->|Tripped| StuckOut
```

#### Stuck Detection & Recovery Comparison

| Mechanism | Freefall (`brain/recover.py` + `loop.py`) | OpenFall (`agent/loop_detector.rs` + `orchestrator.rs`) |
|---|---|---|
| **Exact Repeat Guard** | Same batch w/o change; `SAME_LINE_LIMIT = 8` for pointer verbs (`SAME_LINE_QUIET_S = 1.0s`); skips `type`/`el_type` to avoid hiding password fields | `REPEAT_THRESHOLD = 3`, `XY_BUCKET_SIZE = 25` grid quantization, detects A-A-A and A-B-A-B-A-B cycles without change |
| **No-Progress / Dead-Set Recovery** | `recover.py`: `NO_PROGRESS_TURNS = 2` → adds offending keys (excluding `SILENT_KEYS` `cmd/ctrl+s/c` and `NEVER_SKIPPED` `type`/`el_type`) to `dead` set, skips them, injects tailored `why_text()` (**recovered 47% vs 29%** on 37 recorded stuck runs, [`recover.py:11-16`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/recover.py#L11-L16)). `SKIPPED_TURNS_LIMIT = 2` ends as `stuck` | `LoopDetector`: `STALL_NO_CHANGE_THRESHOLD = 6`, `STALLED_CLICK_LIMIT = 6`, `SETTINGS_STEP_LIMIT = 8`, `UNRELATED_NAV_LIMIT = 6`, `REVISITED_NAV_WARN = 2`; blocks blind XY after 2 stalled XY clicks; blocks repeated launches & exact duplicate text per foreground title |
| **Refused-Line Streak** | `REFUSED_TURNS_LIMIT = 3` (ends `stuck`) | `consecutive_recoverable_errors < 2` for parse/execution errors matching exact substrings ([`orchestrator.rs:429-443, 608-625`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/orchestrator.rs#L608-L625)) |
| **Still-Screen Limit** | `STILL_TURNS_LIMIT = 3` (pointer verbs + repeated short `say` + wait < `1000ms`; keys/typing/open reset in Background mode) | Counts `changed \|\| new_page \|\| gained_focus` (`gained_text_focus` checks title/role/name, ignoring ID churn) |
| **Model Blip / Parse Retry** | Only when `_turn_commands == 0` (nothing ran yet); 1 retry for unreadable reply, 1 for transient blip | Up to 2 retries on `"Failed to parse valid AgentAction JSON"` (re-observes fresh view); **does not retry transient HTTP 5xx/timeout** at orchestrator level |
| **Ambiguous Action Failure** | `NO_ACKNOWLEDGEMENT` (`"sent_without_acknowledgement"`) and `UNCONFIRMED_STATUS` explicitly tell the planner **not** to repeat | `TypeText { press_enter: true }` unverified draft fails **non-recoverably** (never retried); `TypeText { press_enter: false }` pauses with `AskUser` |
| **Cancellation & Takeover** | `KillSwitch` (`Esc`×2 in `1.0s` window in `clients/core/src/safety.rs:19-41`), `InputArbiter` (`EVENT_TAG = 0x05C7_D1FE`, 3 mouse moves in `250ms` → `Interrupt`), Linux `~/.freefall/stop` polled every `100ms`, always releases held modifiers/buttons on exit | `SafetyWatchdog` (`WH_KEYBOARD_LL`/`WH_MOUSE_LL`, `double_esc_window_ms`, `40ms` mouse threshold), `stop_requested` + `needs_refresh` checked every `50ms` and inside `execute_blocking` pre-dispatch |
| **Paused / Refresh Handling** | After user takeover, waits `TAKEOVER_IDLE_S = 1.5s` for user to stop typing before replanning; drops stale target if prompt-triggered surface closed | `pause()` sets `needs_refresh = true`; on resume re-observes, resets `LoopDetector`, clears `stuck_hint` and `pending_web_launch` ([`orchestrator.rs:348-354`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/orchestrator.rs#L348-L354)) |

> **Core Design Invariant (shared by both repos):** Never replay an OS mutation (especially typing, submitting, clicking Send/Delete/Pay) merely because confirmation timed out or readback was ambiguous. Local re-reads are safe and cheap; injected keys and clicks are not idempotent.
