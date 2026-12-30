# OpenFall — Deep Research: Open-Source Skydive Alternatives

> Research conducted to fix OpenFall's Gemini Live reliability, eliminate quota burn (`code 1011`), and adopt proven patterns from the strongest open-source Skydive alternatives.

## 1. Why Opensky Works With Gemini Live While OpenFall Hit Quota (`code 1011`)

Google AI Studio's **Free Tier** rate limits for Gemini Live models (`gemini-live-1`, `gemini-4-live`, `gemini-3.8-live`) are strict on **session handshakes**:
- **RPM:** 5 requests/minute
- **TPM:** 65,000 tokens/minute
- **RPD:** **20 requests/day**
- **Concurrent Sessions:** max 5 project-wide

### What caused OpenFall to burn quota immediately:
1. **Reconnect storm on errors/empty turns:** `GeminiLiveProvider::execute_turn_with_reconnect` tore down the WebSocket and opened a brand-new `BidiGenerateContent` handshake on every empty `turnComplete` or transient error (2–3× quota burn per task).
2. **`Test Connection` burned a full session:** Opening a separate socket to test and closing it immediately consumes part of the 20 RPD budget.
3. **No shared app-wide session:** Every new task created a brand-new `GeminiLiveProvider` instead of reusing one persistent session.
4. **Fighting the Live protocol with discrete turns:** Disabling VAD and forcing atomic `clientContent` turns with huge text prompts works against how native-audio Live models (`gemini-live-1` / `gemini-4-live`) are trained to operate.
5. **No direct OS shortcut tools:** Asking a vision model to visually hunt for Chrome across Desktop/Start Menu takes 4–6 screen turns (and wastes tokens/time) when a single `open_app("chrome")` tool finishes in <500ms!

---

## 2. How Top Open-Source Skydive Alternatives Work

| Project | Repo / Author | Core Stack | Model Routing | Standout Patterns to Adopt |
| :--- | :--- | :--- | :--- | :--- |
| **Opensky** | `saadkamal/opensky` / `Abhishek764/opensky` | Cross-platform desktop | ChatGPT, OpenAI Realtime, **Gemini Live**, OpenRouter, Ollama + Whisper | Numbered Windows UIAutomation map, custom blue visual cursor, ~1 FPS frame diffing, instant user takeover, single persistent session |
| **Spacedive** | `abuzar0013/spacedive` | Native Swift (macOS) | **Gemini Live (`gemini-4-live`)** directly via `BidiGenerateContent` | One persistent WebSocket per session, native `functionDeclarations` (click, type, scroll, **open app**), live audio response + Accessibility + OCR |
| **Freefall** | `walidboulanouar/freefall` | Swift + Rust + Python | BYOM (OpenAI, Anthropic, Gemini, OpenRouter, DeepSeek, Ollama) | Dual-brain (fast local checks + planner VLM), `Guide mode` / `Dry Run`, privacy masking of password fields, double-`Esc` + mouse takeover |
| **openSkydive** | `ThinkFlowLab/openSkydive` | Cross-platform | Pluggable `--provider` + local grounding (`GUI-Actor-2B`) + MCP | Clean tool/MCP layer, fast specialized grounding actors |
| **UI-TARS Desktop** | ByteDance | Desktop + VLM + MCP | Specialized GUI VLMs (`UI-TARS`) | System-2 reflection loops + MCP integration |
| **Bytebot** | `bytebot.ai` | NestJS + Next.js + `nut.js` | Multi-provider (Anthropic, OpenAI, Gemini) | Clean daemon/action separation + structured tool execution |

---

## 3. Concrete Upgrade Plan for OpenFall v0.2 (Adopting the Best Patterns)

1. **Single Persistent Gemini Live Session (zero quota churn):**
   - Own ONE `GeminiLiveProvider` inside `AppState` (not recreated per task or per `Test Connection`).
   - Stop aggressive reconnect-on-empty-turn loops; retry gently inside the same open socket with a short nudge (`"Call a tool now."`) before ever dropping the session.
   - Use **`gemini-live-1`** / **`gemini-4-live`** cleanly with proper `realtimeInput.video` streaming, low-res fast JPEG frames (max 1024px wide, Q65) to stay well under the **65k TPM** free-tier ceiling.
2. **Add High-Level OS Action Tools (Opensky / Spacedive secret weapon!):**
   - `open_app(name)` — launches Chrome, Notepad, Calculator, Explorer, VS Code, etc. in **1 step (<300ms)** instead of 5 screenshot clicks!
   - `open_url(url)` — opens a URL directly in default browser.
   - Keep `click_element`, `click_xy`, `type_text`, `hotkey`, `scroll`, `drag` for in-app control.
3. **Smart Free-Tier Quota Guard & Auto-Fallback:**
   - Detect `code 1011` / HTTP `429` cleanly, track session count in memory, show a clear human-readable quota notice with exact link to AI Studio dashboard, and offer one-click switch (or optional auto-fallback) to **Gemini Flash** REST (`gemini-2.5-flash`) or **Ollama Local** (`qwen2.5vl:7b`).
4. **Live Frame Budgeter (TPM Protection):**
   - Only send a new screenshot when `frame_diff_ratio` exceeds threshold OR at max ~1 FPS, and cap UIA elements to the top 60 most relevant interactive controls (cuts tokens by ~60% per turn!).
5. **Visual Polish (Opensky style):**
   - Show the live action name + step progress inside the pill immediately and support **Dry Run / Guide Mode** (highlights where it wants to click without clicking).
