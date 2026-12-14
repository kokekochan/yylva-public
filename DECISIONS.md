# Decisions

## ADR-0001: Rust native core and QML presentation

- Status: accepted
- Date: 2026-12-12

### Context

The legacy implementation mixed orchestration, persistence and presentation in QML with a Python daemon. The product must run independently on multiple machines, preserve user work and be maintainable by humans and coding agents.

### Decision

Use Rust for the core, daemon, CLI, TUI, orchestration, providers and persistence. Keep QML as a first-class graphical client with presentation-only logic. Use an OpenCode adapter as a transitional execution backend and native provider/runtime adapters as the long-term path.

### Consequences

- The CLI and daemon work without QML, Qt or Python.
- QML and CLI share one versioned RPC contract.
- OpenCode-specific types remain inside the adapter.
- The existing QML application is refactored, not rewritten in another GUI toolkit.

## ADR-0002: Repository independence

- Status: accepted
- Date: 2026-12-12

### Decision

`yylva_` has its own Git repository and CI. Personal dotfiles only pin installations and personal preferences. Both computers are equal clients; neither is authoritative.

### Consequences

- No source checkout inside `my-epic`.
- No hardcoded personal paths or hostnames.
- Migration from the legacy application is versioned, backed up and reversible.

## ADR-0003: Assembly only with benchmark evidence

- Status: accepted
- Date: 2026-12-12

### Decision

Safe Rust is the default. Handwritten assembly or SIMD is allowed only for isolated hot paths with a scalar fallback, runtime CPU feature detection, differential tests and a reproducible benchmark.

## ADR-0004 Protocol versioning

**Proposed on 14 December 2026. Owner decision pending.**

The last recorded production daemon used v4. The integration checkpoints
reached v9 and SQLite schema 5. The [matched v10 candidate](docs/protocol-v10.md)
removes the proxy and keeps schema 5. The owner approved those changes
separately. Rust clients require an exact protocol match. Package the
daemon, clients, desktop and discovery data together.

### Proposal for the next release train

- An optional, additive operation may retain the existing protocol number
  only if old clients keep working and new clients explicitly check the
  capability before use. An absent capability means unavailable. Test a new
  client against an old server and the reverse.
- Removing or renaming an operation, changing a required field, changing
  meaning, widening a permission or changing default effects requires a
  compatibility review. Breaking changes require a new version. Combine
  related breaking changes in one version on a coordinated integration
  branch and ship matching binaries together.
- Add request, response, denial and replay fixtures even for additive work.
  Keep all historical fixtures. Verify the current version in discovery,
  health, RPC, CLI smoke and release smoke.
- Version SQLite independently. Test upgrade, failed migration rollback and
  rejection by an older reader before a production cutover.

This proposal changes no rule. Until the owner adopts it and updates
`AGENTS.md`, every public protocol change still requires a bump and fixtures.
There is no retroactive renumbering of v4 through v10.
