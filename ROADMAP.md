# Roadmap

## Current review · 14 December 2026

This source preview includes the [protocol 10](docs/protocol-v10.md)
candidate and schema 5. Changes include subscription-first
[chat setup](docs/chat-profiles.md), guided planning, provider identity
and [usage advice](docs/usage-advisor.md).
The latest recorded production check used protocol 4. A green build
alone does not authorize an install or a release.

The milestones below describe the earlier product roadmap.

## M1 — Foundation and first vertical slice

- [x] Independent repository with extracted, sanitized legacy history.
- [x] Rust workspace and crate boundaries.
- [x] `yylva-core` protocol/domain types.
- [x] `yylva-d` loopback daemon with token authentication and SQLite WAL.
- [x] `yylva doctor` and `yylva status`.
- [x] CI end-to-end test: CLI → daemon → SQLite health.
- [x] Confirm CI on GitHub-hosted x86-64 Linux (`48992065733`, commit `2f72244`, including E2E).
- [x] Add `xtask` for consistent verify/build/test commands.
- [x] Add development/production install profiles and receipts.
- [x] Add `yylva install --with-gui`, development isolation, and production migration/rollback commands.

## M2 — Sessions and chat

- [x] Initial OpenCode adapter with a deny-first Plan permission policy.
- [x] Create a read-only Plan session and send an idempotent queued prompt (mock-server test).
- [x] Persist the resulting Plan run and expose it through `yylva run plan` (mock-backend test).
- [x] Session listing, continuation and native inbox.
- [x] Model/effort discovery and selection.
- [x] Shared CLI/QML sessions and per-session drafts.
- [x] QML component split and `YylvaClient.qml`.

## M3 — Plan, Orchestrate and Teamwork

- [x] Strict read-only Plan enforcement (OpenCode permissions and native read-only tools).
- [x] Separate plan/execute/review/verify/synthesis sessions.
- [x] Atomic Teamwork approval and task-graph validation.
- [x] Worktree isolation, dependency-integrated scheduling, checks and recovery.
- [x] Attention model, actionable API and QML notifications.

## M4 — Professional review and Agents

- [x] Dirty-repository snapshots and exact integrated tree hashes.
- [x] Diff, comments, scoped fixes, apply/decline/undo.
- [x] Agents host adapters, daemon settings, native file/HTTP sources and single-flight collectors.
- [x] Launcher focus/restore and monochrome provider icons.
- [x] Theme tokens: Yylva Green default, System option.

## M5 — Migration and hardening

- [x] Installer/uninstaller staging and migration dry-run/rollback.
- [x] Main-PC migration command with backups, device import, permission cleanup, service/icon/desktop rewiring.
- [x] Full failure matrix, performance baselines and diagnostics export.
- [x] Main-PC migration rehearsal and readiness gate.
- [x] Rollback manifest allowlisting, secret migration reporting and allowlisted staging.

## M6 — Parallel product development

- [x] CLI/TUI/GUI run, review, attention, usage and automation surfaces.
- [x] Remote devices with HTTPS/secret-store hardening and bounded offline fallbacks.
- [x] Native usage collection, aggregation and legacy Agents compatibility projection.
- [x] Versioned automation API and JSON-RPC dispatcher.
- [x] Progressive removal of QML business logic: daemon-owned run scheduler, usage collection path and no QML credential transport.

## M7 — Independence and maturity

- [x] Native agent runtime behind `ExecutionBackend`.
- [x] Native OpenAI-compatible and Anthropic provider adapters.
- [x] Native provider/usage integrations and environment-referenced secrets.
- [x] OpenCode and external collectors optional.
- [x] Reproducible full-payload release workflow, owner gate, artifact smoke test and dependency policy.
- [x] Security hardening: TLS by default, secret redaction, read-only native Plan, scoped tools, diagnostics canaries.

## Remaining operational gates

- Review and integrate the draft stack, then verify the combined checkout
  and confirm a successful scheduled fuzz run.
- Review long-session memory growth and repeat the [Linux measurements](PERFORMANCE.md)
  on the intended machine.
- Check keyboard focus, assistive technology, tray launch, the green rim
  and image paste with the [matched desktop build](apps/desktop/README.md).
- Record the [owner trials](tools/verify-live/README.md) for native inference,
  remote transport and the complete OpenCode team workflow. Only run
  trials authorized by the owner.

## Earlier desktop evidence

The v10 launchers, desktop, terminal and server still need separate
live verification on the intended machine.
