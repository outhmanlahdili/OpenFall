# 04 — Computer Vision, Observation Pipeline & Screen Grounding

Source-level comparison of **Freefall** (`v0.6.0`, commit [`fa158a33`](https://github.com/walidboulanouar/freefall/tree/fa158a33c32015ba89e0bc81e23e38678ca09824)) and **OpenFall** (baseline commit [`e7777ee2`](https://github.com/outhmanlahdili/OpenFall/tree/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9)) across screen capture, privacy masking, change gating, DPI/coordinate mapping, accessibility grounding, Set-of-Mark annotation, OCR, multi-monitor support, visual verification, and token optimization.

> **Key takeaway:** OpenFall sends a *single annotated JPEG* (`1024px`–`1280px`) with Set-of-Mark boxes, edge rulers, and a cursor crosshair baked into the image, paired with up to 64 text-listed UIA controls. Freefall sends *clean* frames (`1280px` Python / `1920px` Windows client) plus a separate structured `element_table` (up to 150 rows, compact diffs on turns 2+), backed by a continuous ring buffer (`FrameRing`), three-stage `ChangeGate` with caret-blink suppression, and richer `Windows.Graphics.Capture` + `CUIAutomation` collection.

---

## 1. Observation Pipeline Comparison

```mermaid
flowchart LR
  subgraph Observe["Concurrent Snapshot (Per Observation Step)"]
    FG["Snapshot foreground HWND, title and display geometry"]
    PX["Screen capture (OpenFall: GDI BitBlt/StretchBlt; Freefall: WGC D3D11 or SCK/mss)"]
    AX["Accessibility tree + focus (UIAutomation + Taskbar cache)"]
  end

  FG --> PX
  FG --> AX

  subgraph Gate["Privacy, Consistency & Change Gating"]
    PRIV["Privacy filter (OpenFall: blocked title + zero buffers; Freefall: per-window composite + password-manager blackout)"]
    CONS["Consistency check (foreground HWND and display size unchanged)"]
    DIFF["Change gate (OpenFall: 8192B RGB-triplet hash; Freefall: byte-eq + 96x60 thumb + 4x4 cell caret filter)"]
  end

  PX --> PRIV
  AX --> PRIV
  PRIV --> CONS
  CONS --> DIFF

  subgraph Ground["Encoding, Grounding & Token Budget"]
    SOM["Annotation (OpenFall: SoM boxes, 100..900 ruler, red '+' cursor; Freefall: clean frame)"]
    TBL["Element table (OpenFall: max 64 ranked text lines; Freefall: max 150 rows + AX diff every 6 turns)"]
    JPG["JPEG encode (OpenFall: Q68/Q74 <=1024/1280px; Freefall: WIC Q0.7 <=1920px)"]
  end

  DIFF --> SOM
  DIFF --> TBL
  SOM --> JPG

  subgraph Verify["Model Input & Post-Action Verification Hooks"]
    VLM["VLM request (image + UIA context + history)"]
    HOOK["Verification hooks (OpenFall: focus/value readback; Freefall: FrameRing seq + LocalJudge settle + changed_rect)"]
  end

  JPG --> VLM
  TBL --> VLM
  AX --> HOOK
  DIFF --> HOOK
```

---

## 2. Subsystem-by-Subsystem Source Comparison

| Dimension | Freefall (Python core + Windows Rust client) | OpenFall (Tauri v2 / Rust) |
|---|---|---|
| **Windows capture API** | `Windows.Graphics.Capture` (D3D11 free-threaded 3-buffer pool, staging readback) in [`clients/windows/src/win/capture.rs:150-240`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/win/capture.rs#L150-L240); `mss` fallback in [`src/freefall/capture/backends.py:137-160`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/capture/backends.py#L137-L160) | Win32 GDI `BitBlt` / `HALFTONE` `StretchBlt` + `GetDIBits` with RAII DC/bitmap guards in [`src-tauri/src/capture/win32.rs:127-277`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/capture/win32.rs#L127-L277) |
| **Self / sensitive exclusion** | macOS `SCKBackend` excludes `PASSWORD_MANAGER_BUNDLE_IDS` ([`backends.py:51-72`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/capture/backends.py#L51-L72)); Windows blacks out `password_manager_windows` & composites target windows on black in Private mode ([`capture.rs:503-595`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/win/capture.rs#L503-L595)) | Title-keyword blocklist pauses task and zeroes RGB + hash buffers via `zero_sensitive_bytes` ([`capture/mod.rs:120-124`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/capture/mod.rs#L120-L124), [`lib.rs:177-187`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L177-L187)); pill excluded only during blit via `PillExclusion` `WDA_EXCLUDEFROMCAPTURE` ([`capture/win32.rs:109-117`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/capture/win32.rs#L109-L117)) |
| **Max edge / resolution** | Python `Capturer`: `max_edge=1280` ([`capturer.py:29`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/capture/capturer.py#L29)); Windows client: `MAX_EDGE=1920` box filter keeping portrait aspect ([`frame.rs:17-29`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/frame.rs#L17-L29)) | `1024px` width default; `1280px` width when `uia::is_settings_goal(&self.goal)` ([`lib.rs:150`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L150)) |
| **JPEG encoding** | Python Pillow `optimize=False`, `quality=70` ([`gate.py:30-35`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/capture/gate.py#L30-L35)); Windows WIC `IWICImagingFactory`, `QUALITY=0.7` ([`jpeg.rs:19-98`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/win/jpeg.rs#L19-L98)) | `image::codecs::jpeg::JpegEncoder`, `Q=68` (`<=1024px`) or `Q=74` (`>1024px`) ([`capture/mod.rs:38,131-155`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/capture/mod.rs#L38)) |
| **Capture cadence** | Continuous background thread (`fps=4.0`, `heartbeat_s=2.0`) pushing into `FrameRing(size=8)` ([`capturer.py:17-105`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/capture/capturer.py#L17-L105)) | Synchronous pull on demand inside `WindowsAgentEnv::observe_once` (`std::thread::scope` overlaps GDI + UIA) ([`lib.rs:140-228`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L140-L228)) |
| **DPI awareness** | `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2` ([`clients/windows/src/win/mod.rs:28`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/win/mod.rs#L28)) | `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2` via `Once` ([`capture/win32.rs:21-27`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/capture/win32.rs#L21-L27)) |
| **Coordinate space** | Raw sent-frame pixels `(px, py)` → global virtual desktop points with `+0.5` pixel-center mapping ([`clients/core/src/plan.rs:33-45`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/core/src/plan.rs#L33-L45), [`act/mapping.py:33-46`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/act/mapping.py#L33-L46)) | Normalized `[0..1000] × [0..1000]` → physical primary-screen pixels via `normalized_to_physical` ([`capture/mod.rs:69-75`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/capture/mod.rs#L69-L75)) |
| **Multi-monitor** | Full `EnumDisplayMonitors`, stable `\\.\DISPLAYn` IDs, negative origins, per-cycle `refresh_layout()` ([`displays_win.py:52-91`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/capture/displays_win.py#L52-L91), [`win/capture.rs:369-388`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/win/capture.rs#L369-L388)) | **Primary monitor only** (`SM_CXSCREEN`, `SM_CYSCREEN`); secondary monitors clipped out in `normalize_rect` ([`capture/win32.rs:80-87`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/capture/win32.rs#L80-L87), [`uia/mod.rs:300-328`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/mod.rs#L300-L328)) |
| **Set-of-Mark (SoM)** | **None on model image.** `draw.py` only draws user-facing guidance overlays ([`draw.py:1-35`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/draw.py#L1-L35)). Model grounds via clean image + `element_table` | Sky-blue foreground boxes, amber taskbar boxes (`t >= 930`), `100..900` edge ruler ticks, two-pass 5×7 dark-ink badges, red/white `+` crosshair ([`capture/annotate.rs:4-194`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/capture/annotate.rs#L4-L194)) |
| **Cursor rendering** | macOS SCK `shows_cursor=True` ([`backends.py:78`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/capture/backends.py#L78)); WGC cursor is OS-controlled | Explicit red/white `+` crosshair drawn at `GetCursorPos` normalized coordinates ([`annotate.rs:116-138`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/capture/annotate.rs#L116-L138), [`lib.rs:200-204`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L200-L204)) |
| **OCR support** | Capability-gated `"ax.ocr"` fallback on `ax.query` (`dispatch.py:1422`, `loop.py:11818`). **Not implemented** in `clients/windows/src/` | **None** |
| **Token optimization** | Compact AX-tree diffs on turns 2+; re-anchor every `AX_REANCHOR_TURNS=6` or at `AX_DIFF_MAX_RATIO=0.65` ([`elements.py:53-55`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/elements.py#L53-L55)); `PROMPT_VALUE_CHARS=60` | `1024px` `Q68` JPEG; caps at `MAX_ELEMENTS_IN_PROMPT=64`, names `120` chars, values `80` chars; **full UIA list every turn** (no diffs) |

---

## 3. Deep Dive: Change Gating, Caret Filtering & Screenshot Timing

### Freefall's Three-Tier `ChangeGate` + `FrameRing`
In [`src/freefall/capture/gate.py:66-139`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/capture/gate.py#L66-L139), `ChangeGate.check()` runs three progressively more expensive checks on a grayscale image:
1. **Byte-identical fast path (`gate.py:102-103`):** If size matches and `raw == self._last_bytes`, return `(keep=heartbeat, changed=False, score=0.0)` with zero allocations.
2. **Global thumbnail MAD (`gate.py:105-115`):** Downscale to `96×60` (`THUMB`) grayscale; compute `ImageStat.Stat(diff).mean[0]`. If `score >= threshold` (default `1.5`) or frame size changed, mark changed and compute `rect = moved_rect(...)`.
3. **Local `4×4` cell check with caret suppression (`gate.py:52-60, 117-126`):** Small edits (one typed character, a checkbox toggle) average away on the global thumbnail. Freefall reduces grayscale to `CELL=4` blocks (`320×200` on `1280×800`) and checks `max_diff > LOCAL_PER_THRESHOLD * threshold` (`6.0` default). If the moved bounding box fits inside `CARET_W=4 × CARET_H=48`, it is suppressed as a **text caret blink** (`changed = False`). Thin horizontal bars (progress bars) still count as changes.

Freefall pushes kept frames (changed or `heartbeat_s=2.0`) into [`FrameRing`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/capture/ring.py#L18-L223):
- Sequence numbers (`self._seq`) + `self.changes` counter avoid coarse Windows clock ties (`ring.py:24-27`).
- `shows_after(f, t, client_t)` ([`ring.py:210-223`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/capture/ring.py#L210-L223)) compares the frame's client `captured` timestamp against `client_t` (when input was posted), with `META_GRACE_S=0.05` so split JPEG + `media.frame.meta` messages never prematurely accept a pre-action frame.
- `changed_rect` feeds [`src/freefall/brain/settle.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/settle.py#L195-L270): `churn_areas()` filters out already-animating regions (videos, tickers); `_spinner()` detects small square areas (`<=1%` of frame, aspect `0.5..2.0`) changing `>=3` times in `1.0s`; `_busy_table()` checks `BUSY_ROLES` overlapping recent `changed_rect`s.

### OpenFall's `compute_sample_hash` & Limitations
In [`src-tauri/src/capture/mod.rs:294-319`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/capture/mod.rs#L294-L319), OpenFall samples complete RGB triplets up to `SAMPLE_HASH_LEN=8192` bytes (fixed a bug where stride alignment hit only the red channel on `1024×576`/`1024×640`/`1280×800`). `frame_diff_ratio()` ([`capture/mod.rs:78-88`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/capture/mod.rs#L78-L88)) compares bytes with `DEFAULT_BYTE_TOLERANCE=8` and `diff_threshold=0.0012` ([`lib.rs:166`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L166)).

**Concrete gaps in OpenFall's diffing & timing:**
- **False positives on blinking carets / clocks / animations:** No `changed_rect` and no caret-size suppression. A blinking caret, notification dot, or video can exceed `0.0012` (`~10` bytes out of `8192`) and falsely report `changed = true`, resetting stall counters.
- **False negatives on tiny controls:** Subsampling ~2,730 pixels out of 589,824 (`1024×576`) can completely miss a 1–2 character draft update or small checkbox tick between sample points.
- **No pixel-settle check:** `WindowsAgentEnv::settle()` ([`lib.rs:234-254`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L234-L254)) polls `GetForegroundWindow()` and `foreground_title()` for `80–900ms`, not pixel stability or busy indicators.

---

## 4. Accessibility (UIA) Grounding & Element Extraction

### Freefall Windows `WinAx` ([`clients/windows/src/win/ax.rs`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/win/ax.rs) + [`clients/windows/src/uia.rs`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/uia.rs))
- **Scoped single cache request:** Calls `ElementFromHandleBuildCache` on `TreeScope_Subtree` with `ControlViewCondition` and 11 core + 3 optional dialog properties: `BoundingRectangle`, `ProcessId`, `ControlType`, `Name`, `HasKeyboardFocus`, `IsEnabled`, `AutomationId`, `HelpText`, `IsPassword`, `NativeWindowHandle`, `IsOffscreen`, plus `ClassName`, `WindowIsModal`, `IsDialog` ([`uia.rs:58-97`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/uia.rs#L58-L97)).
- **Generous traversal bounds:** `MAX_NODES=3000`, `MAX_SEEN=60_000`, `MAX_DEPTH=40` ([`uia.rs:171-173`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/uia.rs#L171-L173)), keeping password fields and focused elements even when `IsOffscreen` is true so safety/focus checks never lose them ([`uia.rs:254-269`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/uia.rs#L254-L269)).
- **Strict password hygiene:** Never caches `ValuePattern.Value` during tree walk; reads it afterward *only* for `EDIT | COMBO_BOX` when `!is_password && !under_password` ([`uia.rs:116-118`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/uia.rs#L116-L118)). Stores unknown `IsPassword` as `true` (fail-closed, [`win/ax.rs:94-99`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/win/ax.rs#L94-L99)).
- **Store apps & Chromium quirks:** Reads Store apps from their `CoreWindow` (not `ApplicationFrameHost`). Documents (`UIA_DocumentControlTypeId`) are mapped to `"document"`, distinct from `"field"` (`EDIT`), so whole pages do not count as focused text inputs ([`uia.rs:34-36`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/uia.rs#L34-L36)). Offscreen elements with valid centers inside parent `view` (`shown()`) stay listed, catching Chromium hidden switch checkboxes ([`uia.rs:205-248`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/uia.rs#L205-L248)).
- **Dialog context:** Attaches enclosing dialog/modal/`#32770` title and text onto child elements for safety gating ([`uia.rs:103-105`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/uia.rs#L103-L105)).

### OpenFall UIA Collector ([`src-tauri/src/uia/win32.rs`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/win32.rs) + [`src-tauri/src/uia/mod.rs`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/mod.rs))
- **FindAllBuildCache + BFS fallback:** Builds an `OR` condition of 13 interactive control types plus `Text` with `InvokePattern`, filtered by `IsEnabled=true` and `IsOffscreen=false` ([`uia/win32.rs:259-299`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/win32.rs#L259-L299)), caching 6 properties (`ControlType`, `HasKeyboardFocus`, `Name`, `BoundingRectangle`, `IsPassword`, `ValueValue`) up to `MAX_FIND_ALL_SCAN=900` ([`uia/win32.rs:34, 426-441`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/win32.rs#L34)). Falls back to BFS (`MAX_DEPTH=16`, `MAX_VISITED_NODES=900`).
- **Missing properties & types:** Does **not** collect `AutomationId`, `HelpText`, `ClassName`, `IsDialog`, `NativeWindowHandle`, `ProcessId`, or `RuntimeId`. Excludes `Document`, `Group`, `Custom`, and `Pane` from `INTERACTIVE_TYPES` ([`uia/win32.rs:55-69`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/win32.rs#L55-L69)) — directly causing rich `contenteditable` editors to vanish from the observed table (see [05-desktop-interaction.md](./05-desktop-interaction.md)).
- **Focused element sorting & taskbar caching:** Sorts `(!el.focused_text_input, priority(el, goal))` before capping at `96` (`64` in prompt), ensuring focused inputs survive crowded pages ([`uia/win32.rs:688-692`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/win32.rs#L688-L692)). Caches `Shell_TrayWnd` for `10s`, explicitly clearing `focused_text_input` on cached taskbar items ([`uia/win32.rs:643-676`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/uia/win32.rs#L643-L676)).
- **Observation integrity:** Runs `capture_agent_screen` and `capture_for_goal` concurrently inside `std::thread::scope`, checks `foreground != capture::foreground_id()` and screen dimension equality afterward, and retries once (`observe()`) if the active window or resolution shifted mid-capture ([`lib.rs:151-198, 297-307`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L151-L198)).
- **No COM timeout guard:** Uses `CUIAutomation` instead of `CUIAutomation8` with `SetConnectionTimeout` / `SetTransactionTimeout` (unlike Freefall's `2000ms` cap in [`clients/windows/src/win/input.rs:546-556`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/win/input.rs#L546-L556)), so a hung foreground app can stall UIA calls for the default ~20s.

---

## 5. Grounding & Annotation Tradeoffs

| Aspect | OpenFall SoM + Ruler + Crosshair | Freefall Clean Frame + Separate Table |
|---|---|---|
| **Strengths** | Dramatically improves weaker/free-tier VLMs (`gemini-2.5-flash`, open-weight models) on spatial tasks by giving visual `100..900` rulers, numbered badges matching text IDs, amber taskbar markers, and click feedback (`+` crosshair). | Zero pixel occlusion over tiny icons/text; supports exact pixel math without JPEG ringing around drawn boxes; scales to 150+ elements with compact diffs. |
| **Weaknesses** | Two-pass solid badges can still cover small adjacent labels; `t >= 930` hard-codes taskbar color ([`annotate.rs:177`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/capture/annotate.rs#L177)); JPEG `Q68` slightly smears 5×7 bitmap digits; no badge distinction for `focused_text_input`. | Requires stronger multimodal grounding for pixel clicks when an element lacks an AX entry. |

---

## 6. Recommended Upgrades for OpenFall

1. **Adopt `CUIAutomation8` with `2000ms` connection & transaction timeouts** to prevent hung Electron/Win32 apps from blocking `observe_once()` (mirrors Freefall [`win/input.rs:546-556`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/win/input.rs#L546-L556)).
2. **Add `changed_rect` + caret-blink suppression (`<=4×48px`)** to `RawScreenCapture` diffing so blinking carets stop falsely setting `changed = true`, and add a lightweight local `4×4` cell diff so 1–2 typed characters are never missed between 8 KB sample points.
3. **Visually highlight `[FOCUSED]` elements** in `annotate.rs` (distinct outline color/thickness) so the model immediately sees where keyboard input will land without relying solely on text.
4. **Fix the hard-coded `t >= 930` taskbar heuristic** by tagging elements collected from `Shell_TrayWnd` explicitly instead of checking Y-coordinate thresholds (breaks on top/side/auto-hide or tall taskbars).
5. **Expand UIA cached properties** to include `AutomationId`, `ClassName`, `IsDialog`, `ProcessId`, and `RuntimeId` (for stable cross-step identity — see [05-desktop-interaction.md](./05-desktop-interaction.md)).
6. **Add optional multi-monitor virtual-desktop coordinates** using `EnumDisplayMonitors` + `SM_X/Y/CX/CYVIRTUALSCREEN` (like Freefall's `displays_win.py` / `win/capture.rs`) so windows on secondary monitors are no longer clipped out.
7. **Compact AX-tree diffs on turns 2+** (re-anchoring every ~6 turns or high diff ratio, modeled on Freefall `elements.py:53-55`) to cut prompt token overhead during multi-step tasks.
