## Summary
Describe what this PR changes and why.

## Related Issues
Closes #

## Type of Change
- [ ] Bug fix
- [ ] New feature
- [ ] Safety / security improvement
- [ ] Performance / latency optimization
- [ ] Refactor (no behavior change)
- [ ] Documentation / benchmarks
- [ ] CI / release workflow

## Testing & Verification
Describe how you tested this change on Windows (target apps, DPI scaling, provider preset, etc.).

- [ ] `pnpm build` passes locally
- [ ] `cargo test --manifest-path src-tauri/Cargo.toml` passes locally
- [ ] `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` passes locally
- [ ] Manually verified on Windows 10/11 (if UI, capture, input, UIA, audio, or safety changed)

## Safety & Privacy Checklist
- [ ] No API keys, tokens, or secrets are logged, printed, or committed
- [ ] Overlay and pill windows remain excluded from screen capture (`WDA_EXCLUDEFROMCAPTURE` / `set_content_protected(true)`)
- [ ] Double-`Esc` abort, mouse takeover pause, high-risk confirmation, and sensitive window blocklist still work as expected (or N/A)
- [ ] Documentation updated (`README.md`, `docs/`, `CHANGELOG.md`) if user-facing behavior changed

## Screenshots / Screen Recording
Attach screenshots or a short recording for UI, overlay, or grounding changes (redact any sensitive info).
