# OpenFall baseline audit

Baseline revision: `187a2572e978bba242a273f0b60374a0beac8d7d`, clean `main`. The repository's existing graph was queried before broad source exploration. It identified Orchestrator, UIA, native input and privacy/test communities. Source, not the graph, determined whether a guard ran.

| Finding | Baseline evidence | Disposition |
|---|---|---|
| Focus evidence discarded | `agent/orchestrator.rs::execute_blocking` copied elements only for `ClickElement`; `lib.rs::execute(TypeText)` guarded with `if let Some(field)`. | Pass relevant control and bind the live focused object. |
| False completion on unchanged draft | Mock provider chose `TypeText → Done` while the readable editor stayed empty. Original commit accepted it. | Re-observe locally, pause on repeat contradiction. |
| Duplicate submission risk after focus transfer | Combined Enter checked foreground and abort, not whether the same control still held the intended draft. | Verify UIA object identity, exact new value and live foreground before Enter. |
| Overly broad completion | Browser words in a document title could satisfy browser-open checks. | Match a browser application suffix; regression covers Notepad and a different browser. |
| Trace copied private draft | `AgentAction::detail` produced typed previews; trace fed later model history. | Redact typed text specifically from shared trace, status, and repeat hints, while preserving informed confirmation. |
| Entire history cloned | `history()` cloned every record each step, then prompt formatter used only the tail. | Slice at the existing provider bound before cloning. |
| False negatives remain | Window-title/text duplicate guard can reject legitimate equal text in separate fields. | Keep safe fallback rather than weaken submission protection without a durable identity per attempted field. |

The original native risk checks, credential storage, toolbar movement handling and cancellation remain in place. No claim was made that every UIA field is readable or that actions against arbitrary applications are universally verified.
