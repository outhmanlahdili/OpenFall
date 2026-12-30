---
name: Bug report
about: Report a bug, crash, grounding failure, or safety issue (non-security)
title: '[Bug]: '
labels: ['bug']
assignees: []
---

> **Security notice:** If you found a security vulnerability (API key leak, confirmation bypass, injection flaw, etc.), please do **not** open a public issue. Follow the responsible disclosure process in [SECURITY.md](../../SECURITY.md).

## Summary
A clear, concise description of what happened.

## Steps to Reproduce
1. Select provider/model preset: `...`
2. Open target app: `...`
3. Enter or speak command: `...`
4. Observe: `...`

## Expected Behavior
What you expected OpenFall to do.

## Actual Behavior
What actually happened (wrong click coordinates, missed UIA element, pill/overlay glitch, crash, stalled loop, etc.).

## Environment
- **OpenFall Version / Commit:** (e.g. `0.1.0` or git SHA)
- **Windows Version & Build:** (e.g. Windows 11 24H2, build 26100)
- **Display Setup:** (resolution, DPI scaling e.g. 125% / 150%, single or multi-monitor)
- **Provider / Model Preset:** (e.g. Gemini 2.5 Flash, OpenRouter Free, Ollama `qwen2.5vl:7b`)
- **STT Engine (if voice-related):** (e.g. Groq `whisper-large-v3-turbo`)
- **Target Application:** (name & version)

## Safety & Overlay Behavior
- Did double-`Esc` abort work if needed? `Yes / No / N/A`
- Did the overlay/pill appear inside captured screenshots? `Yes / No / Unknown`

## Logs & Screenshots
Paste relevant logs or attach screenshots/recordings.

> **Important:** Redact any API keys, tokens, passwords, or personal information visible in screenshots or logs before uploading.
