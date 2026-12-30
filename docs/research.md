# OpenFall — Phase 0 Research & Architecture Benchmarks

> Status: Initial technical research & decisions locked for Windows-first MVP (Tauri v2 + Rust + React/TypeScript).

## 1. Free & Fast BYOK Vision Model Matrix

| Provider | Model / Endpoint | Tier | Vision | Notes & Role |
| :--- | :--- | :--- | :--- | :--- |
| **Google Gemini (Native)** | `gemini-2.5-flash` | Free tier (AI Studio key) | Yes | Default starter: fast multimodal vision + structured JSON tool calls |
| **Google Gemini Live API** | WebSocket bidirectional stream | Free tier / low cost | Yes (live frames + audio) | Closest experience to OpenAI Skydive real-time loop |
| **OpenRouter** | `:free` vision routes (OpenAI-compatible) | Free | Model-dependent | Easy fallback/switcher across open-weight VL models |
| **Groq** | `whisper-large-v3-turbo` (+ fast LLM/vision routes) | Free tier | Audio STT + LLM | Primary Push-to-Talk STT engine (<500ms latency) |
| **Ollama / LM Studio** | `qwen2.5vl:7b`, `llama3.2-vision` | 100% Free & Local | Yes | Fully offline private computer use |
| **Custom OpenAI-Compatible** | User base URL + key | User-defined | Configurable | Supports vLLM, Together, Fireworks, OpenAI, proxies |

## 2. Windows Screen Capture Comparison

| Method | Latency | Self-Exclusion | Multi-Monitor / DPI | Decision |
| :--- | :--- | :--- | :--- | :--- |
| **Windows.Graphics.Capture (WGC)** | ~8–15ms | Native via `WDA_EXCLUDEFROMCAPTURE` | Excellent (Win10 1903+ / Win11) | **Primary target** |
| **DXGI Desktop Duplication** | ~5–10ms | Supported via `WDA_EXCLUDEFROMCAPTURE` | Very good (needs fallback on some GPU/RDP setups) | Optional fast path |
| **GDI `BitBlt`** | ~20–40ms | Supported via `WDA_EXCLUDEFROMCAPTURE` | Simple, universal fallback | **MVP baseline fallback** |

**Key implementation note:** Always call `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` on OpenFall's `PillWindow` and `OverlayWindow` so the agent never sees its own overlay glow or command bar in screenshots.

## 3. Hybrid Grounding Strategy

Pure vision coordinates (`x, y`) frequently miss small buttons on smaller/free models. OpenFall uses a **hybrid** loop:

1. **Primary — Windows UIAutomation (A11y Tree):** Walk the focused window's interactive elements (`Button`, `Edit`, `MenuItem`, `TabItem`, `Hyperlink`, `ListItem`, `CheckBox`). Assign short integer IDs (`[1]`, `[2]`, ...) with normalized bounding boxes.
2. **Visual Context — Resized Screen Capture:** Downscale screenshot (default max 1280px wide, JPEG quality ~75%) + block-hash **frame diffing**. If the screen has not changed beyond threshold, avoid redundant LLM calls.
3. **Fallback — Pure Vision `(x, y)`:** For canvas apps, games, video editors, or remote desktop windows with empty A11y trees, fall back to direct normalized `[0..1000]` coordinates mapped back to physical DPI-aware pixels.

## 4. Tauri v2 Multi-Window Overlay Architecture

- **`pill` window:** Frameless, transparent, always-on-top, compact floating command bar (`~420x64` collapsed, expandable for live trace). Excluded from screen capture.
- **`overlay` window:** Full-screen transparent, **click-through** (`set_ignore_cursor_events(true)`), always-on-top window rendering the subtle perimeter halo and animated click ripples. Excluded from screen capture.
- **`settings` window:** Standard native window opened on demand (or from system tray) for BYOK keys, model presets, hotkeys, mouse speed, and safety guardrails.

## 5. Safety & Emergency Stop Design

1. **Double-`Esc` Watchdog:** Low-level keyboard hook (`WH_KEYBOARD_LL`) listening for two `Esc` presses within 500ms → immediately transitions agent state to `Paused` and releases any held keys/mouse buttons.
2. **Mouse Takeover Detection:** Tracks injected vs physical cursor moves (`LLMHF_INJECTED`). Any real human mouse movement exceeding a small pixel threshold automatically pauses the agent.
3. **Risk Classifier:** Inspects target action + element name/URL/command before executing. High-risk actions (file deletion, terminal commands matching destructive patterns, checkout/payment screens, send email/message, password fields) pause and surface a confirmation prompt.

## 6. Benchmark Suite (To Execute in Phase 5)

Track **success rate**, **steps to completion**, and **median wall-clock time** across 5 core tasks:
1. Open Notepad, type a short note, save it to Desktop as `test.txt`.
2. Open Calculator and compute a multi-step expression.
3. Navigate Windows File Explorer and rename a folder.
4. Open Windows Settings and toggle a non-destructive UI setting (e.g. search bar lookup).
5. Open a browser tab and perform a search + open the first result.
