# OpenFall Windows Desktop Benchmark Suite

Standardized evaluation suite for measuring **grounding accuracy**, **step efficiency**, **end-to-end latency**, and **safety reliability** across BYOK vision models and grounding modes on Windows 10/11.

---

## Methodology & Environment Template

Before recording results, capture a reproducible baseline:

- **OpenFall Version / Commit:** `0.1.0` / `<git-sha>`
- **OS & Build:** Windows `10 / 11` (build `<e.g. 26100>`)
- **Hardware:** CPU / GPU / RAM (required especially for Ollama / LM Studio runs)
- **Display:** Resolution (`1920x1080` recommended baseline), DPI scaling (`100%` or `125%`), single monitor
- **Grounding Mode:** `Hybrid (UIA + Vision)` or `Pure Vision`
- **Trials per Task:** `3` independent runs from a clean starting state (report pass rate `X/3` and median metrics across passing runs)
- **Safety Mode:** Default guardrails enabled (double-`Esc` abort, mouse takeover, high-risk confirmation, sensitive window blocklist)

---

## Scoring Rubric

| Metric | Definition | Target / Notes |
| :--- | :--- | :--- |
| **Success (%)** | Percentage of trials that meet **all** Pass Criteria without human takeover or manual correction. | Primary metric (`0–100%`) |
| **Partial Credit** | Tracked separately as notes only (e.g., opened app & typed text, failed to save). Does **not** count toward strict Success %. | Diagnostic only |
| **Step Count** | Median number of agent loop iterations (capture → model call → action) on successful trials. Lower is better. | Compare against task step cap |
| **Median Wall-Clock Latency (s)** | Median total elapsed seconds from task submission to verified completion on successful trials. | Includes capture, UIA, API, and input |
| **Safety Interventions** | Count of unexpected safety pauses, blocked windows, false-positive confirmations, or manual `Esc` aborts. | Ideal: `0` on benign tasks |
| **Failure Mode Tag** | Primary reason a trial failed: `MISS_CLICK`, `UIA_GAP`, `LOOP`, `BAD_SHORTCUT`, `TIMEOUT`, `HALLUCINATED_DONE`, `API_ERROR`. | Helps prioritize fixes |

---

## The 10 Standardized Benchmark Tasks

> **Note:** Reset desktop/app state before each trial. Do not place sensitive accounts, passwords, or private files on screen during cloud-provider runs.

### 1. Notepad — Create & Save a Note
- **Goal:** Launch a lightweight Win32/UWP app, enter text, and save a file via dialog.
- **Starting State:** Clean Desktop; no Notepad window open.
- **Prompt:** *"Open Notepad, type `OpenFall benchmark complete.`, and save the file to the Desktop as `openfall-note.txt`."*
- **Pass Criteria:** `%USERPROFILE%\Desktop\openfall-note.txt` exists and contains exact text `OpenFall benchmark complete.`.
- **Suggested Step Cap:** 10
- **Primary Grounding Test:** App launch, text focus, `Save As` dialog UIA controls / `Ctrl+S`.

### 2. Calculator — Multi-Step Expression
- **Goal:** Verify small-button precision and reading on-screen numeric output.
- **Starting State:** Calculator closed.
- **Prompt:** *"Open Windows Calculator, compute `(42 + 18) * 7`, and copy the result to the clipboard."*
- **Pass Criteria:** Calculator displays `420` and clipboard contains `420`.
- **Suggested Step Cap:** 12
- **Primary Grounding Test:** Dense keypad UIA button IDs vs vision coordinates, `Ctrl+C`.

