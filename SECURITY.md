# Security Policy

OpenFall is a **computer-use agent** that can observe your screen, read accessibility trees, and inject mouse and keyboard input. Because desktop automation carries real security and safety risks, we treat security as a first-class engineering requirement.

---

## Supported Versions

| Version | Supported |
| :--- | :--- |
| `0.1.x` | Yes (active development) |
| `< 0.1.0` | No |

---

## Computer-Use Threat Model

Users and contributors should understand the core risks of autonomous desktop control:

1. **Unintended or Runaway Actions**
   - A vision/VLM model may hallucinate coordinates, click the wrong button, misinterpret a dialog, or loop rapidly when UI state changes unexpectedly.
2. **Indirect Prompt Injection via Screen Content**
   - Malicious text displayed inside a web page, email, chat message, PDF, or document can instruct a model to perform unauthorized actions (e.g., opening a terminal, exfiltrating files, clicking destructive buttons, or typing into unintended fields).
3. **API Key & Credential Exposure**
   - Hardcoding, logging, or storing BYOK API keys in plaintext configuration files exposes user billing accounts and provider quotas.
4. **Sensitive Screen & Audio Leakage**
   - Screenshots captured during a task and Push-to-Talk audio clips are sent to whichever BYOK provider you configure. Password managers, banking portals, private chats, or 2FA codes visible on screen could be transmitted to third-party APIs if unguarded.
5. **Self-Capture Feedback Loops**
   - If the agent's own floating command pill or click-ripple overlay appears inside screenshots, the model can confuse its own UI for target app elements.
6. **Destructive Actions & Privilege Escalation**
   - Automated input could delete files, run destructive shell commands, submit payments, send irreversible emails/messages, or interact with elevated (Administrator) prompts if left unconfirmed.

---

## Built-In Mitigations

OpenFall ships with layered, local-first safeguards designed to keep the human in control:

| Mitigation | How It Protects You |
| :--- | :--- |
| **Windows Credential Manager (`keyring`)** | BYOK API keys (Gemini, OpenRouter, Groq, custom endpoints) are stored securely in the OS credential vault — never in plaintext JSON config files, logs, or telemetry. |
| **Capture-Excluded Overlay (`WDA_EXCLUDEFROMCAPTURE`)** | Both the floating `pill` and click-through `overlay` windows set `contentProtected: true` / `WDA_EXCLUDEFROMCAPTURE`, preventing the agent from capturing or clicking its own chrome. |
| **Double-`Esc` Emergency Abort** | Pressing `Esc` twice quickly triggers the global watchdog to immediately halt the agent loop and stop injecting actions. |
| **Physical Mouse-Move Takeover Detection** | Distinguishes injected cursor input from physical human mouse movement; moving your mouse during a run pauses the agent so you immediately regain control. |
| **High-Risk Action Confirmation Gate** | Actions targeting destructive operations (file deletion, dangerous terminal commands, checkout/payment flows, sending messages/emails, password inputs) pause and require explicit user confirmation before executing. |
| **Sensitive Window Blocklist** | Blocks automated inspection/interaction with known sensitive applications (e.g., password managers, credential dialogs, banking windows) to prevent accidental exposure or manipulation. |
| **Zero Telemetry & Local-First Design** | OpenFall collects no analytics, crash dumps, or usage telemetry. Screenshots and audio are transmitted strictly to the BYOK provider/endpoint you explicitly configure (or stay 100% offline with Ollama / LM Studio). |
| **Secret-Safe Logging** | Code and CI reviews enforce that API keys, tokens, and authorization headers are never printed or logged. |

---

## Recommendations for Users

- **Prefer local models for sensitive work:** Use **Ollama** or **LM Studio** when working with private documents, credentials, or internal dashboards.
- **Run as a standard user:** Do not run OpenFall as Administrator unless you explicitly understand the blast radius.
- **Use scoped API keys:** Create dedicated API keys with spending limits or free-tier quotas for desktop automation.
- **Keep your hand near `Esc`:** Always monitor high-risk or multi-step tasks and double-tap `Esc` or move the mouse if anything looks unexpected.
- **Treat untrusted screens with caution:** Avoid letting cloud-connected agents read unknown emails, suspicious websites, or untrusted documents unattended.
- **Verify installers:** Download Windows `.exe` (NSIS) / `.msi` binaries only from the official GitHub Releases page.

---

## Responsible Vulnerability Disclosure

If you discover a security vulnerability in OpenFall — such as a confirmation-gate bypass, sensitive-window blocklist bypass, API key leak, credential storage flaw, or overlay self-capture regression — **please do NOT open a public GitHub issue.**

### How to Report

1. Open a private report via **GitHub Security Advisories** (`Security` tab → `Report a vulnerability`) on this repository.
2. Include:
   - Affected OpenFall version / commit SHA
   - Windows version, DPI/monitor setup, and active provider preset
   - Clear reproduction steps or proof-of-concept (with **no real API keys or personal data**)
   - Potential impact and any suggested remediation

### Response Targets

- **Acknowledgment:** Within 72 hours
- **Initial Triage & Severity Assessment:** Within 7 days
- **Fix & Coordinated Disclosure:** We will work with you to ship a patch before public disclosure, and credit reporters in the advisory and `CHANGELOG.md` if desired.
