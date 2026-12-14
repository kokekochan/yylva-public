# Architecture

## Status

This document describes the protocol 10 candidate. The [roadmap](ROADMAP.md)
lists delivered work and open checks. See [testing](TESTING.md) for
the distinction between isolated verification and live results.

## Product shape

yylva_ is an independent native AI-agent suite. The repository is the sole source of truth. Personal dotfiles may install releases and hold preferences, but never contain a competing application source tree.

Clients:

- `yylva` — command-line client for runs, review, usage, attention, automation, diagnostics, installation and migration.
- `yylva-d` — persistent daemon and authoritative execution state.
- `yylva-tui` — ratatui terminal client sharing `yylva-client` with the CLI.
- QML desktop application and integrated Agents view.

## Dependency direction

```text
QML / CLI / TUI
      │ versioned JSON-RPC + authenticated loopback HTTP
      ▼
Core domain, protocol and state machines
      │
      ▼
Traits: ExecutionBackend, UsageSource, GitBackend, Clock, SecretStore
      │
      ▼
OpenCode / native runtime / Git / SQLite / filesystem
```

The core does not import QML, Quickshell, OpenCode response types or provider-specific data shapes.

## Workspace

- `yylva-core`: protocol v10, domain types, task-graph validation, execution/usage/Git/clock/secret traits, runtime paths and health/doctor types.
- `yylva-client`: shared authenticated daemon discovery and JSON transport.
- `yylva-daemon`: HTTP/JSON-RPC API, run/review/usage/automation state machines, SQLite persistence, OpenCode adapter, scheduler and recovery.
- `yylva-git`: isolated worktrees, normalized diff parsing, exact-tree integration, apply/revert with path validation.
- `yylva-usage`: native file/HTTP sources, legacy QML projection, aggregation and single-flight collection support.
- `yylva-runtime`: native OpenAI-compatible and Anthropic agent runtime behind `ExecutionBackend`.
- `yylva-opencode`: transitional OpenCode client with deny-first permission policy.
- `yylva-cli`: CLI and migration/install tooling.
- `yylva-tui`: keyboard-driven terminal client.
- `yylva-diagnostics`: redacted, allowlisted diagnostic export.
- `xtask`: format, lint, test, build, E2E, boundary and install-profile gates.

## Transport and security

- Local transport: authenticated loopback HTTP with a mode-0600 runtime file containing port, PID and a random bearer token. The shared `yylva-client` handles protocol negotiation, redirects-disabled HTTP and token handling for CLI/TUI.
- Protocol: v10, with historical fixtures under `tests/fixtures/`. The daemon exposes authenticated run, review, attention, usage, automation, JSON-RPC, diagnostics and device endpoints.
- JSON-RPC methods and automation actions share one dispatcher; mutating automation requests are journaled with idempotency keys.
- Remote devices require HTTPS or loopback HTTP. Plaintext non-loopback HTTP is available only through an explicit per-device migration flag. Credentials are moved to a mode-0600 `SecretStore` file and referenced from `devices.json` by `credentialRef`.
- SSH remains the preferred future remote transport for a remote loopback daemon; the current daemon-to-daemon device path is HTTPS with secret references.
- The adapter owns OpenCode paths and methods. Clients send closed session actions and tagged operations. The [v10 guide](docs/protocol-v10.md) covers request IDs and replacement routes.
- Device IDs bind to the transport and base URL in the existing devices table. The binding outlives removal. Rotate credentials at the same endpoint or choose a new ID. Session writes check the owner before dispatch. Offline messages require a matching device tag.
- A lifetime lock prevents competing daemon instances from replacing each other's runtime discovery. Runtime/state directories are mode 0700 and runtime/database files are mode 0600 on Unix.
- No fixed port, username, hostname or home directory.

## Ratchet bridge

The v9 bridge remains read-only in v10. It exposes five authenticated GET routes under `/v1/ratchet`.
The daemon translates status, runs, runs/{id}, runs/{id}/events and decisions
into scoped POST reads against Rozenregen’s separate remote listener.
The gateway operation names and payloads are fixed by the Rust adapter.
No generic action forwarding, redirects, write scopes or shared database
are required. The adapter checks event ordering and run identity, bounds
response size and returns local errors without raw upstream error bodies.
Ratchet owns the observed runs. Yylva_ continues scheduling only its own runs.

## Persistence

SQLite runs in WAL mode. Schema 5 adds project and handoff data to the
v4 run, task, worktree, review, usage and event tables. Startup migrates
v2, v3 and v4 in one transaction. Unsupported schema versions are refused.

Journaled writes reserve an intent before an external effect. When
available, the receipt and local projection commit together. A lost
receipt is ambiguous. The daemon refuses to repeat an uncertain effect.
The review engine can reconcile an exact checkout on retry using Git
objects and a private index. The scheduler records a task attempt before
preparing its worktree and stops on incomplete dispatch. Local-only
transitions have their own transactional and revision checks. See the
[threat model](docs/security/threat-model.md) for the limits.

## Execution state

The daemon is the sole scheduler and state owner. Clients render view models and submit revisioned commands. Approval is an atomic transition. Delayed callbacks are rejected using run, generation, task, attempt, phase and session identity.

The run engine owns:

- plan, pair, team and boost modes;
- task-graph validation and atomic plan approval;
- dependency-aware scheduling and isolated worktrees;
- exact dependency integration before dependent tasks start;
- execution and independent verification sessions;
- retry/failure transitions, pause/resume/cancel, synthesis and recovery;
- attention items and the run event journal.

QML's old `Orchestrator.js` state machine and `active-run.json` are removed. The orchestrator panel now renders daemon runs and submits commands only.

## Execution backends

`ExecutionBackend` and `UsageSource` are the independence boundaries:

- `OpenCodeBackend`: transitional OpenCode adapter with read-only Plan permissions and explicit run/session operations.
- `CodexBackend`: optional [one-approval execution](docs/codex-goals.md) through a subscription-backed app server in an isolated profile.
- `NativeRuntime`: OpenAI-compatible chat-completions and Anthropic messages adapters with durable local sessions, read-only Plan/verifier tools, worktree-scoped file tools and opt-in shell execution.
- External usage collectors: read-only file/directory compatibility sources. Native HTTP sources use environment-referenced tokens and HTTPS by default.

OpenCode is optional: `YYLVA_BACKEND=native` selects the native runtime. Provider credentials are never serialized into run records.

## Git isolation and verification

Mutating runs bind to a device, workspace, repository root, branch, HEAD and dirty-state snapshot. Worker changes are isolated in worktrees. Dependency and review integration operate on temporary worktrees and normalized `a/`/`b/` patch prefixes, independent of user Git prefix configuration.

Required checks run against an exact integrated tree hash. Applying changes is a separate user action, rejects a dirty workspace or stale base tree, never stages the user's index, and is idempotent and undoable.

## Usage and review

Usage collection is daemon-owned. Sources are independent, time-bounded and single-flight. Failed probes preserve last-known-good data, mark it stale and classify retry/auth behavior. Legacy Agents records are a compatibility projection; sync aggregation uses device-sum/account-max semantics and excludes account-private data.

Review is a daemon state machine with exact integrated diffs, comments, scoped fix tasks, approval/status transitions, apply/decline and undo.

## Performance

Rust is the default implementation. Handwritten assembly or SIMD is allowed only in isolated modules with a scalar fallback, runtime CPU feature detection, differential tests and benchmark evidence. Measured baselines and methodology live in `PERFORMANCE.md`; failure coverage lives in `FAILURE-MATRIX.md`.