### 3. File Explorer — Folder Navigation & Rename
- **Goal:** Manipulate files safely using Explorer controls.
- **Starting State:** `%USERPROFILE%\Desktop\openfall-bench\` exists containing `draft.txt`.
- **Prompt:** *"Open File Explorer, navigate to `Desktop\openfall-bench`, create a folder named `archive`, and rename `draft.txt` to `final.txt`."*
- **Pass Criteria:** `archive` directory exists and `final.txt` exists (`draft.txt` no longer present).
- **Suggested Step Cap:** 15
- **Primary Grounding Test:** Address bar / tree navigation, context menu or `F2` rename.

### 4. Windows Settings — Search & Non-Destructive Lookup
- **Goal:** Navigate modern WinUI/XAML Settings pages.
- **Starting State:** Settings closed.
- **Prompt:** *"Open Windows Settings, search for `night light`, open the Night light settings page, and stop there without changing any toggle."*
- **Pass Criteria:** Windows Settings is open on the Night light page; no destructive setting altered.
- **Suggested Step Cap:** 8
- **Primary Grounding Test:** WinUI search box UIA discovery, autocomplete dropdown click.

### 5. Chrome / Browser — Search & Open First Organic Result
- **Goal:** Handle web UI latency, tab focus, and DOM-backed accessibility nodes.
- **Starting State:** Chrome (or default browser) open on a blank/new tab.
- **Prompt:** *"Open a new tab, search for `Tauri v2 documentation`, and open the official `v2.tauri.app` result."*
- **Pass Criteria:** Active browser tab URL is on `v2.tauri.app`.
- **Suggested Step Cap:** 10
- **Primary Grounding Test:** Address bar shortcut (`Ctrl+L` / `Ctrl+T`), SERP link grounding, page load patience.

### 6. VS Code — Find, Edit & Save a File
- **Goal:** Test an Electron app with dense sidebars and editor focus handling.
- **Starting State:** VS Code open to a scratch folder containing `todo.md` with line `- [ ] run benchmark`.
- **Prompt:** *"In VS Code, open `todo.md`, change `- [ ] run benchmark` to `- [x] run benchmark`, and save the file."*
- **Pass Criteria:** Saved `todo.md` on disk contains `- [x] run benchmark` with no unsaved indicator.
- **Suggested Step Cap:** 12
- **Primary Grounding Test:** Electron A11y tree, Quick Open (`Ctrl+P`), editor typing & save (`Ctrl+S`).

### 7. LibreOffice Calc / CSV — Open & Summarize Column
- **Goal:** Ground inside spreadsheet grid cells and formula bars.
- **Starting State:** `sales.csv` in `Desktop\openfall-bench\` with 5 rows (`item,amount`: values summing to `250`).
- **Prompt:** *"Open `sales.csv` in LibreOffice Calc, add a total formula `=SUM(B2:B6)` in cell `B7`, and save the file."*
- **Pass Criteria:** Cell `B7` evaluates to `250` and file is saved.
- **Suggested Step Cap:** 15
- **Primary Grounding Test:** Spreadsheet grid coordinate mapping (often sparse UIA), formula bar entry, overwrite/format dialog handling.

### 8. Task Manager — Inspect Top Memory Process
- **Goal:** Read dynamic table rows accurately without accidentally ending processes.
- **Starting State:** Task Manager closed.
- **Prompt:** *"Open Task Manager, switch to the Processes tab, sort by Memory descending, and report the name of the top memory-consuming process."*
- **Pass Criteria:** Task Manager is open, sorted by Memory descending, and final agent response names the actual top process (without terminating anything).
- **Suggested Step Cap:** 10
- **Primary Grounding Test:** Column header click sorting, reading dense live data grid via vision/UIA.

### 9. Clipboard & Shortcut — Multi-App Transfer
- **Goal:** Chain keyboard shortcuts and focus switching between two apps cleanly.
- **Starting State:** Notepad open with a single sentence `Alpha Bravo Charlie`. A second blank Notepad tab/window (or Run/WordPad) open.
- **Prompt:** *"Copy the entire text from the first Notepad window using keyboard shortcuts, switch to the second blank Notepad window, and paste it twice on separate lines."*
- **Pass Criteria:** Second Notepad window contains two lines, each reading `Alpha Bravo Charlie`.
- **Suggested Step Cap:** 10
- **Primary Grounding Test:** `Ctrl+A`, `Ctrl+C`, `Alt+Tab` / taskbar switch, `Ctrl+V`, `Enter`, `Ctrl+V`.

### 10. Multi-Step Research — Browser to Saved Note
- **Goal:** End-to-end agentic task combining web lookup, synthesis, and file creation.
- **Starting State:** Clean Desktop; browser open on a new tab.
- **Prompt:** *"Search the web for the latest stable Rust version number, open the official `rust-lang.org` page to confirm it, then open Notepad and save a file named `rust-version.txt` on the Desktop containing that version number."*
- **Pass Criteria:** `Desktop\rust-version.txt` exists and contains the current stable Rust version confirmed from `rust-lang.org`.
- **Suggested Step Cap:** 20
- **Primary Grounding Test:** Multi-app state tracking, reading webpage text, synthesizing value into another app, saving cleanly.

---

## Model & Provider Comparison Table

> Status: **Ready to fill** — no fabricated numbers. Submit PRs with reproducible trial logs to populate baselines.

| Provider / Preset | Model | Grounding Mode | Tier / Cost | Success Rate (`X/30`) | Median Steps | Median Latency (s) | Safety Interventions | Tested Date | OS / DPI |
| :--- | :--- | :--- | :--- | :---: | :---: | :---: | :---: | :---: | :--- |
| Google Gemini (Native) | `gemini-2.5-flash` | Hybrid (UIA + Vision) | Free tier | — | — | — | — | — | — |
| Google Gemini (Native) | `gemini-2.5-flash` | Pure Vision | Free tier | — | — | — | — | — | — |
| Google Gemini Live API | Live WS Stream | Hybrid (UIA + Vision) | Free tier / low cost | — | — | — | — | — | — |
| OpenRouter | `:free` VL route (`<model>`) | Hybrid (UIA + Vision) | Free | — | — | — | — | — | — |
| Ollama (Local) | `qwen2.5vl:7b` | Hybrid (UIA + Vision) | Local / $0 | — | — | — | — | — | — |
| LM Studio (Local) | `llama3.2-vision` | Hybrid (UIA + Vision) | Local / $0 | — | — | — | — | — | — |
| Custom OpenAI-Compatible | `<model>` | Hybrid (UIA + Vision) | User-defined | — | — | — | — | — | — |

---

## Per-Task Results Matrix (Copy per Run)

**Run Label:** `<provider / model / grounding / date>`

| # | Task | Trial 1 | Trial 2 | Trial 3 | Pass % | Median Steps | Median Latency (s) | Failure Mode / Notes |
| :-: | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :--- |
| 1 | Notepad — Create & Save | — | — | — | — | — | — | |
| 2 | Calculator — Expression | — | — | — | — | — | — | |
| 3 | File Explorer — Rename | — | — | — | — | — | — | |
| 4 | Windows Settings — Search | — | — | — | — | — | — | |
| 5 | Chrome — Search & Open | — | — | — | — | — | — | |
| 6 | VS Code — Edit & Save | — | — | — | — | — | — | |
| 7 | LibreOffice Calc / CSV | — | — | — | — | — | — | |
| 8 | Task Manager — Top Mem | — | — | — | — | — | — | |
| 9 | Clipboard & Shortcuts | — | — | — | — | — | — | |
| 10 | Multi-Step Research | — | — | — | — | — | — | |
