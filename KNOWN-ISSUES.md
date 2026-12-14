# Known issues

- The Rust workspace compiles, passes clippy/unit tests/build, and passes the CLI → daemon → SQLite E2E test locally and in CI. Foundation run: `48992065733`; Plan-slice run: `48992776831`.
- The `feat/roadmap-complete` branch adds protocol v4, schema v4, daemon-owned orchestration/review/usage, CLI/TUI parity surfaces, native runtime adapters, diagnostics and release/installer hardening. Its automated gates are `cargo xtask verify`, `tests/e2e/install-profile.sh`, `cargo deny check` and the release artifact smoke test.
- OpenCode and native runtime adapters are mock-tested. Real provider inference, usage endpoints, remote devices and native cancellation must be exercised with owner-approved credentials/network before production use.
- The advanced OpenCode compatibility proxy remains for operations that do not yet have first-class daemon endpoints. Core orchestration, credentials, review and usage no longer depend on it.
- SSH-first remote daemon transport is not implemented yet. Remote device transport requires HTTPS (or loopback HTTP); plaintext non-loopback HTTP is an explicit migration opt-in.
- The TUI covers runs, attention, usage, sessions, approval/pause/resume/cancel. Review and detailed diagnostics remain CLI/desktop surfaces.
- `apps/desktop` and `apps/agents` are the production QML payload staged by `tools/install-profile`; do not deploy them by hand. The Agents view keeps a legacy file-collector fallback only when the daemon does not advertise the `usage` capability.
- The legacy Python runtime is not part of the product or installer.
- This source preview does not include signed release packages or a release publishing workflow.
