# 06 — Provider Architecture: Freefall v0.6.0 vs OpenFall

> **Baseline commits verified:**
> - Freefall: [`fa158a33c32015ba89e0bc81e23e38678ca09824`](https://github.com/walidboulanouar/freefall/tree/fa158a33c32015ba89e0bc81e23e38678ca09824) (v0.6.0, 2026-12-30)
> - OpenFall: [`e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9`](https://github.com/outhmanlahdili/OpenFall/tree/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9)
> - **Provenance note:** All line counts, byte sizes, and code behaviors below are directly measured from source. Any Freefall benchmark numbers cited from its commit messages or `BENCHMARKS.md` are explicitly labeled as upstream-reported and were not independently re-run here. Token figures are clearly labeled as estimates.

---

## 1. Executive Summary

Freefall and OpenFall share the same core design philosophy—BYOK, zero vendor SDKs, strict credential scrubbing, and multi-provider adapters—but solve different deployment constraints:

- **Freefall (`src/freefall/providers/`, `src/freefall/decide/`)** is a streaming, multi-vendor Python brain (17 provider modules, 13 decider modules) built around **incremental line-command streaming**, **explicit KV-cache optimization (v0.5.0)**, **optional dual-model escalation (v0.6.0)**, and a **pluggable `Decider` lane** for fast out-of-band judgments (`risk`, `step_done`, `needs_replan`, `page_loading`, `sheet_opening`, `agent_acting`).
- **OpenFall (`src-tauri/src/providers/`)** is a compact, single-process Rust/Tauri v2 desktop engine (5 files, 3,445 lines total) built around a **single typed `VisionProvider` contract returning one `AgentAction` per turn**, prioritizing Windows-native Credential Manager BYOK, free-tier quota conservation (`GeminiLiveProvider` persistent session + automatic `gemini-2.5-flash` cooldown fallback), strict URL/header key safety, and lightweight JSON validation for weak/free models.

| Dimension | Freefall v0.6.0 | OpenFall (`e7777ee`) |
|---|---|---|
| Provider modules | 17 files in `src/freefall/providers/` | 5 files in `src-tauri/src/providers/` (`mod.rs`, `gemini.rs`, `gemini_live.rs`, `openai_compat.rs`, `prompts.rs`) |
| HTTP client / pooling | `httpx.AsyncClient` pooled per `(base_url, event_loop)`, 120s keepalive, optional HTTP/2, proactive `warm()` HEAD probe | Fresh `reqwest::Client` per provider instance (and per `fetch_provider_models` call), `redirect::Policy::none()`, 10s connect / 60s request timeout |
| Response mode | Streaming SSE / WebSocket yielding text `Delta`s executed line-by-line during generation (`StreamGuard`) | Unary REST JSON (non-streaming) for Gemini Native & OpenAI-compat; bidirectional WS for Gemini Live returning one `AgentAction` per turn |
| Action representation | Free-text line grammar (optional `planner_tools` `act_batch`/`finish` wrapper for reasoning models) | Strict 15-variant tagged `AgentAction` enum (`type` + validated args); mirrored 1:1 in Gemini Live `functionDeclarations` |
| Auxiliary decision lane | Separate `Decider` protocol (`local`, `openai`, `gemini-decision`, `structured`, `jev`, `liquid`, `nemotron`, `split`) | None (local deterministic `LoopDetector`, `goal_visibly_satisfied`, `site_search`, and `is_high_risk_action`) |
| KV / prompt caching | Explicit `prompt_cache_key`, Anthropic `cache_control` breakpoints, prefix-stable `date_line()`, AX diff anchoring (`AX_REANCHOR_TURNS = 6`) | Not implemented on REST (`contents`/`messages` rebuilt single-turn every step); implicit server-side state only inside `GeminiLiveProvider` persistent WS session |
| Retry / fallback | Single turn-level blip retry (`BLIP_STATUS`, `BLIP_MAX_WAIT_S = 5.0`), thinking-rejection drop-and-retry, OpenRouter mandatory-reasoning retry, optional `Escalation` model switching | Up to 3 HTTP attempts with exponential backoff (`500ms * 2^attempt`, server `Retry-After`/`RetryInfo` capped at 5s), quota-body short-circuit, Live→Flash 60s cooldown fallback, orchestrator retries up to 2 recoverable parse/execution errors |
| Credential protection | `freefall.redact` pattern + env scrubbing (64 KB scan), `winacl.py` DACL verification for Codex binary, no SDKs | `keyring` v3 (`windows-native`), `HeaderValue::set_sensitive(true)`, `.without_url()`, HTTPS enforcement (HTTP localhost-only with key), `[REDACTED]` `Debug` impls, `redact_secret()` |

---

## 2. Source Inventory

### 2.1 Freefall Provider & Decide Modules (`fa158a3`)

Measured file sizes directly from the Freefall v0.6.0 checkout:

| File | Lines | Bytes | Responsibility |
|---|---:|---:|---|
| [`src/freefall/providers/__init__.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/__init__.py) | 79 | 3,203 | Lazy `VENDORS` registry (19 aliases), `spec_problem()`, `get_provider()` |
| [`src/freefall/providers/base.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/base.py) | 235 | 8,926 | `Provider` protocol, `Delta`, `StreamTiming`, `ProviderError`, `prompt_cache_key()`, `blip_delay()`, `next_step()`, `unreadable_reply()` |
| [`src/freefall/providers/_http.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/_http.py) | 357 | 14,405 | Loop-scoped pooled `httpx.AsyncClient`, `warm()`, `sse_json()`, background `finish_later()` drain, `_safe_error_text()`, `timeout_for()` |
| [`src/freefall/providers/gemini.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/gemini.py) | 325 | 14,317 | Gemini `streamGenerateContent?alt=sse`, `supports_temperature()`, `default_thinking()`, `output_budget()`, 41×26 patch-cliff nudge |
| [`src/freefall/providers/gemini_live.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/gemini_live.py) | 784 | 32,827 | Persistent `BidiGenerateContent` WS, <=1 fps frame cap, `contextWindowCompression`, `sessionResumption`, barge-in, `goAway` rotation |
| [`src/freefall/providers/gemini_computer_use.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/gemini_computer_use.py) | 597 | 24,530 | Native `computerUse` tool (`ENVIRONMENT_DESKTOP`), 0–999 denormalization, `safety_decision` mapping |
| [`src/freefall/providers/openai_compatible.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/openai_compatible.py) | 231 | 9,606 | Chat Completions SSE (`ollama`, `lmstudio`, `vllm`, generic), `OLLAMA_THINK_OFF`, Kimi `temperature: 1` quirk, `prompt_cache_key` |
| [`src/freefall/providers/openai_responses.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/openai_responses.py) | 207 | 9,451 | OpenAI `/responses` SSE, `store: False`, `prompt_cache_key`, `planner_tools` support |
| [`src/freefall/providers/openai_realtime.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/openai_realtime.py) | 126 | 4,753 | OpenAI `/realtime` WS (one explicit turn per socket, 24 kHz PCM16LE) |
| [`src/freefall/providers/openrouter.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/openrouter.py) | 137 | 6,028 | OpenRouter subclass: `reasoning: {enabled: false}` + mandatory-reasoning retry, route-aware cache headers (`openai/` vs `anthropic/`), `usage.cost` |
| [`src/freefall/providers/anthropic.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/anthropic.py) | 191 | 8,684 | Anthropic `/messages` SSE, `MAX_CACHE_BREAKPOINTS = 4`, `THINKING_HEADROOM = 2048` for Claude 5+ |
| [`src/freefall/providers/deepseek.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/deepseek.py) | 38 | 1,470 | Forces `coordinate_space = NORM1000` and `thinking: {type: "disabled"}` |
| [`src/freefall/providers/vercel.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/vercel.py) | 141 | 5,766 | Vercel AI Gateway Chat Completions + tool-call-to-line conversion |
| [`src/freefall/providers/planner_tools.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/planner_tools.py) | 101 | 3,369 | Native batch tool wrapper (`act_batch`, `finish`), `Batch`/`Finish` string subclasses |
| [`src/freefall/providers/chatgpt.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/chatgpt.py) | 1,502 | 64,546 | Codex CLI app-server over stdio (JSON-RPC, locked-down read-only sandbox, single `freefall_commands` tool) |
| [`src/freefall/providers/winacl.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/winacl.py) | 308 | 12,134 | Windows `advapi32` DACL/owner trust verifier for Codex binary (fails closed on NULL DACL or unknown ACE) |
| [`src/freefall/providers/fake.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/fake.py) | 147 | 6,309 | Scripted offline test provider |

`src/freefall/decide/` adds the typed judgment layer (`Question` kinds: `predicate`, `choice`, `score` -> `Answer`):
- [`decide/__init__.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/decide/__init__.py) (registry: `local`, `openai`, `gemini-decision`, `structured`, `jev`, `liquid`, `nemotron`, `split`, `fake`)
- [`decide/base.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/decide/base.py) (260 lines): `MalformedDecision` (fail-closed refusal/bad payload), `http_refusal()`, 8 standard question builders (`addressed_to_agent`, `target`, `step_done`, `risk`, `page_loading`, `sheet_opening`, `agent_acting`, `needs_replan`), and `lines_that_ran_text()` secret-scrubbing.
- [`decide/openai_decisions.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/decide/openai_decisions.py) (74 lines): `POST /decisions` (`gpt-6-luna` only)
- [`decide/gemini_decisions.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/decide/gemini_decisions.py) (189 lines): `POST /v1beta/decisions` (`gemini-decision-2` / `gemini-decision-1`, `noul` mapped to `predicate`, input-only billing)
- [`decide/structured.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/decide/structured.py) (140 lines): Portable JSON wrapper over any `Provider` + strict answer validator (`validate`, `answers`)
- [`decide/split.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/decide/split.py) (54 lines): Concurrent fan-out routing `step_done` to one decider and all other questions to another (`asyncio.gather`)
- [`decide/local.py`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/decide/local.py) (501 lines): Offline zero-latency conservative heuristics
- Optional third-party adapters: `jev.py` (124 lines), `liquid.py` (264 lines), `nemotron.py` (60 lines).

### 2.2 OpenFall Provider Modules (`e7777ee`)

| File | Lines | Bytes | Responsibility |
|---|---:|---:|---|
| [`src-tauri/src/providers/mod.rs`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/mod.rs) | 709 | 26,735 | `VisionProvider` trait, `ModelRequest`, `build_provider()`, `http_failure()`, `retry_delay()`, `failure_advice()`, `default_presets()` (6 presets), live model-list parsers (`OpenRouter`, `Gemini`, `Ollama`, `OpenAI`) |
| [`src-tauri/src/providers/gemini.rs`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/gemini.rs) | 315 | 10,888 | `GeminiNativeProvider` (`:generateContent`, `temperature: 0.0`, `responseMimeType: "application/json"`, skips `thought: true` parts, catches `MAX_TOKENS` thinking truncation) |
| [`src-tauri/src/providers/gemini_live.rs`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/gemini_live.rs) | 1,551 | 61,315 | `GeminiLiveProvider` & `GeminiLiveConfig` (`BidiGenerateContent` WS, `AUDIO` + `outputAudioTranscription`, 15 `functionDeclarations`, `drain_stale_frames`, in-session nudge, 60s Flash cooldown fallback) |
| [`src-tauri/src/providers/openai_compat.rs`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/openai_compat.rs) | 383 | 14,282 | `OpenAiCompatProvider` (`/chat/completions`, `temperature: 0.1`, `max_tokens: 2048`, HTTP-200 inline error check, refusal/reasoning extraction, 1×1 PNG vision probe) |
| [`src-tauri/src/providers/prompts.rs`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/prompts.rs) | 487 | 22,402 | `SYSTEM_PROMPT`, `build_user_prompt()`, `build_live_user_prompt()`, `parse_action_json()`, `strip_think_blocks()`, `validate_action()` |

---

## 3. Diagrams

### 3.1 Model Request Lifecycle

Comparing Freefall's streamed command lifecycle (with optional `planner_tools` batching and `StreamGuard` deduplication) against OpenFall's single-action lifecycle in [`orchestrator.rs`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/agent/orchestrator.rs#L365-L450).

```mermaid
sequenceDiagram
    participant Loop as "Agent Loop (orchestrator.rs / loop.py)"
    participant Env as "Screen + UIA Observer"
    participant Guard as "Policy / Pre-check"
    participant Prov as "VisionProvider / Provider"
    participant API as "Remote or Local LLM API"

    Loop->>Env: "observe() (capture JPEG + UIA tree)"
    Env-->>Loop: "ObservedScreen (width, height, elements, title)"
    Loop->>Guard: "Check local shortcuts / goal_visibly_satisfied / site_search"
    alt "Locally satisfied (0 model tokens)"
        Guard-->>Loop: "Immediate AgentAction::Done or OpenUrl"
    else "Requires model inference"
        Loop->>Prov: "next_action(ModelRequest) / stream(messages, images, tools)"
        Prov->>API: "POST JSON / SSE or WS clientContent / toolResponse"
        alt "HTTP 429 / 5xx / transient socket error"
            API-->>Prov: "Error + optional Retry-After / RetryInfo"
            Prov->>Prov: "Check quota exhaustion; sleep <= 5s backoff"
            Prov->>API: "Retry (OpenFall: max 3; Freefall: 1 turn blip retry)"
        else "HTTP 400 thinking / mandatory reasoning (Freefall)"
            API-->>Prov: "HTTP 400"
            Prov->>API: "Retry once without thinkingConfig or with effort=low"
        end
        API-->>Prov: "JSON text, SSE deltas, or WS functionCall"
        Prov->>Prov: "Parse, redact secrets, strip think blocks, validate bounds"
        Prov-->>Loop: "Typed AgentAction (OpenFall) or StreamGuard Delta lines (Freefall)"
        Loop->>Loop: "LoopDetector + risk gate + execute + post-action observe"
    end
```

### 3.2 Provider Orchestration (OpenFall with Key Redaction & Fallbacks)

Covering OpenFall's exact runtime routing from [`lib.rs`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L764-L862), [`providers/mod.rs`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/mod.rs#L75-L105), [`gemini_live.rs`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/gemini_live.rs#L1124-L1220), [`gemini.rs`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/gemini.rs#L83-L133), and [`openai_compat.rs`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/openai_compat.rs#L112-L162).

```mermaid
flowchart TD
    UI["Settings / Pill IPC (start_task, test_provider_connection)"] --> KV["KeyVault (Windows Credential Manager)"]
    KV --> GOB["get_or_build_provider() in lib.rs"]
    GOB -->|"preset=gemini-live or model contains live"| CACHE["AppState.live_provider Mutex Cache"]
    CACHE -->|"base, model, uses_key() match"| LIVE["GeminiLiveProvider (BidiGenerateContent WS)"]
    CACHE -->|"miss or key deleted/rotated"| LIVE
    GOB -->|"kind=gemini_native (REST)"| GEM["GeminiNativeProvider (:generateContent)"]
    GOB -->|"kind=openai_compatible"| OAI["OpenAiCompatProvider (/chat/completions)"]

    OAI --> OR["OpenRouter (openrouter.ai/api/v1)"]
    OAI --> OL["Ollama Local (localhost:11434/v1, no key)"]
    OAI --> CU["Custom Endpoint (LM Studio, vLLM, HTTPS enforced)"]

    LIVE -->|"quota_until active or is_quota_error()"| COOLDOWN["60s Cooldown -> Fallback GeminiNativeProvider (gemini-2.5-flash)"]
    LIVE -->|"Empty turn or unparseable text"| NUDGE["1x In-Session Text Nudge -> If still invalid, Flash Fallback"]
    LIVE -->|"Socket drop / stale drain"| RECONN["Close & Reconnect WS (connect_and_setup)"]
    LIVE -->|"end_task(aborted)"| DROP["Drop WS if aborted or turns_used at least 1"]

    GEM --> RETRY["HTTP Retry Loop (MAX_ATTEMPTS=3, backoff 0.5s/1s/2s, server delay max 5s)"]
    OAI --> RETRY
    COOLDOWN --> RETRY
    RETRY -->|"is_quota_exhausted_body() or delay over 5s"| FAILFAST["Fail Fast (no blind retry, surface cooldown seconds)"]

    LIVE -.->|"redact_secret() + redacted_websocket_url()"| LOG["Safe Error & Tracing Output"]
    GEM -.->|"x-goog-api-key + set_sensitive(true) + without_url()"| LOG
    OAI -.->|"Bearer set_sensitive(true) + without_url() + HTTP-200 inline err"| LOG
    LIVE --> ACT["parse_tool_call_to_action() / validate_action()"]
    GEM --> ACT
    OAI --> ACT
    ACT --> ORCH["AgentOrchestrator (max 2 recoverable parse/exec retries)"]
```

---

## 4. Deep-Dive Technical Comparison

### 4.1 Streaming & KV Caching (Freefall v0.5.0 / v0.6.0)

In v0.5.0 ([`548a009`](https://github.com/walidboulanouar/freefall/commit/548a00995765f6f5c8c3d8b6a3b9ddf98026ba88)), Freefall engineered four interlocking KV-cache optimizations across its provider and brain layers:

1. **Opaque Cache Routing Key:** [`prompt_cache_key()`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/base.py#L48-L58) generates a deterministic SHA-256 digest (`ff-<32 hex chars>`, zero PII) tied to the session seed via `set_cache_key()`.
   - Sent on OpenAI Responses ([`openai_responses.py:49, 62`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/openai_responses.py#L49))
   - Sent on OpenRouter `openai/*` routes ([`openrouter.py:90-91`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/openrouter.py#L90-L91))
   - Separated for the escalation model via `f"{seed}:escalation:{name}"` ([`loop.py:2737-2740`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/loop.py#L2737-L2740)) so primary and escalated turns do not thrash cache shards.
2. **Anthropic Ephemeral Cache Breakpoints:** [`anthropic.py:22-80`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/anthropic.py#L22-L80) attaches `{"type": "ephemeral"}` (`MAX_CACHE_BREAKPOINTS = 4`) to the `system` block and penultimate `user` turn. Mirrored for OpenRouter `anthropic/*` routes in [`openrouter.py:37-64`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/openrouter.py#L37-L64).
3. **Byte-Stable Prompt Prefix:** [`prompt.py:414-460`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/prompt.py#L414-L460) isolates volatile per-minute timestamps (`now_line()`) and frame timestamps (`Frame captured at t=...`) at the *end* of the user prompt, putting `Task`, `date_line()` (date-only, no HH:MM), `app_notes`, and `Screenshot` dims first.
4. **AX-Tree Diff Anchoring:** [`elements.py:54-55`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/elements.py#L54-L55) and [`elements.py:237-265`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/elements.py#L237-L265) reuse the anchor turn as a 4-message conversation `[system, anchor_user, anchor_assistant, diff_user]` in [`loop.py:9596-9603`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/loop.py#L9596-L9603), re-anchoring every `AX_REANCHOR_TURNS = 6` turns or when diff ratio >= `AX_DIFF_MAX_RATIO = 0.65`.
5. **Cache Accounting:** `StreamTiming` records `cached_tokens`, `cache_creation_tokens`, and provider-billed `cost_usd` directly from `usageMetadata.cachedContentTokenCount` (Gemini), `usage.cache_read_input_tokens` (Anthropic), `usage.input_tokens_details.cached_tokens` (Responses), and `usage.prompt_tokens_details.cached_tokens` / `usage.cost` (OpenAI-compat/OpenRouter).

*Upstream-reported impact (not independently verified):* Freefall commit `548a009` reports that in its paired 16-case benchmark, cached cost per task fell 42.8% and median time dropped from 12.2 s to 11.6 s.

**Gap in OpenFall:** Neither `GeminiNativeProvider` nor `OpenAiCompatProvider` emits `prompt_cache_key`, `cache_control`, or any `usage` token/cache telemetry. Even `SYSTEM_PROMPT` hits are unmeasured because `extract_gemini_text` and `extract_openai_message_content` discard `usageMetadata` / `usage` entirely. Because OpenFall sends a single-turn payload every step (`contents` len = 1, `messages` len = 2), multi-turn AX diff caching cannot even trigger without restructuring the request.

### 4.2 Streaming & `StreamGuard` vs Unary Turn Execution

Freefall streams SSE chunks and executes each newline-terminated command *while the model is still writing* via [`StreamGuard`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/stream_guard.py#L31-L127). If a transport retries or reconnects and replays text with `Delta(text, offset, attempt)`, `StreamGuard` drops duplicates, reorders gaps (up to `MAX_PENDING = 256`), and halts (`diverged`) if a retry contradicts lines already dispatched.

OpenFall executes **strictly one `AgentAction` per turn**, waiting for the full HTTP response (or WS `toolCall` / `turnComplete`). That trade-off is deliberate and actually **better suited to OpenFall's target hardware and safety model**:
- No partial mid-stream clicks before risk-checking the full action.
- Zero risk of half-executed multi-command batches after a stale target.
- Simpler recovery (`orchestrator.rs:444-456` retries up to 2 parse errors cleanly without having dispatched partial actions).
- **Real latency gap:** Non-streaming `reqwest::Response::json()` gives no TTFT telemetry and no early abort on runaway generation (e.g., reasoning models burning 2,048 tokens before `finish_reason: "length"`).

### 4.3 Gemini Live Comparison (`gemini_live.rs` vs `gemini_live.py`)

Both projects implement `BidiGenerateContent` over WebSocket, but with markedly different lifecycle strategies:

| Feature | Freefall `gemini_live.py` | OpenFall `gemini_live.rs` |
|---|---|---|
| Auth transport | HTTP header `x-goog-api-key` ([L260](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/gemini_live.py#L260)) | Query param `?key=...` ([L449-L460](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/gemini_live.rs#L449-L460)) — redacted in logs, but weaker than header auth if proxy logs URLs |
| Default model | `gemini-4-live` | `gemini-live-1` |
| `contextWindowCompression` | Enabled (`slidingWindow`, configurable trigger/target tokens) | **Not configured** — relies on `MAX_REUSED_TURNS = 25` reset |
| `sessionResumption` & `goAway` | Enabled (2-hour TTL handle, proactive socket rotation on `goAway`) | **Not implemented** — resets socket between tasks and on error |
| Automatic VAD | Configurable (`disable_automatic_vad = False` default) | Always disabled (`disabled: true`) to prevent spurious empty `turnComplete` drops |
| Image transport on typed turns | Inline in `clientContent` (`inlineData`); notes 0/4 vs 4/4 pointing accuracy improvement with inline vs `realtimeInput.video` ([L718-L726](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/gemini_live.py#L718-L726)) | **Split mode:** First turn uses `clientContent.inlineData`; subsequent turns with `pending_tool_call` send `realtimeInput.video` + `toolResponse` ([L605-L613](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/gemini_live.rs#L605-L613))! |
| `toolCall` extraction | Does not parse `toolCall` inside `receive_turn()` (relies on text/transcription) | Parses all 3 wire locations (`/toolCall/functionCalls`, `/serverContent/toolCall/functionCalls`, `/serverContent/modelTurn/parts[].functionCall`) and enforces single tool call ([L699-L725](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/gemini_live.rs#L699-L725)) |
| Quota fallback | Raises `ProviderError` | Automatic 60s cooldown fallback to `GeminiNativeProvider("gemini-2.5-flash")` ([L1151-L1155](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/gemini_live.rs#L1151-L1155)) |
| `test_connection()` | Not separated | Uses WS `Ping`/`Pong` probe without burning tokens or advancing turn state ([L1176-L1218](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/gemini_live.rs#L1176-L1218)) |

**Critical OpenFall finding:** Freefall's `gemini_live.py:718-726` documents an empirical bug on Gemini Live models where screenshots sent via `realtimeInput.video` are *not deterministically ordered* against the turn prompt (0/4 pointing accuracy vs 4/4 inline). OpenFall's `desktop_turn()` ([`gemini_live.rs:605-613`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/gemini_live.rs#L605-L613)) sends Turn 1 inline, **but sends Turn 2+ via `realtimeInput.video` right before `toolResponse`**. That can cause Turn 2+ actions to ground against an older or un-ordered frame on Live models. Also, switching `websocket_url` to header auth (`x-goog-api-key`, if supported by `tokio-tungstenite` request headers) eliminates putting the key in the handshake URL altogether.

### 4.4 Model Quirks, Capability Detection & Thinking Budgets

Freefall encodes substantial hard-won model compatibility logic that OpenFall currently lacks:

- **Thinking token budgets & headroom:**
  - Freefall [`gemini.py:53-73`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/gemini.py#L53-L73): Disables/minimizes thinking per version (`thinkingBudget: 0` on 2.x Flash, `thinkingLevel: minimal` on 3.0–3.7 Flash, `thinkingLevel: low` on 3.8 Flash & Gemini 4). Adds `THINKING_HEADROOM = 2048` to `maxOutputTokens` whenever thinking may run ([L107-L117](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/gemini.py#L107-L117)), and retries once without `thinkingConfig` if HTTP 400 rejects it.
  - Freefall [`openrouter.py:29-31, 80-115`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/openrouter.py#L80-L115): Sends `reasoning: {enabled: false}` by default; auto-switches to `{effort: "low", exclude: true}` + `REASONING_HEADROOM = 2048` if HTTP 400 reports `"reasoning is mandatory"`.
  - Freefall [`openai_compatible.py:22`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/openai_compatible.py#L22): Sends `{"reasoning_effort": "none", "think": False}` for Ollama.
  - Freefall [`deepseek.py:32`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/deepseek.py#L32): Forces `thinking: {"type": "disabled"}`.
  - **OpenFall gap:** `gemini.rs` omits `thinkingConfig` and omits `maxOutputTokens` entirely (so 2.5 Flash thinks freely by default, adding latency and consuming free-tier token budgets). `openai_compat.rs` hardcodes `max_tokens: 2048` with no `reasoning`/`think` suppression flags — free reasoning models like Nemotron/Qwen3/DeepSeek-R1 waste seconds thinking and occasionally hit `finish_reason: "length"` before emitting JSON (which OpenFall handles post-hoc in [`openai_compat.rs:217-228`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/openai_compat.rs#L217-L228) rather than preventing).
- **Gemini `temperature` deprecation & Kimi `temperature: 1`:** Freefall drops `temperature` on Gemini 3.5+ Flash and Gemini 4 ([`gemini.py:39-50`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/gemini.py#L39-L50)) and forces `temperature: 1` on `kimi-*` ([`openai_compatible.py:25-29`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/openai_compatible.py#L25-L29)). OpenFall hardcodes `temperature: 0.0` (Gemini) and `0.1` (OpenAI-compat).
- **Gemini 3.5/3.6 41×26 patch-grid cliff:** Freefall [`gemini.py:126-160`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/gemini.py#L126-L160) nudges 1.535–1.575 aspect-ratio frames (e.g., 1280×832 → 1280×840) to prevent a `-3.7%` Y coordinate shift. (Mostly affects notched 16:10 displays; standard 16:9 1024×576 frames are unaffected.)
- **Dynamic vision capability detection:** OpenFall *excels* at runtime probing — [`openai_compat.rs:353-381`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/openai_compat.rs#L353-L381) sends a 1×1 PNG during `test_connection()` so text-only models fail immediately in Settings, and [`providers/mod.rs:296-420`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/mod.rs#L296-L420) filters OpenRouter `input_modalities` / `modality`, Gemini `supportedGenerationMethods`, and Ollama model tags heuristically.
- **Note on Ollama local timeout:** Freefall uses `LOCAL_TIMEOUT = 300s` ([`_http.py:25-33`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/_http.py#L25-L33)) because CPU/small-GPU vision prefill can exceed 60s; OpenFall hardcodes `REQUEST_TIMEOUT_SECS = 60` even for `localhost`.

### 4.5 Retries, Rate Limits, Escalation & Fallbacks

- **OpenFall's HTTP retry discipline is already strong:** [`retry_delay()`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/mod.rs#L196-L224) honors both `Retry-After` headers and Gemini's `google.rpc.RetryInfo.retryDelay` body field, refuses to retry before the server deadline, refuses to sleep > 5s (preventing frozen desktop control), and short-circuits permanent quota errors via `is_quota_exhausted_body()`.
- **HTTP-200 error envelope handling:** OpenFall checks `extract_inline_error()` on OpenAI-compat 200 OK JSON bodies ([`openai_compat.rs:169-181`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/providers/openai_compat.rs#L169-L181)) to catch OpenRouter proxy errors cleanly.
- **Freefall's v0.6.0 Escalation (`brain/escalation.py`):** Opt-in secondary stronger model (`MAX_REQUESTS = 5`, `MAX_CONSECUTIVE = 3`, `MIDPOINT_TURN = 6`). Triggered by `refused >= 2`, `repeat`, `ineffective >= 2`, `still >= 4`, or midpoint review. Uses a separate provider instance and separate KV-cache key.
- **Freefall's `Decider` split (`decide/split.py`):** Routes `step_done` to a specialized verification model while routing `risk`/`needs_replan`/act-or-wait to another.
  - **OpenFall recommendation:** Do **not** adopt a mandatory second `Decider` API call — it doubles request count against 20 RPD free-tier quotas, adds a second privacy boundary (sending screenshots to two vendors), and introduces extra latency. Instead, **consider optional user-configured fallback/escalation** only when the primary provider hits quota (`429`) or repeated stalls, reusing OpenFall's existing `GeminiLiveProvider -> GeminiNativeProvider` cooldown pattern.

### 4.6 Latency & Connection Reuse

- **Freefall** keeps persistent pooled `httpx.AsyncClient` instances per `(base_url, event_loop)` with `KEEPALIVE_S = 120.0`, optional HTTP/2 (`find_spec("h2")`), proactive `warm()` HEAD probe (skipping loopback), and background `finish_later()` body draining (`DRAIN_S = 1.0`) so SSE sockets return cleanly to the pool ([`_http.py:44-169`](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/providers/_http.py#L44-L169)).
- **OpenFall** caches only `GeminiLiveProvider` inside `AppState.live_provider` ([`lib.rs:61, 788-799`](https://github.com/outhmanlahdili/OpenFall/blob/e7777ee28d8e887e6d962fbfbdfaa221ad1c56f9/src-tauri/src/lib.rs#L61)). Every `start_task` on `gemini-flash`, `openrouter-free`, `ollama-local`, or `custom-openai` calls `build_provider()`, allocating a **brand-new `reqwest::Client` (fresh TLS connection pool + DNS lookup)** on every task, and `fetch_provider_models()` builds yet another throwaway client every time the model picker opens. Within a single multi-step task, `reqwest::Client` does reuse keepalive connections.
- **Note on Freefall `BENCHMARKS.md`:** Freefall's speed tables (`speed-baseline.json`, etc.) explicitly disclose `"kind": "simulator"`, `"model": "stub"`, `"stub_delay_ms": 1200`. Its only real-model table (`BENCHMARKS.md:9-15`, 9 scored tasks × 3 runs = 27–30 runs) shows `openai:gpt-6-luna` (87% success, 100% safety, 3.8 s median) and `openrouter:anthropic/claude-haiku-5.5` (87% success, 100% safety, 3.4 s median) outperforming `openrouter:google/gemini-3.1-flash-lite` (67% success, 66% safety, 4.3 s median). Upstream-reported, not reproduced here.

---

## 5. Actionable Recommendations for OpenFall

Ordered by ROI, zero new dependencies required:

| Priority | Change | File(s) | Why |
|---|---|---|---|
| **P0** | Keep `GeminiLiveProvider` images deterministic on Turn 2+ (evaluate sending `inlineData` or verifying frame ordering on `gemini-live-1` before assuming `realtimeInput.video` is aligned) | `src-tauri/src/providers/gemini_live.rs` | Freefall empirically documented 0/4 vs 4/4 pointing accuracy when using `realtimeInput.video` on typed turns |
| **P1** | Share one `reqwest::Client` in `AppState` (rebuilt only on config change) for REST providers and `fetch_provider_models` | `src-tauri/src/lib.rs`, `src-tauri/src/providers/mod.rs` | Eliminates per-task TLS/DNS handshake cost and reduces allocation |
| **P1** | Add per-model `thinkingConfig` suppression (with 1× HTTP-400 strip-and-retry) on `GeminiNativeProvider` and Ollama `think: false` / `reasoning_effort: "none"` on `OpenAiCompatProvider` | `gemini.rs`, `openai_compat.rs` | Lowers step latency and stops free reasoning models from burning `max_tokens` before emitting JSON |
| **P1** | Capture optional token/cache usage telemetry (`input_tokens`, `output_tokens`, `cached_tokens`) from Gemini `usageMetadata` and OpenAI-compat `usage` | `gemini.rs`, `openai_compat.rs`, `agent/orchestrator.rs` | Makes prompt-compression and KV-cache gains measurable instead of guessed |
| **P2** | Raise local-loopback request timeout (e.g., 180s–300s when `is_local_host(&url)` is true) | `openai_compat.rs`, `gemini.rs` | Prevents false timeouts on CPU/small-GPU Ollama vision prefill |
| **P2** | Add optional `prompt_cache_key` (SHA-256 opaque ID, no PII) and OpenAI-compat `reasoning: {enabled: false}` retry on OpenRouter when 400 `"reasoning is mandatory"` | `openai_compat.rs`, `mod.rs` | Captures KV-cache savings on OpenRouter/OpenAI routes with near-zero code |
| **P2** | Attempt `x-goog-api-key` WS handshake header on `GeminiLiveProvider` (replacing `?key=` query param if accepted by `generativelanguage.googleapis.com`) | `gemini_live.rs` | Hardens key hygiene against proxy/TLS inspection URL logging |
| **P3** | Add optional `fallback_provider_id` in Settings for automatic failover on quota exhaustion (not mandatory dual-model `Decider`) | `mod.rs`, `storage/mod.rs`, `lib.rs` | Generalizes Live→Flash cooldown fallback to all BYOK presets without doubling RPD spend |
| **Keep** | Single `VisionProvider` trait returning 1 validated `AgentAction`, `KeyVault`, `set_sensitive`, `.without_url()`, 1×1 PNG vision probe, quota short-circuit, `end_task()` cleanup | All `src-tauri/src/providers/*` | Proven, safe, minimal, ideal for free-tier BYOK |
