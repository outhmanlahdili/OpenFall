# Rebuild strategy and decisions

A wholesale rewrite is not justified by the measured defect. The native backend already has scene capture, UIA, input, settings, provider adapters and a React frontend. Replacing all of them to fix a broken handoff would introduce risk without an evidentiary baseline.

1. **Preserve baseline.** Baseline is a clean, recoverable Git commit; the red/green regression was replayed in a separate checkout. Preserve the user's development server and settings.
2. **Repair the action contract.** Move relevant observations across the worker boundary; bind and revalidate focused UIA identity on Windows. Expose unknown/unchanged outcomes conservatively. Independent native API and mock-orchestrator tests separate dispatch from model behavior.
3. **Improve context with less data.** Make attempt labels truthful, omit raw drafts from status/trace, retain the 15-step provider tail, and preserve the full UI trace. Keep one model call per new unknown decision.
4. **Decision and recovery boundaries.** Avoid wrong-browser false completion. Do not automatically retry after partial OS input. Do not delay every action just because some controls update slowly.
5. **Release gate.** Require build, JS, Rust and strict Clippy; separately verify desktop startup, then test user journeys only on disposable accounts/desktops with user-controlled providers.
6. **Deferred until justified.** Stable per-field attempt keys across unrelated forms, robust support for opaque contenteditable controls, broader evidence types and cross-monitor/real-provider benchmarking. No second planner, new credential flow, opaque background input, or global solver.

```mermaid
flowchart LR
  Attempt --> Evidence
  Evidence -->|confirmed| Continue
  Evidence -->|specific contradiction| LocalRecheck
  LocalRecheck -->|still contradicted| Pause
  LocalRecheck -->|changed| Decide
  Evidence -->|unreadable for submit| KeepDraft
  KeepDraft --> HumanReview
```

Frontend visual identity, Ctrl+Space, provider selection, UI overlays and BYOK workflow remain in place. A test-only environment must not send real messages to validate a send scenario.
