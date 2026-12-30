# Contributing to OpenFall

Thanks for your interest in contributing to **OpenFall** — an open-source (Apache-2.0), free, BYOK Windows computer-use alternative to OpenAI Skydive.

Every contribution counts, whether it is a bug fix, a new provider preset, better UIAutomation grounding, benchmark runs, or documentation improvements.

---

## Architecture Overview

OpenFall is a **Tauri v2** desktop app with a native **Rust** backend and a **React 19 + TypeScript + Tailwind CSS v4** frontend split across three specialized windows (`pill`, `overlay`, `settings`).

### Module Map

```text
OpenFall/
├── src/                               # React 19 + TypeScript + Tailwind CSS v4 frontend
│   ├── main.tsx                       # Entry point routing by Tauri window label
│   ├── App.tsx                        # Shared root shell
│   ├── index.css                      # Tailwind v4 styles & overlay visual tokens
│   ├── lib/
│   │   └── types.ts                   # Shared TypeScript IPC types & state contracts
│   └── windows/
│       ├── PillWindow.tsx             # Always-on-top floating command bar (expanded/collapsed)
│       ├── OverlayWindow.tsx          # Click-through perimeter halo & click-ripple overlay
│       └── SettingsWindow.tsx         # BYOK keys, model presets, hotkeys & safety config
│
├── src-tauri/                         # Tauri v2 / Rust native backend
│   ├── tauri.conf.json                # Window config, contentProtected, NSIS/MSI bundles
│   ├── capabilities/default.json      # Tauri v2 capability permissions
│   ├── Cargo.toml                     # Rust dependencies (windows 0.62, reqwest, keyring, etc.)
│   └── src/
│       ├── main.rs                    # Binary entry point
│       ├── lib.rs                     # Tauri builder, setup hooks & IPC command registry
│       ├── agent/mod.rs               # Agent state machine, step loop & status types
│       ├── audio/mod.rs               # Push-to-Talk microphone capture (cpal/hound) & STT client
│       ├── capture/mod.rs             # Screen capture, resize/JPEG encode & frame diffing
│       ├── input/mod.rs               # DPI-aware mouse/keyboard injection (SendInput)
│       ├── providers/mod.rs           # BYOK presets & adapters (Gemini, Live WS, OpenRouter, Groq, Ollama/LM Studio, custom)
│       ├── safety/mod.rs              # Double-Esc watchdog, mouse takeover, risk gate & window blocklist
│       ├── storage/mod.rs             # Windows Credential Manager (keyring) & local settings
│       └── uia/mod.rs                 # Windows UIAutomation accessibility tree walker & element IDs
│
├── docs/
│   ├── research.md                    # Phase 0 architecture & capture/grounding research
│   └── benchmarks.md                  # 10-task Windows desktop benchmark suite & rubric
└── .github/                           # CI, release workflow, issue & PR templates
```

### Runtime Loop (High Level)

