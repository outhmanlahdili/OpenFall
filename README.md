# OpenFall

> **Open-source, free, BYOK Windows computer-use alternative to OpenAI Skydive** — built with **Tauri v2 (Rust + React 19 / TypeScript / Tailwind CSS v4)**.

![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)
![Platform: Windows 10/11](https://img.shields.io/badge/platform-Windows%2010%2F11-0078D6.svg)
![Stack: Tauri v2](https://img.shields.io/badge/stack-Tauri%20v2%20%2B%20Rust%20%2B%20React%2019-24C8DB.svg)
![Status: v0.1.0 Alpha](https://img.shields.io/badge/status-v0.1.0%20alpha-orange.svg)

OpenFall gives you a lightweight, Skydive-style floating desktop agent powered by **your own API keys or local vision models**. Zero subscriptions, zero telemetry, native Windows `UIAutomation` grounding, and real safety guardrails that keep you in control.

---

## Key Features

- **Hybrid Grounding Engine:** Combines live screen capture + block-hash diffing, the native Windows `UIAutomation` accessibility tree (short element IDs), and pure-vision normalized `[0..1000]` coordinate fallback for canvas/game/remote apps.
- **Skydive-Style Floating Pill & Overlay:** Always-on-top frameless command pill (`contentProtected: false` so it remains visible in user screenshots) + full-screen click-through perimeter halo and click ripples (`overlay` excluded from screen capture via `set_content_protected(true)` / `WDA_EXCLUDEFROMCAPTURE`).
- **Voice-First Push-to-Talk (`Ctrl+Space`):** Speak your command naturally with fast free STT via Groq (`whisper-large-v3-turbo`).
- **Bring Your Own Key (or Go 100% Local):** Switch effortlessly between free-tier cloud vision APIs, Gemini Live WebSocket streaming scaffold, OpenRouter `:free` routes, local Ollama/LM Studio models, or any custom OpenAI-compatible URL.
- **Human-in-the-Loop Safety:** Built-in emergency abort, mouse takeover pause, high-risk confirmation gates, sensitive window blocklist, and OS-native secret storage.

---

## Quickstart

### Prerequisites

- **Windows 10 (2004+)** or **Windows 11** with the **Microsoft Edge WebView2 Runtime**
- **Rust** (stable, `x86_64-pc-windows-msvc`) + Visual Studio C++ Build Tools
- **Node.js 22 LTS** (20+ supported) & **`pnpm`**

### Run in Development Mode

```powershell
git clone https://github.com/openfall/openfall.git
cd openfall
pnpm install
pnpm tauri dev
```

### Build Windows Installers (`.exe` / `.msi`)

```powershell
pnpm build
pnpm tauri build --bundles nsis,msi
```

### First-Time Setup

1. Launch OpenFall and open **Settings** from the floating pill or system tray.
2. Pick a model preset (e.g., **Gemini 2.5 Flash** for a free cloud start, or **Ollama** for 100% offline use).
3. Enter your API key if required — keys are stored in **Windows Credential Manager**, never in plaintext files.
4. Type a command in the pill or hold **`Ctrl+Space`** to speak.

---

## BYOK Free & Fast Model Comparison

| Provider / Preset | Default Model / Endpoint | Tier / Cost | Role | Notes |
| :--- | :--- | :--- | :--- | :--- |
| **Google Gemini (Native)** | `gemini-2.5-flash` | Free tier (AI Studio key) | Vision + Action | Recommended starter: fast multimodal vision & structured tool calls |
| **Google Gemini Live API** | WebSocket bidirectional stream | Free tier / low cost | Live Agent (scaffold) | Closest path to real-time Skydive-style streaming loops |
| **OpenRouter Free** | `:free` vision routes | Free | Vision Fallback | OpenAI-compatible switcher across open-weight VL models |
| **Groq** | `whisper-large-v3-turbo` | Free tier | Push-to-Talk STT | Ultra-fast voice transcription for `Ctrl+Space` (+ fast LLM routes) |
| **Ollama / LM Studio** | `qwen2.5vl:7b`, `llama3.2-vision` | 100% Free & Local | Offline Vision | Zero cloud traffic — screenshots never leave your machine |
| **Custom OpenAI-Compatible** | User base URL + model | User-defined | Any Provider | Works with vLLM, Together, Fireworks, OpenAI, or internal proxies |

---

## Safety & Privacy Overview

Computer-use agents can click and type on your behalf — OpenFall enforces layered guardrails by default:

- **Windows Credential Manager (`keyring`):** API keys are stored in the OS vault, never logged or saved in plaintext.
- **Overlay Capture Exclusion (`WDA_EXCLUDEFROMCAPTURE`):** OpenFall's click-through `overlay` has `contentProtected: true` so halos and ripples are excluded from screenshots, while `pill` keeps `contentProtected: false` so the floating bar remains visible in user screenshots (OpenFall's UIA walker still skips OpenFall's own windows).
- **Double-`Esc` Emergency Abort:** Tap `Esc` twice to immediately stop the agent loop.
- **Physical Mouse-Move Takeover Detection:** Move your mouse during execution to pause automation and instantly regain control.
- **High-Risk Action Confirmation Gate:** Prompts before destructive actions (deletions, risky terminal commands, payments/checkout, sending messages, password inputs).
- **Sensitive Window Blocklist:** Prevents automation from inspecting or interacting with sensitive applications.
- **Zero Telemetry:** No analytics, no crash uploads, no OpenFall servers in the loop.

See [SECURITY.md](SECURITY.md) for the full threat model and responsible disclosure policy.

---

## Architecture Summary

OpenFall pairs a native **Rust** control plane with a **React 19** multi-window UI inside **Tauri v2**:

```text
  [ PillWindow ]  (floating command bar, contentProtected: false)
  [ OverlayWindow ] (click-through halo & click ripples, capture-excluded)
  [ SettingsWindow ] (BYOK keys, presets, hotkeys, safety config)
          │
          ▼  Tauri v2 IPC
  ┌──────────────────────────────────────────────────────────────────┐
  │ Rust Backend (src-tauri/src/)                                    │
  │  agent/     Step loop & status state machine                     │
  │  capture/   Screen grab, resize/JPEG encode & frame diffing      │
  │  uia/       Windows UIAutomation tree walker + numeric IDs       │
  │  providers/ Gemini, Live WS, OpenRouter, Groq, Ollama, Custom    │
  │  safety/    Double-Esc, mouse takeover, risk gate & blocklist    │
  │  input/     DPI-aware mouse & keyboard injection                 │
  │  audio/     Push-to-Talk capture (cpal/hound) & STT client       │
  │  storage/   Windows Credential Manager (keyring) & preferences   │
  └──────────────────────────────────────────────────────────────────┘
```

For the full module map, dev workflow, and Good First Issues (macOS/Linux adapters, local `whisper.cpp` sidecar, macro recording, multi-monitor picker), see [CONTRIBUTING.md](CONTRIBUTING.md).

---

## Documentation

- [Phase 0 Research & Architecture](docs/research.md)
- [10-Task Windows Benchmark Suite](docs/benchmarks.md)
- [Contributing Guide & Roadmap](CONTRIBUTING.md)
- [Security Policy & Threat Model](SECURITY.md)
- [Changelog](CHANGELOG.md)

---

## License

Licensed under the **Apache License, Version 2.0** — see [LICENSE](LICENSE) for details.
