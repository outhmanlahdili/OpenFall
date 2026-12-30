# Implementation report

**Scope delivered:** focused changes to the Windows execution engine and an evidence-based comparison, not a wholesale port of Freefall. The original React/TypeScript/Tauri architecture, floating pill, voice workflow and BYOK settings remain in place.

| Area | Implemented change | Evidence |
|---|---|---|
| Action transport | `execute_blocking` forwards the clicked element or previously observed focused text element across the blocking-worker boundary. | Draft regression records that the dispatcher received the focused element. |
| Windows input | `uia::FocusBinding` retains real UIA object identity across the typing operation. A combined Enter requires the same focused control, exact newly readable value, original foreground/geometry and no abort. | Fixture checks exact value, stale/changed focus, another control, whitespace, duplicate/new value and unreadable cases. |
| Observation | An actual empty readable value is distinct from an unreadable value for a known focused editor. UIA readback preserves relevant whitespace. | Windows hidden-field fixture plus pure Rust checks. |
| Draft outcome | Two consistent local reads of the previously focused field failing to show an attempted draft produce a pause; never resend. A later update can still complete. | Pinned baseline red/green replay in [the evidence ledger](13-testing-and-benchmarks.md). |
| Focus progress | Recognize known transitions between different named writable fields, not element-ID or scroll churn alone. | `focused_field_switch_is_progress_but_geometry_or_id_churn_is_not`. |
| Browser completion | Browser app suffix and requested brand now matter; a document named Chrome, or Chrome as a tab title in Firefox, cannot short-circuit the job as open Chrome. | `browser_name_in_document_or_other_browser_tab_is_not_completion`. |
| Privacy + provider context | Mask typed payloads in trace and repeat hints, preserve approval detail, bound history copies, align Gemini Live's safety context. | New tests on trace, repeated typing, 50-record history. |
| Known-target safety | Draft-only fallback refuses positively identified protected/read-only/disabled or non-editor targets. No verified editor for a combined submit means no typing and no Enter. An unknown rich editing surface remains available for a draft-only attempt. | Classification regression and native UIA fixture; opaque Electron behavior still needs a live run. |
| Evaluation assets | Standalone network-disabled chat fixture and direct native Windows UI Automation smoke. | Both exercised independently on Windows. |

**Implementation commit:** [732d5d7](https://github.com/outhmanlahdili/OpenFall/commit/732d5d72d359e500727d14c35de77bff41411e7f). [Worker handoff](https://github.com/outhmanlahdili/OpenFall/blob/732d5d72d359e500727d14c35de77bff41411e7f/src-tauri/src/agent/orchestrator.rs#L891) · [Draft evidence](https://github.com/outhmanlahdili/OpenFall/blob/732d5d72d359e500727d14c35de77bff41411e7f/src-tauri/src/agent/orchestrator.rs#L62) · [Windows dispatch](https://github.com/outhmanlahdili/OpenFall/blob/732d5d72d359e500727d14c35de77bff41411e7f/src-tauri/src/lib.rs#L363) · [Focus identity](https://github.com/outhmanlahdili/OpenFall/blob/732d5d72d359e500727d14c35de77bff41411e7f/src-tauri/src/uia/win32.rs#L210) · [Exact draft proof](https://github.com/outhmanlahdili/OpenFall/blob/732d5d72d359e500727d14c35de77bff41411e7f/src-tauri/src/uia/mod.rs#L174) · [Privacy and trace](https://github.com/outhmanlahdili/OpenFall/blob/732d5d72d359e500727d14c35de77bff41411e7f/src-tauri/src/agent/orchestrator.rs#L1148) · [Provider context](https://github.com/outhmanlahdili/OpenFall/blob/732d5d72d359e500727d14c35de77bff41411e7f/src-tauri/src/agent/orchestrator.rs#L173) · [Browser completion](https://github.com/outhmanlahdili/OpenFall/blob/732d5d72d359e500727d14c35de77bff41411e7f/src-tauri/src/agent/site_search.rs#L12).

The local no-model code graph was refreshed after the changes (1,561 nodes, 3,182 edges, 88 communities). Graph size is not a product performance metric.

## Run

From the repository root:

```powershell
pnpm build
node --test tests/agentStore.test.mjs
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
powershell.exe -NoProfile -File tests/windows/uia-fixture.ps1
pnpm tauri dev
```

Do not start a second dev server if one already owns port 1421. For manual testing, open `tests/fixtures/draft-composer.html` in a disposable browser profile. Select **Ignore typing** or **Move focus after typing** and use only an unsent synthetic draft. Never test messaging against a real recipient.

## Remaining limits

- There is no general, app-independent proof of completion. Unsupported contenteditable and canvas apps may not expose a useful value, and OS input cannot atomically lock global focus. Unknown submit outcomes stop rather than silently resend.
- The duplicate guard still covers the window/title rather than a persistent field identity across turns. This favors preventing duplicate submissions but can block legitimate repeat text in different fields.
- No live Antigravity/paid-provider benchmark, cross-monitor physical input stress test, full 20-task real-desktop pass, latency p95, or CPU/memory comparison. See the [scenario matrix](13-testing-and-benchmarks.md).
- More language-specific heuristics and a second planner were intentionally not added without controlled evidence. Test the current build on a disposable desktop before making broader claims.
- Inspect the delivery commit with `git log -1 --oneline`; source baseline and reference SHA are in [the executive summary](00-executive-summary.md).
