# Architectures and integration boundary

```mermaid
flowchart LR
  UI[Freefall app or client] --> S[Session and plan transport]
  S --> B[Python brain loop]
  B --> P[Planner adapter]
  P --> B
  B --> G[Safety and per-line dispatcher]
  G --> D[Platform executor]
  D --> V[Frames and control readback]
  V --> B
```

Distinct paths exist: the native clients include their own safety, UIA and mode checks. This diagram does not claim one preview supports every action. See [src/freefall/brain/loop.py:1–15](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/loop.py#L1-L15) and [clients/core/src/runner.rs:184–270](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/core/src/runner.rs#L184-L270).

```mermaid
flowchart LR
  Pill[OpenFall pill / voice] --> I[Tauri start_task]
  I --> O[AgentOrchestrator]
  O --> E[WindowsAgentEnv observe]
  E --> M[VisionProvider]
  M --> O
  O --> C[Risk / confirmation]
  C --> X[Execution worker]
  X --> W[Windows input]
  W --> E
```

**Integrated boundary**, not a second engine:

```mermaid
flowchart LR
  Observed[Observed editor and window] --> Dispatch[Pass only relevant control to worker]
  Dispatch --> Bind[Bind Windows UIA identity]
  Bind --> Type[Attempt text]
  Type --> Draft[Check a readable draft]
  Type --> Submit[For combined submit: verify identity and exact value]
  Draft --> Outcome[Continue or pause]
  Submit --> Outcome
```

Keep original React components, settings, voice flow and provider interface. The new behavior belongs where an action crosses the worker boundary, not in a frontend retry timer.
