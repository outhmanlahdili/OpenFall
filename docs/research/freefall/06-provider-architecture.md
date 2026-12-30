# Provider architecture and quota

Freefall [src/freefall/providers/base.py:48–102](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/base.py#L48-L102) separates cache identity, streamed deltas and provider errors; [src/freefall/providers/openai_compatible.py:70–145](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/openai_compatible.py#L70-L145) builds compatible request payloads and streams output. Its optional decision providers do not establish a speed or cost win for OpenFall. A split introduces an additional request, failure mode and privacy boundary.

OpenFall [src-tauri/src/providers/mod.rs](https://github.com/outhmanlahdili/OpenFall/blob/187a2572e978bba242a273f0b60374a0beac8d7d/src-tauri/src/providers/mod.rs#L49-L106) already has one request contract and adaptable Gemini/compatible providers. Gemini Live maintains a session, native/compatible paths use their usual APIs, and `end_task` gives stateful providers a cleanup hook. Keep BYOK and existing Credential Manager integration. No credentials, model subscription or remote inference was needed for the changes here.

```mermaid
flowchart LR
  O[Orchestrator] --> H[Recent trace + current observation]
  H --> P{Configured provider}
  P --> L[Gemini Live]
  P --> G[Gemini native]
  P --> C[OpenAI-compatible]
  L --> A[One typed AgentAction]
  G --> A
  C --> A
  A --> O
```

The engine copies only the last 15 history records for a model decision rather than cloning the full trace and trimming later; the unchanged full trace remains available to the UI. This reduces local copying, not necessarily billed tokens: the previous prompt builder already emitted a 15-step tail.
