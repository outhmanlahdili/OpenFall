# Freefall Repository Analysis & Licensing Audit

> **Scope:** Complete source-level inventory, manifest audit, licensing review, advertised-vs-implemented parity check, entry points, call paths, and v0.5.0/v0.6.0 release history for Freefall at pinned commit `fa158a33c32015ba89e0bc81e23e38678ca09824` (v0.6.0, 2026-12-30), cross-referenced against OpenFall at baseline commit `e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9`.
>
> **Trust boundary:** All Freefall repository content was inspected as untrusted source data. No upstream implementation was copied verbatim into OpenFall.

---

## 1. Repository Overview & Inventory

Freefall ([`walidboulanouar/freefall`](https://github.com/walidboulanouar/freefall/tree/fa158a33c32015ba89e0bc81e23e38678ca09824)) is a multi-runtime monorepo consisting of a **Python brain** (`src/freefall/`) that plans, gates, verifies, and recovers tasks, paired with **native OS clients** that capture screens, read accessibility trees, and execute actions over a shared WebSocket JSON-Schema protocol (`protocol/freefall-protocol.v1.json`).

### Top-Level Directory Counts

| Directory | File Count | Role |
|---|---:|---|
| `src/` | 154 | Python brain (`src/freefall/`): planning, execution loop, safety gate, providers, deciders, live voice, capture, act, MCP, WebSocket server |
| `tests/` | 985 | Python unit/integration/e2e tests, including `e2e_macos/` (402 files), `fixtures/` (25 files), `bench/` (3 files) |
| `app/` | 335 | macOS native Swift 6.0 client (`FreefallApp`, `FreefallClient`, `FreefallCore`, `freefall-client`, `FixtureApp`, and 189 Swift test files) |
| `clients/` | 148 | Rust 2024 workspace: `protocol`, `core`, `windows`, `linux`, and partial Rust brain crates (`brain/pycompat`, `brain/gate`, `brain/lines`) |
| `scripts/` | 53 | Build, DMG/MSI packaging, CI gates (`scripts/ci/`), benchmarks (`bench_speed.py`, `bench_report.py`, `confirm_recall.py`), e2e harnesses (`scripts/e2e/`) |
| `docs/` | 28 | Static marketing/comparison site (`docs/index.html`, SEO pages), release notes (`v0.2.0.md`–`v0.6.0.md`), privacy disclosure page |
| `benchmarks/` | 24 | Raw JSON benchmark outputs for endpointing, launch latency, speed baselines, KV-cache/prompt A/B tests |
| `assets/` | 15 | Visual/branding assets |
| `.github/` | 10 | CI workflows, PR quality script (`pr_quality.py`), templates |
| `protocol/` | 2 | Wire contract: `freefall-protocol.v1.json` (JSON Schema draft 2020-12) and `protocol/README.md` |
| `packaging/` | 1 | Homebrew cask formula (`packaging/homebrew/freefall.rb`) |

Root files: `pyproject.toml`, `Makefile`, `LICENSE`, `README.md`, `BENCHMARKS.md`, `CONTRIBUTING.md`, `SECURITY.md`, `SPONSORS.md`, `.env.example`, `.gitignore`.

### Python Brain Module Map (`src/freefall/`)

| Subpackage | Key Files | Responsibility |
|---|---|---|
| Top-level | `__init__.py`, `__main__.py`, `cli.py` (2,462 lines), `config.py`, `commands.py`, `elements.py`, `platforms.py`, `privacy.py`, `redact.py`, `typed_text.py`, `types.py`, `clock.py`, `consent.py`, `instant.py`, `named_press.py`, `open_links.py`, `open_sites.py`, `catalog.py`, `app_notes.py`, `telemetry.py`, `update.py` | CLI entry point, configuration loading, command grammar, element table/AX diffing, redaction, instant deterministic routes |
| `brain/` | `loop.py` (13,935 lines), `prompt.py` (531 lines), `settle.py` (617 lines), `readback.py` (583 lines), `recover.py` (235 lines), `stream_guard.py` (127 lines), `done_proof.py` (1,637 lines), `done_state.py` (1,348 lines), `done_recheck.py` (109 lines), `done_plan.py` (79 lines), `escalation.py` (52 lines), `planned_window.py`, `setting_value.py`, `start_launch.py`, `table_proof.py`, `redraw.py`, `say_turn.py`, `first_press.py`, `mail_subject.py`, `tips/` | Planner loop, KV-cache-friendly prompt assembly, act-or-wait settling, per-step readback, stuck-run recovery, completion verification, sticky model escalation |
| `server/` | `session.py` (3,271 lines), `dispatch.py` (2,515 lines), `routines.py` | Loopback WebSocket session (`ws://127.0.0.1:8765/v1/session`), lazy task-module loader, `WireGate`, `WireSink`, saved routines |
| `tasks/` | `queue.py` (338 lines), `routines.py` | Multi-task list parsing (up to `MAX_ITEMS = 20`), checklist `[x]` skipping, routine recording/replay |
| `providers/` | `base.py`, `anthropic.py`, `gemini.py`, `gemini_computer_use.py`, `gemini_live.py`, `openai_compatible.py`, `openai_responses.py`, `openai_realtime.py`, `openrouter.py`, `deepseek.py`, `vercel.py`, `chatgpt.py`, `planner_tools.py`, `winacl.py`, `_http.py`, `fake.py` | Planner LLM adapters, HTTP/2 pooling, native tool-call batching, scripted fake provider |
| `decide/` | `base.py`, `local.py`, `structured.py`, `split.py`, `gemini_decisions.py`, `openai_decisions.py`, `jev.py`, `liquid.py`, `nemotron.py`, `addressed.py`, `failure.py`, `fake.py` | Small decision/predicate models for `step_done`, `page_loading`, `sheet_opening`, `agent_acting`, and safety scoring |
| `safety/` | `gate.py`, `acting.py`, `egress.py`, `killswitch.py`, `permission_prompts.py`, `system_items.py`, `terminal.py` | Risk classification, floor deny rules, cross-process acting lock, egress disclosure, kill switch |
| `capture/` | `backends.py`, `capturer.py`, `displays.py`, `displays_win.py`, `errors.py`, `gate.py`, `ring.py` | Frame ring buffer, capture-time vs arrival-time matching (`shows_after`), display enumeration |
| `act/` | `ax.py`, `backend.py`, `events.py`, `executor.py`, `focus.py`, `interrupt.py`, `interrupt_win.py`, `keys.py`, `mapping.py`, `quartz.py`, `windows.py` | CLI-mode execution adapters, focus checks, key mapping, held modifier tracking |
| `audio/` | `early.py`, `endpoint.py`, `languages.py`, `local_speech.py`, `sources.py`, `speech_worker.py`, `stt.py`, `utterance.py`, `vad.py`, `voice.py` | VAD/endpointing, local ONNX ASR (`onnx-asr`), cloud STT, early transcription |
| `live/` | `agent.py`, `base.py`, `echo.py`, `fake.py`, `gemini.py`, `interactions.py`, `openai.py`, `qwen.py`, `resolve.py` | Live duplex voice agents (Gemini Live, OpenAI Realtime, Qwen Omni) |
| `point/` | `dexter.py`, `gestures.py`, `wire.py` | Optional `msgpack`-based pointer lane (`dexter-server`) |
| `mcp/` | `__init__.py` | Local MCP server (`mcp==1.30.0`) exposing brain tools over stdio or HTTP |

### Rust Workspace (`clients/`)

Defined in [`clients/Cargo.toml`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/Cargo.toml#L1-L51) (edition `2024`, `rust-version = "1.85"`, resolver `3`, release `lto = true`, `codegen-units = 1`, `strip = true`):

| Crate | Path | Purpose |
|---|---|---|
| `freefall-protocol` | `clients/protocol/` | Wire contract structs for both clients (`lib.rs`) and Rust brain (`brain.rs`); schema parity test (`tests/spec.rs`) |
| `freefall-client-core` | `clients/core/` | Shared OS-neutral session (`session.rs`), runner (`runner.rs`), safety (`safety.rs`), privacy (`privacy.rs`), lines/plan/media/owner/consent/disclosure, fakes (`fakes.rs`) |
| `freefall-windows` | `clients/windows/` | Windows backends (`win/`): WGC capture, D3D11/WIC JPEG, UIA cache request, background patterns/messages, drive `SendInput`, LL hooks, MSI packaging |
| `freefall-linux` | `clients/linux/` | Linux backends: X11 Composite/RandR/XTest/XInput2, Wayland ScreenCast/RemoteDesktop/GlobalShortcuts portals + PipeWire, AT-SPI (`zbus`), stop file, AppImage |
| `freefall-pycompat` | `clients/brain/pycompat/` | Rust brain migration: Python `str`/`re` compatibility tables & translator |
| `freefall-gate` | `clients/brain/gate/` | Rust brain phase 1: safety gate deny/key-combination rules with Python parity (`tests/parity.rs`) and backtracking timing tests (`tests/backtracking.rs`) |
| `freefall-lines` | `clients/brain/lines/` | Rust brain phase 2a: command line grammar, key names, draw lines, Python parity tests |

### macOS Swift Package (`app/`)

Defined in [`app/Package.swift`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/app/Package.swift#L1-L84) (`swift-tools-version: 6.0`, `.macOS(.v14)`, language mode v5):

- **Products:** `FreefallCore` (42 files), `FreefallClient` (47 files), `FreefallApp` (26 files), `freefall-client` (6 files), `FixtureApp` (1 file).
- **Linked frameworks (Client):** `ScreenCaptureKit`, `AVFoundation`, `Speech`, `ApplicationServices`, `AppKit`, `Carbon`, `CoreAudio`, `AudioToolbox`, `ServiceManagement`, `Vision` (added in v0.6.0 for local OCR fallback).
- **Tests:** `FreefallAppTests` (42 files), `FreefallClientTests` (101 files), `FreefallCoreTests` (46 files).

### Contrast with OpenFall Inventory

OpenFall ([`e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9`](https://github.com/outhmanlahdili/OpenFall/tree/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9)) is a compact, single-process **Tauri v2** Windows desktop app:
- **Rust backend (`src-tauri/src/`):** 25 files across `lib.rs` (1,141 non-blank lines / 1,238 total), `main.rs`, `agent/` (4 files), `audio/` (3 files), `capture/` (3 files), `input/` (2 files), `providers/` (5 files), `safety/` (3 files), `storage/` (1 file), `uia/` (2 files).
- **React 19 frontend (`src/`):** 12 files (`App.tsx`, `main.tsx`, `index.css`, `windows/{PillWindow,OverlayWindow,SettingsWindow}.tsx`, `components/{ConfirmModal,ModelPicker,TraceDrawer}.tsx`, `store/agentStore.ts`, `lib/{tauri,types}.ts`).
- **License:** Apache-2.0 ([`src-tauri/Cargo.toml:6`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/Cargo.toml#L6)).

---

## 2. Manifests, Dependency Hygiene & Build Gates

### `pyproject.toml` (Python Brain)

Source: [`pyproject.toml:1-151`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/pyproject.toml#L1-L151)

- **Package:** `freefall` version `0.6.0`, `requires-python = ">=3.11"`, license `MIT`.
- **Description (telling parity note):** `"Open-source, model-agnostic voice-and-screen computer-use agent for macOS, with an experimental Windows CLI"` ([`pyproject.toml:8`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/pyproject.toml#L8)).
- **Pinning strategy:** Every dependency is exact-pinned (`==`) because the tool injects OS input. Windows ships `pywin32==312; sys_platform == 'win32'` (required by `mcp==1.30.0`) and hash-locks wheels in `scripts/brain-lock-windows.txt` (`scripts/brain-lock.txt` on macOS).
- **Optional extras:**
  - `voice`: `sounddevice==0.5.6`.
  - `local-stt`: `onnx-asr==0.13.0`, `onnxruntime==1.23.2` (Python 3.12–3.13 only; ~121 MB on-device ASR).
  - `dev`: `pytest==9.2.0`, `coverage==7.18.0`.
- **Console script:** `freefall = "freefall.cli:main"` ([`pyproject.toml:99`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/pyproject.toml#L99)).
- **Package data:** `tested_models.json`, `update_keys.json`, `model_picks.json`.
- **Quality config:** `ruff` (line length 120, `E4,E7,E9,F,B,PLE`), `mypy` in report-only mode, `coverage` floor `80.11%` on macOS ([`Makefile:204`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/Makefile#L204)).

### `clients/Cargo.toml` (Rust Clients & Partial Rust Brain)

- All dependencies pinned exactly (`=x.y.z`) and built with `--locked`:
  - `serde = "=1.0.230"`, `serde_json = "=1.0.157"`
  - `tungstenite = "=0.30.0"` (plain loopback `ws://`, no TLS stack)
  - `regex = "=1.13.2"`, `fancy-regex = "=0.20.2"` (look-around/possessive groups mirroring Python `re`, with backtracking limit)
  - `getrandom = "=0.4.4"` (owner token & nonces)
- Dev profile sets `opt-level = 3` for `fancy-regex`, `regex-automata`, and `regex-syntax` so the ~1M-case gate parity test stays fast ([`clients/Cargo.toml:42-51`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/Cargo.toml#L42-L51)).

### `Makefile` CI & Security Gates

[`Makefile:216-339`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/Makefile#L216-L339) runs:
- `ci-lint` (`ruff check`, `ruff format --check`, `cargo fmt --check`, report-only `mypy`).
- `ci-schema` (`tests/test_protocol_spec.py` validating `freefall-protocol.v1.json`).
- `ci-python` (pytest + `coverage --fail-under=80.11` on macOS + `scripts/confirm_recall.py --check`).
- `ci-rust` (`clippy -D warnings` on host AND cross-checked for `x86_64-pc-windows-msvc`, full workspace tests, plus release backtracking timing guard `ci-backtracking`).
- `ci-swift` (forbids bare `@State` due to macOS 27 SDK CLT macro issue, builds and runs Swift tests `--no-parallel`).
- `ci-security` (`gitleaks`, `pip-audit` against pins + hashed locks, `cargo-deny`, `actionlint` + `zizmor`, leak scan, conflict marker check).

---

## 3. Licensing (`LICENSE`) & Reuse Conditions

Source: [`LICENSE:1-21`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/LICENSE#L1-L21)

- **License:** **MIT License**, `Copyright (c) 2026 Freefall contributors`.
- **Exact conditions:** Permission is granted free of charge to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, **provided the copyright notice and permission notice are included in all copies or substantial portions of the Software**. Provided "AS IS" without warranty.
- **Compatibility with OpenFall (Apache-2.0):** MIT is strictly compatible with OpenFall's Apache-2.0 license. Any substantial code adapted or copied verbatim must preserve the MIT copyright/permission notice (and third-party credits such as `aievolutionpl/Voice-control-agent` noted in [`clients/MONOREPO.md:122-126`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/MONOREPO.md#L122-L126) for `clients/windows/src/keys.rs`).
- **Status in OpenFall:** No Freefall implementation code was copied into OpenFall at baseline `e7777ee`; all mechanisms are independently implemented in OpenFall's existing Rust modules.
- **Binary/asset caveat:** Re-evaluate licenses of any future crate/model/asset independently (e.g., `onnx-asr` models, `pywin32`, WiX packaging).

---

## 4. Advertised vs Actually Implemented Features (Parity Audit)

A crucial finding from reading source directly is the **sharp maturity gap between macOS (`app/`) and Windows (`clients/windows/`)** — and a separate minor doc drift inside OpenFall itself.

| Capability | Freefall macOS (`app/`) | Freefall Windows (`clients/windows/`) | Freefall Linux (`clients/linux/`) | OpenFall (`e7777ee`) |
|---|---|---|---|---|
| **GUI / Overlay** | Full native SwiftUI app, popover, command panel, onboarding, drawing overlay (`draw` capability) | **None.** Headless CLI (`freefall-windows`) + `freefall.cmd` Start menu launcher; `draw` marked TODO ([`protocol/README.md:19-21`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/protocol/README.md#L19-L21)) | Headless CLI / AppImage; `draw` TODO | Tauri v2 floating pill (`contentProtected: false`) + click-through overlay (`contentProtected: true`) + settings window |
| **Modes** | `dry-run`, `background`, `guide`, `drive` | `dry-run` (default), `background` (requires `--private APP`), `guide`. **`--mode drive` is explicitly refused** ([`clients/core/src/runner.rs:78-80`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/core/src/runner.rs#L78-L80), TODO awaiting consent UI & real-desktop validation) | `dry-run`, `background` (requires `--private`), `guide`; `drive` refused | Always active live desktop control (with high-risk confirmation gate) |
| **Screen Capture** | `ScreenCaptureKit` full screen or single app | `Windows.Graphics.Capture` + D3D11 staging + WIC JPEG; blackouts for password manager windows ([`clients/windows/README.md:62-64`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/README.md#L62-L64)) | X11 Composite / Wayland ScreenCast portal + PipeWire | Win32 GDI `BitBlt` + RAII guards, resize (`1024px` or `1280px` for Settings), JPEG `Q68`, SoM overlay annotation |
| **Accessibility** | `AX` + `AXObserver` (`AXWatcher.swift`) + `AXFocus.swift` + Apple `VisionOCR.swift` fallback | `IUIAutomation` `ElementFromHandleBuildCache` (11 cached props + 3 optional dialog props; `ValuePattern` NOT cached to protect passwords; no OCR) ([`clients/windows/src/uia.rs:58-92`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/uia.rs#L58-L92)) | AT-SPI over `zbus` (Private mode only) | `UIAutomation` walker for foreground window + Taskbar (`Shell_TrayWnd`), `capture_for_goal` |
| **Input / Execution** | AX patterns + CGEvent + `MenuPath.swift` | Background: UIA patterns (`Invoke`, `Toggle`, `SelectionItem`, `ExpandCollapse`, `ValuePattern.SetValue`, `SetFocus`) + posted messages; Drive (`SendInput` 1 char / 15 ms, `EVENT_TAG`) built & fake-tested but **unreachable via CLI** ([`clients/windows/README.md:67-68`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/README.md#L67-L68)) | Background: AT-SPI actions; Drive: XTest / RemoteDesktop portal | `SendInput` absolute mouse + Unicode typing + hotkeys + safe `open_app`/`open_url` + UIA `FocusBinding` draft verification |
| **Voice / Live Mode** | Push-to-talk, local ONNX STT, Gemini Live / OpenAI Realtime / Qwen Omni | No microphone capture in `freefall-windows` (Python brain supports `--voice` separately) | No voice in `freefall-linux` | `cpal` 16 kHz mono WAV + Groq/OpenAI Whisper / Gemini Flash STT + `GeminiLiveProvider` persistent WebSocket |
| **Owner Token / Egress** | HMAC-SHA256 handshake (`FREEFALL_OWNER_TOKEN`) + disclosure UI | HMAC-SHA256 handshake (`FREEFALL_OWNER_TOKEN`), terminal consent (`--yes` / `client-consent.json`), `--only-named-hosted` ([`clients/windows/README.md:145-190`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/README.md#L145-L190)) | Same via `freefall-client-core` + `~/.freefall/stop` | Direct local process (no separate brain socket); API keys in Windows Credential Manager |
| **Saved Routines** | Implemented | Protocol-capable core, no GUI review UI | Protocol-capable core | Not implemented (only `SiteSearch` deterministic shortcut) |
| **Multi-Monitor** | Display 1 default | Picks monitor with largest share of `--private` target once at startup; full-screen uses display 1 ([`clients/core/src/runner.rs:95-115`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/core/src/runner.rs#L95-L115)) | Same on X11; Wayland picks portal stream | Primary monitor only |
| **Real-World E2E** | 412-run Mac benchmark suite (v0.6.0: 384/412 pass, 1 FD) + 25 hard workflows | CI `windows-latest` runs `tests/e2e_windows.rs` against a minimal Win32 fixture app (`Name`, `Password`, `Button`); **not yet run on real desktop Drive tasks** ([`clients/windows/README.md:83-88`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/README.md#L83-L88)) | Xvfb + GTK/Qt fixture tests; Wayland partial | Unit tests + manual Windows runs (no automated Windows desktop CI harness yet) |

> **OpenFall doc drift noticed during audit:** [`README.md:19`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/README.md#L19) and `README.md:68` still state that **both** `pill` and `overlay` have `WDA_EXCLUDEFROMCAPTURE` (`set_content_protected(true)`), whereas the actual code intentionally sets `"contentProtected": false` on `pill` ([`src-tauri/tauri.conf.json:27`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/tauri.conf.json#L27)) and `"contentProtected": true` only on `overlay` ([`src-tauri/tauri.conf.json:42`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/tauri.conf.json#L42), [`src-tauri/src/lib.rs:1112-1115`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L1112-L1115)) while excluding the pill `HWND` from OpenFall's own capture in `capture_agent_screen` ([`src-tauri/src/lib.rs:163-167`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L163-L167)). Likewise, `AGENTS.md` lists 18 IPC commands, whereas `generate_handler!` currently registers **19** (including `list_provider_models`, [`src-tauri/src/lib.rs:1134-1154`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L1134-L1154)).

---

## 5. Entry Points & Primary Call Paths

### Freefall Entry Points

1. **Python CLI (`freefall` / `python -m freefall.cli`)** — [`src/freefall/cli.py:1857-2447`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/cli.py#L1857-L2447)
   - Subcommands: `run`, `doctor`, `models`, `replay`, `bench`, `serve`, `speech-model`, `mcp`, `notes` (`list`/`add`/`remove`/`clear`).
   - Standalone path: `cli.main()` -> `cmd_run()` -> `Brain.run(task)` -> `Brain._run(task)` -> `Brain._turn()` -> `Brain._dispatch()` -> `act/executor.py`.
   - Server path (used by Swift & Rust clients): `cli.main()` -> `cmd_serve()` -> WebSocket `ws://127.0.0.1:8765/v1/session` -> `server/session.py` (`load_task_modules()` lazily imports the heavy task path **after** emitting `session.created`) -> `SessionBrain` (`server/dispatch.py`) -> `WireGate` -> `WireSink` -> client wire execution.
2. **Windows Rust Client (`freefall-windows`)** — [`clients/windows/src/main.rs:1-3`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/main.rs#L1-L3) -> [`clients/windows/src/lib.rs:64-156`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/windows/src/lib.rs#L64-L156)
   - `main()` -> `runner::cli_args()` -> `run_real()` -> `brain::ensure()` (starts bundled `brain\python\python.exe` with fresh 32-byte `FREEFALL_OWNER_TOKEN` and `--only-named-hosted` if nothing listens) -> `real()` -> `win::init()` (PerMonitorV2 DPI + MTA COM + `CoIncrementMTAUsage`) -> `launch::find_or_open()` (for `--private`) -> `win::backends()` + `win::monitor::Monitor::start()` -> `runner::run_with_output()` -> `Client::start()` / `Client::pump()` ([`clients/core/src/session.rs`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/core/src/session.rs#L1-L300)).
3. **macOS Swift App (`FreefallApp`)** — `app/Sources/FreefallApp/main.swift` -> `AppState.swift` -> spawns bundled brain, performs HMAC owner proof handshake, connects `FreefallClient/ClientSession.swift`.
4. **Linux Rust Client (`freefall-linux`)** — `clients/linux/src/main.rs` -> `runner::run_with_output()` with X11/Wayland backends and `~/.freefall/stop` stop-file watcher.

### OpenFall Entry Points

1. **Tauri v2 Desktop App** — [`src-tauri/src/main.rs`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/main.rs) -> [`src-tauri/src/lib.rs:1050-1161`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L1050-L1161)
   - Initializes `tracing_subscriber`, `SettingsStore`, `SafetyWatchdog`, `VoiceController`, `AppState`, registers global `Ctrl+Space` Push-to-Talk shortcut, configures `overlay` capture protection + click-through, hides `settings` on close, sets up system tray, and exposes **19 IPC commands**: `list_provider_presets`, `list_provider_models`, `get_agent_status`, `get_settings`, `save_settings`, `save_api_key`, `has_api_key`, `delete_api_key`, `test_provider_connection`, `start_task`, `pause_task`, `resume_task`, `stop_task`, `respond_confirmation`, `start_voice_recording`, `stop_voice_recording`, `open_settings_window`, `reset_agent_history`, `resize_pill`.
   - Task execution path: `PillWindow.tsx` -> `invoke("start_task")` -> `reserve_task(&state.task_slot)` -> `AgentOrchestrator::run_task()` -> `run_task_inner()` -> `observe_blocking()` (`WindowsAgentEnv::observe()`) -> `SiteSearch` / `goal_visibly_satisfied` / `VisionProvider::next_action()` -> `LoopDetector` guards -> `check_risk()` / `await_confirmation()` -> `execute_blocking()` (`WindowsAgentEnv::execute()`) -> optional draft resample -> `LoopDetector::observe_transition()`.

---

## 6. Recent Git History Highlights (v0.4.0 → v0.5.0 → v0.6.0)

Source: `git log` and [`docs/release-notes/v0.5.0.md`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/docs/release-notes/v0.5.0.md#L1-L67), [`docs/release-notes/v0.6.0.md`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/docs/release-notes/v0.6.0.md#L1-L73).

| Version | Commit | Key Engineering Changes | Reported Mac Benchmark |
|---|---|---|---|
| **v0.4.0** | `e264420` | Owner token (`9c899c0`), safety gate & Private mode on Linux/Windows (`eaeb070`, `f5e19ab`), local speech helper, Chrome/Windows focus fixes (`b7b32ae`, `b619728`) | 375/412 (91.0%), 3 strict FD |
| **v0.5.0** | `548a009` | **192 files changed (+14,484 / −549):** whole-screen consent UX, **KV-cache prefix stability + compact AX tree diffs** (`diff_element_lines` in `elements.py`, 0% → 42.6% cache hit rate, paired cost $0.0208 → $0.0119, −42.8%), HTTP/2 reuse, Live Pause epoch-counter FSM, 25-case hard multi-app stress suite (`tests/e2e_macos/hard/`), `done_state` navigation/save checks, `type_chunks` / `repeat_resend_same_window` | 380/412 (92.2% raw, 93.6% non-harness), **1 strict FD** (−67% vs v0.4.0), median 10.5s, 7.15 calls/task |
| **v0.6.0** | `fa158a3` | **Optional sticky model escalation** (`brain/escalation.py`: GPT-6.1 Terra default → Claude Sonnet 5.6, 52% vs 50% on hard workflows at 39% lower cost and 28% lower latency), **4-provider native tool-call batching** (`providers/planner_tools.py`), **10s confirm timeout** (up from 3s), macOS `AXWatcher.swift` (`AXObserver`) + `AXFocus.swift` + Apple `VisionOCR.swift` + `MenuPath.swift`, semantic waits (`wait_for`/`wait_gone`), menu/save verification, browser AX deduplication & parent context, focus-change replanning during keystrokes, PR video-evidence policy | 384/412 (93.2% raw, 93.7% non-harness), **1 strict FD** (real-820: 85/100) |

> **Key takeaway for OpenFall:** Freefall's jump from 25.5% (30 FD) in v0.3.1 to 93.2% (1 FD) in v0.6.0 came **not** from replacing the vision model, but from: (1) deterministic post-action readback & `done_state` verification, (2) AX-tree diffing & stable KV-cache prefixes, (3) strict separation between unverified actions and safe retries, and (4) event-driven settling + focus verification.
