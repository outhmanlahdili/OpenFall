# Verification ledger

All counts below are measured unless marked not run. Fixtures contain synthetic text; no external message, clipboard input or paid inference was used. Do not read these results as a 20/20 live desktop score.

## Before/after on the same fixture

The clean control was cloned at `187a2572e978bba242a273f0b60374a0beac8d7d`. The instrumented fixture used the same mock environment/inputs and mock action sequence in both revisions; no baseline production code was changed.

| Scripted condition | Baseline observed | Updated observed |
|---|---|---|
| Known editor stays empty after one typing attempt; planner would next say Done | **Done**, 2 provider decisions, 1 input attempt | **Paused**, 1 provider decision, 1 input attempt, no Enter |
| Known editor starts as `old`; next local read is stale; following read shows `old Bonjour` | Done, 2 provider decisions, 1 input attempt (without waiting for that proof) | Done, 2 provider decisions, 1 input attempt; delayed value observed |
| 50 trace records | Full trace cloned for each request; formatter capped at 15 | 15 records cloned for provider, 50 retained for UI; asserted by regression |

**Operational interpretation:** first case avoids one mock decision and a false success. It does not establish price, latency or reliability against a live provider. The before test reproduced a pre-existing failure; a green test that merely counts actions would have missed it.

## Engineering and native checks

| Layer | Result |
|---|---|
| Baseline | `pnpm build` pass; 2 JS state tests; 146 Rust unit + 13 integration; strict Clippy pass. |
| Updated | Frontend production build pass; 2 JS tests; 154 Rust unit + 13 integration pass; Clippy with warnings denied pass. These are test counts, not independent real-user tasks. |
| Native Windows accessibility | `powershell.exe -NoProfile -File tests/windows/uia-fixture.ps1` passed: hidden process-owned WinForms controls, distinct UIA identity, exact Arabic/French/whitespace ValuePattern read/write, second editor untouched, a known read-only field and a known password field identified without reading the protected value. No global keyboard input; tests the OS primitive, not the entire OpenFall workflow. |
| Browser renderer | Headless Chrome with a fresh local profile loaded `tests/fixtures/draft-composer.html?selftest=1`; DOM reported `data-test="passed"`. The fixture independently exercised ignoring input, preserving Unicode, moving focus, and preventing actual submission. Synthetic DOM events, not a remote planner or SendInput. |
| App startup | The user's pre-existing `pnpm tauri dev` session automatically rebuilt the changed checkout; its native process had a responding window and a binary modified after the latest source change; configured `http://localhost:1421/` served the OpenFall frontend with HTTP 200. Neither the user's server nor GUI was terminated or driven. A separate private-desktop startup attempt served the frontend but timed out waiting for a contended native build; **that attempt did not verify a native launch**. |

## Independent Freefall comparator smoke

At upstream `fa158a33c32015ba89e0bc81e23e38678ca09824`, the standard-library-only [done_recheck.retyped](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/done_recheck.py) was exercised in isolated offline Python, **not** on the Windows workstation. All three assertions passed:

| Synthetic action log | Result |
|---|---|
| Two successful turns, each Ctrl+End then type the same draft | Contradiction returned |
| Same setup, but second turn selects all before retyping | No contradiction |
| First append only | No contradiction |

This demonstrates the distinction between an append and a replacement. It does not measure the Freefall app, live desktop execution, model performance or speed. OpenFall's regression above addresses a different failure: an unchanged observed field after one dispatch.

## Requested scenario coverage

| # | Journey | Best verified evidence in this pass | Live end-to-end result |
|---:|---|---|---|
| 1 | Open Notepad and type once | `workflow_notepad_types_sentence_exactly_once_and_explorer_navigates`, mocked native environment | Not run |
| 2 | English, French and Arabic text | Exact Unicode and surrounding whitespace in real Win32 UIA and browser fixture | Not a keyboard-to-planner test |
| 3 | Navigate to Bluetooth | `workflow_open_advanced_display_and_bluetooth_read_only` | Mock only |
| 4 | Read display refresh rate | Same read-only settings fixture | Mock only |
| 5 | Browser site search | `direct_search_opens_one_url_and_stops_even_if_a_folder_has_focus`; encoded query and document checks | Mock only |
| 6 | Dynamic website | Controlled page changes focus after input; no navigation suite claimed | Broader site behavior not run |
| 7 | Focus contenteditable | Disposable Chrome DOM fixture | Real renderer, synthetic events |
| 8 | Draft in isolated Electron app | Windows/UIA + mock-orchestrator + editable HTML in Chrome are separate layers | Electron app not run |
| 9 | Antigravity-like input | Ignored-input and focus-switch modes; bounded-draft mock | Antigravity not run |
| 10 | Target moves | `compatible_target_handles_wrappers_hover_drift_and_rejects_mismatch` | Mock/pure only |
| 11 | Lose focus | Same-title named-field switch and revalidation checks; separate native control identity test | Full native foreground race not reproduced |
| 12 | Loading/settling | Stale first read then updated value; web-launch waiting test | Mock only |
| 13 | Already-completed tasks | Read-only completion predicates, including wrong-browser/document negative cases | Mock only |
| 14 | Prevent duplicates | Duplicate submission guard; 1 dispatch in unchanged-draft regression | Mock only |
| 15 | Emergency double Escape | `double_esc_emergency_abort_stops_mid_task` and watchdog tests | No live emergency keystroke injected |
| 16 | Mouse takeover | Watchdog lifecycle/threshold tests | No real user mouse moved |
| 17 | Invalid model response | Malformed JSON and bounded recovery integration tests | Mock only |
| 18 | Rate limit | Retry delay/cooldown unit tests | No live 429 induced |
| 19 | Disconnect | No new disconnected-network desktop scenario | Not verified; do not disable the user's network |
| 20 | Multistep workflow | `end_to_end_multi_step_task_with_json_recovery` | Mock only |

For an actual live provider comparison use a disposable Windows account or VM, a test key with a spend cap, and unsent drafts only. Record exact model/build and screen scaling. Verify the resulting app state directly, not the agent's own completion sentence.
