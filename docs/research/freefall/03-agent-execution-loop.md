# Execution, completion and recovery

Freefall streams plan lines into a serialized dispatcher. [src/freefall/brain/stream_guard.py:32–124](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/stream_guard.py#L32-L124) handles offset-aware duplicate/reordered deltas; a plain string alone does not guarantee exactly-once delivery. [src/freefall/brain/recover.py:75–133](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/recover.py#L75-L133) distinguishes commands that ran from refused/skipped lines. [src/freefall/brain/done_recheck.py:76–100](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/done_recheck.py#L76-L100) detects suspicious repeated appends. Per-step readback is configurable; it must not be described as universally enabled.

OpenFall normally chooses one structured action per model decision. `AgentOrchestrator::run_task_inner` observes, queries either a narrow deterministic route or the configured provider, checks risk, executes one action and reobserves. `execute_blocking` must move the relevant observation alongside its action; a blind clone optimization had severed that handoff. Aborts and pause/refresh are checked around inference and dispatch. A claimed `Done` remains a model decision for tasks lacking deterministic evidence.

```mermaid
stateDiagram-v2
  [*] --> Observe
  Observe --> Decide
  Decide --> Confirm: high risk
  Confirm --> Dispatch: allowed
  Decide --> Dispatch: permitted
  Dispatch --> ObserveResult
  ObserveResult --> Decide: fresh view
  ObserveResult --> Recheck: unchanged known draft
  Recheck --> Paused: still unverified
  Recheck --> Decide: result changed
  Decide --> Done: supported completion
  Confirm --> Stopped: denied or stopped
```

**Design rule:** don't replay text just because the planner is unsure. A retry after a partial OS action can duplicate content. A local re-read is safe; an injected key is not the same operation.