1. User submits a goal via the **floating pill** (typed or Push-to-Talk `Ctrl+Space`).
2. `capture` grabs the desktop (excluding OpenFall's own `pill` and `overlay` windows via `WDA_EXCLUDEFROMCAPTURE` / `set_content_protected(true)`) and checks block-hash screen diff.
3. `uia` extracts interactive accessibility elements from the focused window and assigns compact numeric IDs.
4. `providers` sends the task, resized screenshot, and element list to the configured BYOK model (or falls back to pure-vision normalized `[0..1000]` coordinates when no A11y tree is available).
5. `safety` evaluates the proposed action against the **sensitive window blocklist**, **high-risk confirmation gate**, **mouse takeover detector**, and **double-`Esc` emergency abort**.
6. `input` executes the approved DPI-aware action and emits ripple/halo feedback to `overlay`.

---

## Local Windows Development Setup

### Prerequisites

- **OS:** Windows 10 (version 2004+) or Windows 11 with the **Microsoft Edge WebView2 Runtime**
- **Rust:** Stable toolchain via [rustup](https://rustup.rs/) with MSVC target (`x86_64-pc-windows-msvc`)
- **Visual Studio C++ Build Tools:** "Desktop development with C++" workload
- **Node.js:** 22 LTS (20+ supported)
- **Package Manager:** `pnpm` (`corepack enable` or `npm install -g pnpm`)

### Quick Setup

```powershell
# 1. Clone the repository
git clone https://github.com/openfall/openfall.git
cd openfall

# 2. Install frontend dependencies
pnpm install

# 3. Run OpenFall in development mode (hot-reloading frontend + Rust backend)
pnpm tauri dev
```

### Running Checks Before Opening a PR

OpenFall's CI runs on `windows-latest`. Run these exact checks locally before pushing:

```powershell
# Type-check & build the React/Vite frontend
pnpm build

# Run Rust unit tests
cargo test --manifest-path src-tauri/Cargo.toml

# Run Clippy with warnings denied
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings

# (Recommended) Check Rust formatting
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
```

---

## Pull Request & Testing Checklist

Before submitting a PR:

1. **Fork & branch** from `main` using a descriptive branch name (e.g., `feat/multi-monitor-picker`, `fix/dpi-click-offset`).
2. **Keep PRs focused** — one logical change per pull request makes review much faster.
3. **Add tests** where practical (e.g., unit tests for coordinate mapping, diff thresholds, risk classification, provider request serialization).
4. **Never log or commit secrets** — API keys, auth headers, and bearer tokens must stay inside Windows Credential Manager (`keyring`).
5. **Respect safety invariants** — changes touching `capture/`, `input/`, `safety/`, or overlay window flags must keep:
   - `WDA_EXCLUDEFROMCAPTURE` / `set_content_protected(true)` enabled on `pill` and `overlay`
   - Double-`Esc` emergency abort responsive
   - Human mouse takeover detection working
   - High-risk confirmation & sensitive window blocklist intact
6. **Verify on Windows** — note your Windows build, DPI scaling (e.g. 100%, 125%, 150%), and provider preset in the PR description.
7. **Update documentation** (`README.md`, `CHANGELOG.md`, `docs/`) when adding features or changing behavior.

---

## Good First Issues (Curated Roadmap)

Looking for a meaningful place to start? These self-contained improvements are ideal first contributions:

- **macOS & Linux Platform Adapters:** Abstract `capture`, `input`, and `uia` behind clean cross-platform traits and contribute implementations for macOS (`ScreenCaptureKit`, `CGEvent`, `AXUIElement`) or Linux (`xdg-desktop-portal`/PipeWire, `uinput`/`xdotool`, AT-SPI).
- **Local `whisper.cpp` Sidecar:** Add a fully offline Push-to-Talk STT backend alongside Groq Whisper (`whisper-large-v3-turbo`) so voice commands work with zero cloud keys.
- **Macro Recording & Deterministic Replay:** Record a sequence of approved UIA/input steps as JSON and allow one-click replay (with safety gates still enforced) for repetitive workflows.
- **Multi-Monitor & Window Picker:** Let users target a specific monitor or application window for capture and coordinate mapping instead of defaulting to the primary display.
- **Benchmark Runner & Results:** Execute the 10 standardized tasks in [docs/benchmarks.md](docs/benchmarks.md) against a free or local model (e.g., Gemini 2.5 Flash, OpenRouter `:free`, Ollama `qwen2.5vl:7b`) and open a PR filling in the comparison table.
- **Additional Risk Rules & Unit Tests:** Expand `src-tauri/src/safety` patterns and test coverage for destructive CLI commands, sensitive window titles, and multilingual confirmation buttons.

---

## Code of Conduct & License

Be respectful, constructive, and safety-minded. By contributing to OpenFall, you agree that your contributions will be licensed under the **Apache License 2.0** (`LICENSE`).
