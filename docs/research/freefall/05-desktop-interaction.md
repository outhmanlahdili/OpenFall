# 05 — Desktop Interaction, Focus Verification & Problem A Deep Dive

Source-level comparison of **Freefall** (`v0.6.0`, commit [`fa158a33`](https://github.com/walidboulanouar/freefall/tree/fa158a33c32015ba89e0bc81e23e38678ca09824)) and **OpenFall** (baseline commit [`e7777ee2`](https://github.com/outhmanlahdili/OpenFall/tree/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9)) covering pointer/keyboard injection, Unicode/RTL/surrogate pairs, shortcuts, scroll/drag, foreground activation, target identity, UIA patterns, Chromium/Electron chat composers, duplicate-submit prevention, and a deep dive into **Problem A ("Agent clicks an input but cannot type")** including direct reviews of OpenFall commits [`187a257`](https://github.com/outhmanlahdili/OpenFall/commit/187a2572e978bba242a273f0b60374a0beac8d7d) and [`732d5d7`](https://github.com/outhmanlahdili/OpenFall/commit/732d5d72d359e500727d14c35de77bff41411e7f).

---

## 1. Interaction Model & Low-Level Injection Comparison

| Capability | Freefall (Python `act/` + Windows Rust `clients/windows/`) | OpenFall (`src-tauri/src/input/`, `uia/`, `agent/`) |
|---|---|---|
| **Dual execution modes** | **Background** (UIA patterns `Invoke`/`Toggle`/`Select`/`Expand`/`SetValue`/`DefaultAction` + `PostMessageW`, pointer untouched) and **Drive** (`SendInput` tagged with `EVENT_TAG`) ([`win/ax.rs:304-327`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/win/ax.rs#L304-L327), [`win/input.rs:680-975`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/win/input.rs#L680-L975)) | **Drive-only** via `SendInput` (absolute mouse + Unicode/VK keyboard); Windows detects injected events via `LLMHF_INJECTED` |
| **Mouse mapping & accuracy** | Virtual-desktop `MOUSEEVENTF_VIRTUALDESK` over `SM_X/Y/CX/CYVIRTUALSCREEN`: `(((pixel + 0.5) * 65536.0 / size) - 0.5).ceil()` ([`keys.rs:144-149`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/keys.rs#L144-L149)) | Primary-screen only (`SM_CXSCREEN`, `SM_CYSCREEN`): `(pixel * 65536 + 32768) / size` ([`input/mod.rs:105-116`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/input/mod.rs#L105-L116)), verified by unit tests across 1366/1920/2560/3840 widths |
| **Mouse motion & click guard** | Direct jump in Drive (`MouseMove`); pre-click `layout.rs` Win32 Z-order + child-HWND snapshot (`STALE` if moved, zero COM/UIA cost) ([`layout.rs:150-185`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/layout.rs#L150-L185)) | Smoothstep lerp path (`2..14` steps, `1..8ms` delay) ([`input/mod.rs:19-33, 119-125`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/input/mod.rs#L19-L33)); post-move `ElementFromPoint` + `is_compatible_target` check + `get_cursor_pos() == (x, y)` guard + `ensure_pill_clear_of` ([`lib.rs:331-355`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L331-L355)) |
| **Keyboard typing pacing** | **1 char per `SendInput` call, `TYPE_GAP_MS = 15ms`** (measured exact 30/30 vs 3/10 burst on Win11 Notepad, public #939) ([`keys.rs:173-209`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/keys.rs#L173-L209)). Python `act/windows.py` also groups **grapheme clusters** (ZWJ emoji, flags, combining marks, keycaps) via `typing_clusters()` ([`act/windows.py:210-222`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/act/windows.py#L210-L222)) | Batches up to `UNICODE_BATCH_EVENTS = 64` `INPUT` structs per `SendInput` call ([`input/win32.rs:28, 287-315`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/input/win32.rs#L28)). Keeps UTF-16 **surrogate pairs** grouped ([`input/mod.rs:241-262`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/input/mod.rs#L241-L262)), **does not** group ZWJ/combining grapheme clusters and **does not** pace between chars |
| **Unicode / VK hybrid typing** | Python `WindowsBackend._real_key_inputs()` uses `VkKeyScanExW` + `ToUnicodeEx(..., TOUNICODE_KEEP_STATE)` dead-key probe + CJK IME check (`0x04/0x11/0x12`) + Caps Lock guard so plain chars resist Win11 Notepad `VK_PACKET` coalescing ([`act/windows.py:303-370`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/act/windows.py#L303-L370)). Rust client uses `KEYEVENTF_UNICODE` directly | Pure `KEYEVENTF_UNICODE` for all non-control chars; `\r\n`/`\r`/`\n` → `VK_RETURN`, `\t` → `VK_TAB`, other control chars dropped ([`input/mod.rs:241-262`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/input/mod.rs#L241-L262)) |
| **RTL & format chars** | `readback.py:_norm()` applies `NFKC`, strips Unicode `Cf` format chars (LRM/RLM/ZWSP), collapses whitespace ([`readback.py:166-171`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/readback.py#L166-L171)). Exact `EM_REPLACESEL` comparison normalizes `\r\n`/`\r` only ([`background.rs:227-235`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/background.rs#L227-L235)) | Preserves exact RTL/Arabic/whitespace during `same_field_holds_draft` (tested with `"Bonjour مرحبا"` in [`uia/mod.rs:198-219`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/mod.rs#L198-L219)); no `Cf` normalization if an app inserts bidi marks |
| **Shortcuts & modifier safety** | `modifier_guard` refuses starting if user holds Shift/Ctrl/Alt/Win (excluding `agent_holds`); `HeldLayout<HKL>` releases held punctuation keys under original keyboard layout; `TypingWatch` checks hooks/user-input/modifiers/foreground before **every** typed char ([`keys.rs:256-360, 466-490`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/keys.rs#L256-L360)) | `ModifierGuard` RAII releases modifiers in reverse order + per-key fallback ([`input/win32.rs:205-254`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/input/win32.rs#L205-L254)); `Win+Up` mapped to idempotent `maximize_foreground_if_resizable()` ([`input/win32.rs:332-336`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/input/win32.rs#L332-L336)); no pre-typing user-modifier guard or mid-string `TypingWatch` |
| **Scroll & Drag** | Vertical + horizontal scroll (`MOUSEEVENTF_WHEEL` + `MOUSEEVENTF_HWHEEL`, lines × `40` wheel units, checked `i16`) ([`keys.rs:36-41, 569-586`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/keys.rs#L36-L41)); drag refused in Background mode | Vertical scroll only (`MOUSEEVENTF_WHEEL`, raw `delta_y`); drag uses smoothstep move + `MouseButtonGuard` RAII + `ensure_pill_clear_of_rect` ([`input/win32.rs:256-284`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/input/win32.rs#L256-L284)) |
| **Foreground activation** | `WindowsFrontApp.activate()` restores minimized windows and calls `AttachThreadInput` + `SetForegroundWindow`; `PlannedWindow` binds keyboard lines to last left-click window and detects `WINDOWS_TRANSIENT_EXES` ([`act/focus.py:388-475`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/act/focus.py#L388-L475), [`brain/planned_window.py:66-122`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/planned_window.py#L66-L122)) | Fail-closed only: checks `view != (capture::foreground_id(), w, h)` and aborts with error if foreground changed ([`lib.rs:325-327`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L325-L327)); never steals focus back |
| **Safe app / URL launch** | Process/App-path helpers | Explicit exe lookup + `has_shell_metachar` + `resolve_chromium_profile_dir` (refuses ambiguous profiles) + `ShellExecuteW` (`http`/`https`/allowlisted `ms-settings:` only) ([`input/mod.rs:285-530`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/input/mod.rs#L285-L530), [`input/win32.rs:508-572`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/input/win32.rs#L508-L572)) |
| **Typed-text redaction** | `clients/core/src/typed.rs:14-48` replaces quoted values with `[typed N chars]` | `trace_action_detail()` logs `Type N characters[ + Enter]` ([`orchestrator.rs:1148-1154`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/orchestrator.rs#L1148-L1154)); `loop_detector.rs:464-469` omits draft text in hints |

---

## 2. Target Identity & UIA Text Pattern Support

### Target Identity: `RuntimeId` vs Role / Name / Bounds
**Verified finding across both codebases:** **Neither Freefall Windows nor OpenFall reads `UIA_RuntimeIdPropertyId` / `GetRuntimeId()`.**
- **Freefall Windows** binds app instances via `(pid, start_time)` (`TargetBinding`) and locates elements across reads via `role + title + label + automation_id + rect ± 1px` ([`clients/windows/src/uia.rs:348-393`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/uia.rs#L348-L393)), storing the live `IUIAutomationElement` in `WinAx::store` between `tree()` and `act()`.
- **OpenFall** uses two mechanisms:
  1. **Cross-step (click):** `is_compatible_target()` matches `name` (case-insensitive), `role` (or clickable wrapper equivalence), `value` (for `edit`/`combo_box`), and bounds drift `<=8` (or center drift `<=24` with padded hit) ([`uia/mod.rs:109-160`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/mod.rs#L109-L160)).
  2. **Within-dispatch (type+Enter):** `FocusBinding` retains the live `IUIAutomationElement` on the synchronous execution thread and verifies `automation.CompareElements(&self.node, &node)` before pressing Enter ([`uia/win32.rs:210-252`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/win32.rs#L210-L252)).
  - **Gap:** Because `UiElement` carries no `runtime_id`, two unnamed or identically named controls (e.g., two search boxes or chat drafts in split panes) cannot be distinguished reliably across `observe()` → `execute()`, and `draft_value_unchanged` must fall back to matching `(role, name, bounds)` ([`orchestrator.rs:71`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/orchestrator.rs#L71)).

### `ValuePattern` vs `TextPattern` vs `TextEditPattern`
**Neither codebase uses `IUIAutomationTextEditPattern`.** However, there is a major gap in `TextPattern`:
- **Freefall Windows** ([`clients/windows/src/win/input.rs:400-467, 566-599`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/win/input.rs#L400-L467)): Prefers `IUIAutomationTextPattern` (`DocumentRange().GetText(cap)` + `GetSelection()` single-range text) before falling back to `IUIAutomationValuePattern`. Supports `EDIT | COMBO_BOX | DOCUMENT` up to `MAX_READBACK_CHARS = 65_536` ([`background.rs:21, 198-200`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/background.rs#L21)), checks password status across up to `40` raw-view ancestors (`is_password_or_under`), and wraps UIA with `CUIAutomation8` `2000ms` connection/transaction timeouts ([`win/input.rs:546-556`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/win/input.rs#L546-L556)). For background `DOCUMENT` controls (e.g., Windows 11 Notepad RichEdit) where `WM_CHAR` is silently dropped, it falls back once to non-activating `EM_REPLACESEL` with fail-closed password & read-only checks ([`win/input.rs:617-680`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/win/input.rs#L617-L680)).
- **OpenFall** ([`src-tauri/src/uia/win32.rs:123-160`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/win32.rs#L123-L160)): Supports **`IUIAutomationValuePattern` only**, caps observed values at `MAX_OBSERVED_VALUE_CHARS = 200` ([`uia/mod.rs:3`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/mod.rs#L3)), checks only `edit | combo_box`, has no `GetSelection()` awareness, and uses `CUIAutomation` without timeouts.

---

## 3. Why Chromium / Electron / Antigravity / VS Code Composers Break UIA

Modern chat composers (Antigravity, VS Code Copilot/Chat, Slack, Discord, ChatGPT web, Claude web) are typically `<div role="textbox" contenteditable="true">` or Monaco/ProseMirror/Lexical/TipTap editors inside a single Chromium render HWND (`layout.rs:208`). On Windows UIA they exhibit six recurring quirks:
1. **Non-`Edit` control types:** Exposed as `Document`, `Group`, `Custom`, or `Pane` rather than `UIA_EditControlTypeId` — OpenFall's `INTERACTIVE_TYPES` and `read_control()` drop them completely ([`uia/win32.rs:55-69, 104-121`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/win32.rs#L55-L69)).
2. **Missing or read-only `ValuePattern`:** `contenteditable` nodes often expose `TextPattern` (or `TextPattern2`) *instead of* `ValuePattern`, or return `S_OK` with empty/placeholder strings (`aria-placeholder`) that disappear or disagree on focus.
3. **Wrapper focus mismatch:** Clicking the composer card/label lands on a child `Text` or parent `Group`/`Pane` wrapper; the DOM editor either doesn't receive focus yet or moves focus asynchronously to an inner node.
4. **Dynamic bounding box growth:** Multi-line composers auto-expand vertically as text wraps. OpenFall's `same_field_holds_draft` intentionally allows `bounds` growth ([`uia/mod.rs:174-182, 206-207`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/mod.rs#L174-L182)), whereas `draft_value_unchanged` still checks `a.bounds != b.bounds` ([`orchestrator.rs:71`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/orchestrator.rs#L71)).
5. **Delayed / coalesced accessibility sync:** Chromium's AX tree updates asynchronously after `SendInput`. OpenFall allows one local `observe_blocking()` resample in `draft_value_unchanged` ([`orchestrator.rs:690-699`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/orchestrator.rs#L690-L699)), versus Freefall's bounded `1000ms + 300ms` polling loop (`verify_typed` in [`background.rs:413-463`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/background.rs#L413-L463)) and `800ms` `readback.py`.
6. **Dropped bursts & `beforeinput` interception:** Apps can swallow or coalesce burst `KEYEVENTF_UNICODE` events (`SendInput` returns `sent == len`, yet characters are lost or rejected — exercised by OpenFall's fixture [`tests/fixtures/draft-composer.html:19`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/tests/fixtures/draft-composer.html#L19)).

---

## 4. Deep Dive on Problem A ("Agent Clicks an Input but Cannot Type")

### Review of OpenFall Commit [`187a257`](https://github.com/outhmanlahdili/OpenFall/commit/187a2572e978bba242a273f0b60374a0beac8d7d)
*"Recognize focused chat inputs and recheck keyboard focus before typing"* (9 files, +146/-16):
- **Root causes it fixed:**
  - Models repeatedly clicked an already-focused chat composer because UIA rows did not report keyboard focus.
  - Taskbar cache could have preserved stale focus flags across steps.
  - `LoopDetector` treated clicking a composer with no pixel delta as a stalled click.
- **Changes made:**
  - Added `focused_text_input: bool` to `UiElement`, queried `UIA_HasKeyboardFocusPropertyId` + `!CurrentIsPassword()` + writable `ValuePattern` (`!CurrentIsReadOnly()`).
  - Sorted `(!el.focused_text_input, priority)` before capping so focused composers survive crowded trees; cleared `focused_text_input = false` on cached taskbar items.
  - Added `still_focused()` pre-typing check via `GetFocusedElement()` and forwarded the focused element into `execute_blocking` (previously `TypeText` received **zero** elements!).
  - Added `gained_text_focus()` in `LoopDetector` and prompt instructions telling the model to call `type_text` directly without re-clicking.
- **Gaps left by `187a257`:**
  - `focused_text_input` only recognized `edit | combo_box` with writable `ValuePattern` — opaque `contenteditable`/`Document`/`Group`/`Custom`/`Pane` composers remained invisible.
  - `still_focused()` dropped the live UIA interface before typing, providing **no post-typing readback** before pressing `Enter`.
  - No protection against typing into a password/read-only/button fallback control when `focused_text_input` was absent.
  - `gained_text_focus()` only checked `any` → `!any`, missing focus moves from one input field to another.

### Review of OpenFall Commit [`732d5d7`](https://github.com/outhmanlahdili/OpenFall/commit/732d5d72d359e500727d14c35de77bff41411e7f)
*"Verify Windows text targets and draft outcomes before submission"* (10 files, +462/-60):
- **Root causes it fixed:**
  - Combined `type_text(..., press_enter=true)` could type into a dropped/wrong field and blindly press Enter, either submitting nothing, submitting a pre-existing draft, or submitting into a newly focused field (like `mode="switch"` in [`draft-composer.html`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/tests/fixtures/draft-composer.html)).
  - Fallback typing on unrecognized editors had zero positive-hazard checks.
  - Focused `ValuePattern` values were previously `.trim()`'d, breaking exact draft matching.
  - Typed draft text leaked into loop-detection hints and trace history.
- **Changes made:**
  - Replaced `still_focused()` with `FocusBinding` ([`uia/win32.rs:210-252`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/win32.rs#L210-L252)), holding the live `IUIAutomationElement` on the synchronous dispatch thread and calling `CompareElements(&self.node, &node)` after typing.
  - Enforced `same_field_holds_draft()` ([`uia/mod.rs:174-182`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/mod.rs#L174-L182)): exact, untruncated (`< MAX_OBSERVED_VALUE_CHARS=200`), non-empty, changed new draft on the same live focused control before sending `Enter`.
  - Refused `press_enter=true` *before typing* when no verified writable target is observed ([`lib.rs:366-368`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L366-L368)).
  - Added `fallback_focus_is_unsafe()` / `reject_unsafe_fallback()` ([`uia/mod.rs:166-171`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/mod.rs#L166-L171), [`uia/win32.rs:220-235`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/win32.rs#L220-L235)) so unknown rich editors can still receive draft-only text unless positively identified as password, disabled, read-only, or non-editor controls.
  - Added `draft_value_unchanged()` ([`orchestrator.rs:62-78, 690-715`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/orchestrator.rs#L62-L78)) with one local resample, then pauses with `AskUser` instead of replaying keystrokes.
  - Upgraded `gained_text_focus()` to detect switching between two text fields ([`orchestrator.rs:49-57`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/orchestrator.rs#L49-L57)).
  - Added `tests/fixtures/draft-composer.html` and `tests/windows/uia-fixture.ps1`.
- **Remaining gaps after `732d5d7` (why Problem A still occurs on Electron/Antigravity/VS Code):**
  1. **`ValuePattern`-only blind spot:** Any composer exposing `TextPattern` (not `ValuePattern`) gets `focused_text_input = false`, so `press_enter=true` is unconditionally refused and `draft_value_unchanged` cannot verify drafts.
  2. **Role whitelist blind spot:** `Document`, `Group`, `Custom`, and `Pane` are excluded from `interactive_role()` and `read_control()`, so even if a Chromium composer *does* implement `TextPattern`/`ValuePattern`, OpenFall cannot bind it.
  3. **No `RuntimeId`:** Cross-step identity between `observe()` and `execute()` still depends on name/bounds heuristics (`is_compatible_target`), failing on unnamed composers.
  4. **No `CUIAutomation8` timeouts:** A busy renderer can block `GetFocusedElement()` / `CurrentValue()` for ~20s instead of failing cleanly at `2s`.
  5. **Burst `SendInput` risk:** Sending 64 `INPUT` events at once drops/repeats chars in apps like Win11 Notepad (`keys.rs:173-186`), and does not check user input/foreground between chunks.
  6. **No `SetFocus()` recovery:** When clicking a wrapper card fails to land keyboard focus on its inner editor, OpenFall has no safe `SetFocus()` fallback on a bound, non-password editable node.
  7. **`200`-char ceiling:** Chat drafts `>= 200` chars cannot pass `same_field_holds_draft()`, blocking verified submission even when full `TextPattern` readback is available.
  8. **Non-`edit` `reject_unsafe_fallback`:** `fallback_focus_is_unsafe()` checks `CurrentIsPassword()` on the focused node only, not its same-process ancestors (unlike Freefall's `is_password_or_under`), and fails *open* (`return false`) if `GetFocusedElement()` fails.

---

## 5. Generalized Fix Specification for Problem A

```mermaid
flowchart TD
  REQ["TypeText(text, press_enter) requested"] --> FG["ForegroundChanged guard: HWND + PID + start_time match view"]
  FG -->|mismatch| ABORT["Abort: foreground_changed (nothing typed)"]
  FG -->|match| FOC["Query GetFocusedElement() via CUIAutomation8 (2s timeout)"]

  FOC --> ED["Editable detector: Edit, ComboBox, Document, Group, Custom, Pane with ValuePattern(!RO) or TextPattern(!RO) or writable role"]
  ED -->|password or ancestor password| BLOCK["Block: protected_field (nothing typed)"]
  ED -->|disabled, read-only, button/link/tab| BLOCK2["Block: unsafe_control (nothing typed)"]
  ED -->|unfocused wrapper + bound target RuntimeId| SF["Optional SetFocus() fallback on bound editable target, then re-read GetFocusedElement()"]
  SF --> ED
  ED -->|verified editable| BIND["Bind FocusBinding (live element + RuntimeId + before snapshot + selection)"]
  ED -->|opaque unknown editor| FB["press_enter=false: draft-only; press_enter=true: refuse before typing"]

  BIND --> PACE["Paced/chunked Unicode SendInput (surrogate+grapheme safe, 15ms gap for RichEdit/long text, mid-run ForegroundChanged check)"]
  FB --> PACE

  PACE --> READ["Bounded readback poll (TextPattern preferred, then ValuePattern; up to 800-1000ms + 1 settle)"]
  READ --> OUT{Outcome}
  OUT -->|exact match + same RuntimeId| SUB["If press_enter: press Enter once; else Verified"]
  OUT -->|changed, partial/formatted| UNV["Unverified: keep draft, do NOT retry or press Enter"]
  OUT -->|unchanged after settle| CON["Contradicted: Pause + AskUser, NEVER replay"]
  OUT -->|unreadable/opaque| UNV
```

### Concrete Engineering Requirements
1. **Use `CUIAutomation8` + `IUIAutomation2` timeouts (`2000ms`)** in `uia/win32.rs` (`SetConnectionTimeout`, `SetTransactionTimeout`), matching Freefall [`win/input.rs:546-556`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/win/input.rs#L546-L556).
2. **Add `runtime_id: Option<Vec<i32>>` (`GetRuntimeId`)** to `UiElement` / `FocusBinding` for deterministic cross-step matching when `observe()` hands a focused or clicked control to `execute()` and `loop_detector`. Fall back to `CompareElements` inside the same dispatch and `role + name + bounds` only when a provider omits `RuntimeId`.
3. **Generalize editable detection beyond `edit | combo_box`:** Inspect `GetFocusedElement()` directly during `capture_foreground_elements()` (don't rely only on `FindAllBuildCache` over `INTERACTIVE_TYPES`). Recognize `Document`, `Group`, `Custom`, and `Pane` as editable text targets **when** they expose `HasKeyboardFocus == true`, pass fail-closed password checks (including up to `40` same-process raw-view ancestors, mirroring `is_password_or_under`), and expose either:
   - Writable `ValuePattern` (`CurrentIsReadOnly() == false`), **or**
   - `TextPattern` with `IsReadOnly == false` attribute (or `TextPattern2` / non-button container with `ValuePattern` absent — marked as `text_pattern` / `unknown_editable` rather than blindly dropped).
4. **Add `IUIAutomationTextPattern` readback (up to `65_536` UTF-16 units)** alongside `ValuePattern`:
   - Read `DocumentRange().GetText(cap)` and `GetSelection()` single-range text before and after typing.
   - Normalize only `\r\n`/`\r` (and optional trailing RichEdit `\r`), and support both fresh-draft equality and `replaced_selection()` verification (modeled on Freefall [`background.rs:239-260`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/background.rs#L239-L260)).
   - Raise OpenFall's `MAX_OBSERVED_VALUE_CHARS` for verification readback (keep prompt summary truncated at `80` chars so token usage stays tiny).
5. **Safe `SetFocus()` fallback (bounded, foreground-only):** If the model clicked a composer wrapper whose child/self is a verified non-password editable node, allow one `node.SetFocus()` call followed by a fresh `GetFocusedElement()` check (`RuntimeId`/`CompareElements`). Never call `SetFocus()` on password fields or when the user paused/took over.
6. **Hardened `ForegroundChanged` guard:** Snapshot `(hwnd, pid, start_time)` at `observe()` time (matching Freefall's `TargetBinding`), verify before typing, **between paced chunks**, and before pressing `Enter`. Also check `GetAsyncKeyState` for user-held modifiers (`Ctrl`/`Alt`/`Shift`/`Win`) before typing so plain text never fires unintended shortcuts.
7. **Chunked / paced Unicode `SendInput`:**
   - Keep UTF-16 surrogate pairs **and** grapheme clusters (ZWJ emoji, flags, combining marks) atomic within a single `SendInput` call (port Freefall's `typing_clusters()` idea from [`act/windows.py:210-222`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/act/windows.py#L210-L222)).
   - Replace blind 64-event bursts with paced dispatch (`TYPE_GAP_MS = 15ms` per cluster for Win11 Notepad / RichEdit / long drafts, or small verified chunks with inter-chunk `ForegroundChanged` + abort checks).
   - Never type `\n` inside `press_enter=false` drafts blindly into single-line chat inputs without warning/guarding, since `VK_RETURN` submits many web composers.
8. **Three-state post-typing classification (never double-submit):**
   - `Verified`: Same `RuntimeId` / `CompareElements`, foreground intact, exact new draft matches (or selection replaced). Safe to press `Enter` once if requested.
   - `Unverified`: Readback unavailable, truncated, opaque, or text changed via auto-formatting/autocorrect. Keep draft, **do not** replay, **do not** press `Enter`.
   - `Contradicted`: Readback succeeded twice across bounded settle (`800–1000ms` total) and field still equals `before` on the exact same control. Pause with `AskUser`, **never** replay keystrokes.
   - Also record `submitted_texts` against `(hwnd, runtime_id, normalized_text)` in `LoopDetector` rather than title alone so duplicate-submission protection works even when tab titles stay identical.

---

## 6. Key Failure Modes Eliminated by This Design

| Failure Mode | Baseline / Post-`732d5d7` Behavior | After Generalized Fix |
|---|---|---|
| Clicking Electron/Antigravity `<div role="textbox">` then failing to verify draft | `focused_text_input` is `false`; `press_enter=true` refused | `GetFocusedElement()` + `Document/Group/Custom/Pane` + `TextPattern` binds and verifies the draft |
| Win11 Notepad / busy UI thread dropping burst `SendInput` chars | `UNICODE_BATCH_EVENTS=64` burst loses/repeats chars silently | Paced cluster-atomic `SendInput` (`15ms` gap) + bounded `TextPattern` readback detects drops |
| Clicking wrapper label leaves focus outside inner editor | Blind fallback or wasted retry click | One safe `SetFocus()` fallback + re-read of `GetFocusedElement()` |
| Two identical unnamed text boxes in split pane | `is_compatible_target` can't tell them apart | `RuntimeId` (`GetRuntimeId`) distinguishes each control across steps |
| User holds `Ctrl` or switches window mid-typing | Plain text becomes `Ctrl+<char>` or lands in wrong app | Pre-type modifier guard + inter-chunk `ForegroundChanged` (`hwnd` + `pid` + `start_time`) aborts cleanly |
| Composer `>= 200` chars blocks verified submit | `same_field_holds_draft` fails on truncation | `TextPattern`/`ValuePattern` verify up to `65_536` UTF-16 units while prompt summary stays `<= 80` chars |
