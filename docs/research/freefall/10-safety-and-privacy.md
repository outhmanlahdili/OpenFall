# Safety, privacy and failure behavior

| Boundary | Implementation and limitation |
|---|---|
| Local authorization | OpenFall risk classifier and confirmation waiter remain authoritative; provider suggestions or visible app text do not authorize sensitive activity. Gemini Live now explicitly hands sensitive prompts back to the user. |
| Input destination | Pre-dispatch checks compare the observed window/monitor geometry and corresponding live editor. Combined Enter additionally compares actual UIA object identity. This narrows but cannot eliminate OS-level focus races between a check and input delivery. |
| Passwords | UIA password-value reads remain blocked; known-restricted/unreadable fields cannot provide positive proof for combined Enter. Unknown-target draft fallback specifically rejects positive password, disabled, read-only, or recognized non-editor evidence. Never treat missing text as a successful write. |
| Logs and history | Generated draft text no longer appears verbatim in the typed-action trace or retry hint; an informed approval still shows the proposed action. User goals, visible screen contents, and other labels still require privacy controls. |
| User control | Existing double Escape and mouse takeover are preserved. A post-typing failure does not authorize another typing attempt. Do not substitute Enter, a click on Send, or a coordinate guess as an automatic fallback. |
| Tests | Deterministic cases use synthetic strings and a mock provider. No real messages sent, no live model credentials or charges, no private screenshots used for the benchmark. |

Reference models: [Freefall readback](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/src/freefall/brain/readback.py#L1-L32) and [its typed-text log boundary](https://github.com/walidboulanouar/freefall/blob/fa158a33c32015ba89e0bc81e23e38678ca09824/clients/core/src/typed.rs#L1-L19). Neither module itself grants permission. The Windows UIA client distinguishes password-state and value-read properties. No credential manager data, app permissions or provider settings were reset.
