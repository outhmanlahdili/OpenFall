# Focus, text and accidental submission

Freefall [src/freefall/act/focus.py:388–430](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/act/focus.py#L388-L430) distinguishes the foreground application/window from the intended recipient. [src/freefall/brain/readback.py:455–554](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/readback.py#L455-L554) performs bounded checks and treats unavailable readback separately from verified success. A client with no readable accessibility field cannot magically supply the value.

OpenFall's Windows path already uses standard OS input and excludes sensitive windows. The baseline [src-tauri/src/agent/orchestrator.rs](https://github.com/outhmanlahdili/OpenFall/blob/187a2572e978bba242a273f0b60374a0beac8d7d/src-tauri/src/agent/orchestrator.rs#L780-L804) forwarded elements for clicks but none for `TypeText`. Consequently the executor's optional focus guard ordinarily had nothing to inspect. The fix forwards the focused element, binds the live UIA object, and checks foreground/abort state. After a combined type-and-Enter request, Windows must still expose the same focused object and the exact readable new draft before OpenFall presses Enter. If the planner asks for automatic submission without an observed writable target, OpenFall stops before typing. Draft-only fallback also refuses a positively identified password, disabled, read-only, or non-editor control; an opaque text/document role alone is not treated as proof that typing is unsafe. No clipboard injection, app-specific coordinates, background typing or security bypass.

```mermaid
flowchart TD
  T[Type requested] --> O[Observed focused editor?]
  O -->|yes| B[Bind and compare live target]
  O -->|unknown draft| U[Check known native hazards before draft]
  O -->|unknown submit| Stop[No text or Enter]
  B --> A[Dispatch text once]
  A --> Q{Enter requested?}
  Q -->|yes| E{Same object, exact new draft, current foreground?}
  E -->|yes| K[Enter]
  E -->|no or unknown| N[Keep draft; never retry or submit blindly]
  Q -->|no| R[Check available result]
```

**Conservative boundary:** long or partially observed fields, auto-formatting and text appended to an unrelated existing draft may prevent automatic Enter. A cancellation does not mean that typing failed. Check the draft before trying again.
