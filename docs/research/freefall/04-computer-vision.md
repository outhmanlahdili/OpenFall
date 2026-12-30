# Observation and screen grounding

Freefall [src/freefall/capture/gate.py:12–98](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/capture/gate.py#L12-L98) sizes frames, computes image changes and gates new frames; its frame ring provides sequence-aware wakeups ([src/freefall/capture/ring.py:18–82](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/capture/ring.py#L18-L82)). Pixel change is evidence of a visual event, not proof that a specific field changed. Its Windows client stores UIA properties such as runtime handles, process ID, focus, patterns and geometry and bounds traversal work ([clients/windows/src/uia.rs:136–198](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/uia.rs#L136-L198)).

OpenFall's [src-tauri/src/lib.rs](https://github.com/outhmanlahdili/OpenFall/blob/187a2572e978bba242a273f0b60374a0beac8d7d/src-tauri/src/lib.rs#L140-L232) gathers capture and UI Automation concurrently, rejects a moving foreground or resolution, checks the privacy gate, then encodes the annotated frame. Coordinates and element badges are observation-specific. For draft verification prefer a matching readable editable field to raw screenshot differences. A repaint or blinking caret must not certify a submission.

```mermaid
flowchart LR
  F[Snapshot foreground and geometry] --> C[Capture]
  F --> A[UI automation]
  C --> P[Privacy and foreground consistency checks]
  A --> P
  P --> J[JPEG and numbered elements]
  J --> M[One model request]
  A --> H[Evidence for focus and value checks]
```

No OCR, second visual model, new crop policy or universal multi-monitor claim was introduced. Unavailable UIA data is unknown, not an empty successful read.
