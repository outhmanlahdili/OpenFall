# Comparison and integration matrix

| Capability | Freefall implementation | OpenFall implementation | Evidence | Weakness / boundary | Decision | Priority | Effort |
|---|---|---|---|---|---|---|---|
| Agent turn | Serialized streamed lines | Structured single action | `brain/loop.py`; `agent/orchestrator.rs` | Stream dedupe is a different protocol problem | Keep single-action contract | High | Low |
| Visual changes | Change gate + frame ring | Parallel capture/UIA + sampled pixels | `capture/gate.py:70`; `lib.rs::observe_once` | Repaint can mask failed input | Use accessible draft result first | High | Low |
| Focus ownership | Platform focus/window binding | HWND, UIA and native input | `act/focus.py:388`; `uia/win32.rs::FocusBinding` | Role/name alone may recur | Compare actual live object before submitting | Critical | Medium |
| Text outcome | Configurable bounded per-step readback | Fresh local observation and action trace | `brain/readback.py:536`; `draft_value_unchanged` | Unsupported controls may expose no value | Distinguish unknown from unchanged and preserve draft | Critical | Medium |
| Submit guard | Proof/recheck can veto repeated appends | After text, exact new value + same focused object | `brain/done_recheck.py:76`; `same_field_holds_draft` | Autoformat/long drafts may not verify | No blind Enter or replay | High | Medium |
| Recovery | Acted/skipped/refused history | Bounded stale/parse retry + loop detector | `brain/recover.py:75`; `LoopDetector` | Current duplicate guard may be overly broad | Keep no-resubmit rule | High | Low |
| Providers | Streaming adapter and optional decider | Gemini Live/native and compatible providers | `providers/base.py:221`; `VisionProvider` | Secondary decider adds latency/cost | No extra provider by default | Medium | Low |
| Thin history | Stream cache/recovery metadata | Full UI trace, bounded prompt | `providers/base.py:48`; `provider_history` | Previous clone was unbounded | Bound local allocation | Medium | Low |
| Private typing | Content-length based log filtering | Structured action trace | `clients/core/src/typed.rs:15`; `trace_action_detail` | Omitting previews from trace is not full redaction | Keep explicit approval separate | High | Low |
| Read-only completion | Positive and contradictory proof | Deterministic page/app predicates | `brain/done_proof.py`; `site_search::browser_title_brand` | Page titles can mimic application names | Reject wrong app-suffix shortcuts | High | Low |
| Safety/stops | Platform gates and dry-run support | Risk confirmation plus hooks and privacy gate | `clients/core/src/runner.rs:45`; `safety/mod.rs` | End-to-end platform validation is separate | Preserve controls; no unsafe fallback | Critical | Medium |
| Measurement | Real-planner and simulator results reported separately | Native fixtures + Rust/JS tests | `scripts/bench_speed.py:645`; `tests/agent_integration.rs` | CI pass is not live task success | Keep matrix and counts distinct | High | Low |

Freefall paths beginning `brain/`, `act/`, `capture/`, `providers/` are under [`src/freefall/`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall). OpenFall Rust paths are under `src-tauri/src/` unless noted. Priorities are engineering judgments, not severity ratings from upstream.
