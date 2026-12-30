# Changelog

All notable changes to **OpenFall** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Planned
- Local `whisper.cpp` sidecar for fully offline Push-to-Talk STT
- Multi-monitor & target-window capture picker
- Macro recording & deterministic replay
- Full execution of the 10-task benchmark suite in [docs/benchmarks.md](docs/benchmarks.md)
- macOS and Linux platform adapters

---

## [0.1.0]

Initial Windows-first MVP release milestone of **OpenFall** — an open-source (Apache-2.0), free, BYOK computer-use alternative to OpenAI Skydive built with Tauri v2, Rust, and React 19.

### Added
- **Tauri v2 Multi-Window Shell:**
  - Always-on-top frameless transparent floating command **`pill`** window.
  - Full-screen transparent, click-through **`overlay`** window rendering perimeter halo and animated click-ripple feedback.
  - Dedicated **`settings`** window for BYOK API keys, model presets, hotkeys, and safety guardrails.
- **Hybrid Grounding Pipeline (Windows):**
  - Screen capture module (`src-tauri/src/capture`) with downscaling/JPEG encoding and block-hash screen diffing.
  - Windows `UIAutomation` accessibility tree walker (`src-tauri/src/uia`) mapping interactive elements to compact IDs.
  - Pure-vision normalized coordinate fallback for canvas apps and windows without A11y trees.
  - DPI-aware mouse and keyboard input injection (`src-tauri/src/input`).
- **BYOK Provider Presets (`src-tauri/src/providers`):**
  - **Google Gemini 2.5 Flash** (native free-tier multimodal vision preset).
  - **Google Gemini Live API** (WebSocket bidirectional streaming scaffold).
  - **OpenRouter Free** (`:free` OpenAI-compatible vision routes).
  - **Groq** (`whisper-large-v3-turbo` for fast Push-to-Talk STT + LLM routes).
  - **Ollama / LM Studio** (100% local offline vision models).
  - **Custom OpenAI-compatible** endpoint preset.
- **Voice-First Push-to-Talk (`src-tauri/src/audio`):**
  - Global hotkey (`Ctrl+Space`) recording pipeline (`cpal` + `hound`) wired for Groq Whisper STT.
- **Packaging & Automation:**
  - Windows CI workflow (`.github/workflows/ci.yml`) running frontend build, Rust unit tests, and Clippy.
  - Tag-triggered release workflow (`.github/workflows/release.yml`) producing NSIS (`.exe`) and Windows Installer (`.msi`) bundles with documented optional signing/updater secrets.
  - Issue and PR templates under `.github/`.

### Security
- **Windows Credential Manager (`keyring`)** storage for BYOK API keys (`src-tauri/src/storage`).
- **Capture Exclusion** (`contentProtected: true` / `WDA_EXCLUDEFROMCAPTURE`) applied to `pill` and `overlay` windows.
- **Double-`Esc` Emergency Abort** watchdog to stop the agent loop immediately.
- **Physical Mouse-Move Takeover Detection** to pause automation when the user moves the mouse.
- **High-Risk Action Confirmation Gate** for destructive actions, terminal commands, payments, messaging, and password inputs.
- **Sensitive Window Blocklist** preventing inspection/interaction with sensitive apps.
- Zero telemetry; data flows strictly to user-configured BYOK endpoints.

### Documentation
- Added `README.md` with quickstart, BYOK free-model comparison table, safety overview, and architecture summary.
- Added `CONTRIBUTING.md`, `SECURITY.md`, `CHANGELOG.md`, and `docs/benchmarks.md` (10 standardized Windows desktop benchmark tasks).
- Retained `docs/research.md` covering Phase 0 technical research and architecture decisions.

### Known Limitations
- Windows-only (`Windows 10 2004+` / `Windows 11` with WebView2 Runtime) in `0.1.0`.
- Gemini Live API bidirectional streaming is currently a scaffold.
- Unsigned release builds may trigger a Windows SmartScreen warning until code-signing secrets are configured.
- Benchmark comparison table in `docs/benchmarks.md` is ready for community & maintainer baseline runs.

[Unreleased]: https://github.com/openfall/openfall/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/openfall/openfall/releases/tag/v0.1.0
