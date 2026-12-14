# Changelog

## [Unreleased]

This private candidate uses protocol 10 and SQLite schema 5. Keep the
clients and daemon together. Review the [upgrade notes](docs/protocol-v10.md)
before changing a profile.

### Added

- Start a fresh chat from **ᛉ**. Choose a recent project and answer
  optional planning questions in the desktop. The terminal opens with
  the same repo prompt and a mint Algiz among the trees.
- [Choose a default connection](docs/chat-profiles.md) for new local
  chats. Use a configured service or a compatible gateway, optionally
  with a private key and a reviewed project `AGENTS.md`.
- Read the provider, model and region together, including models offered
  through Amazon Bedrock. Desktop controls and tray marks follow the
  selected theme. Mint is the default and System uses the host accent.
- Check reported account limits and resets, compare routes and
  [analyze usage locally](docs/usage-advisor.md). Draft a question for
  an agent without sending it automatically.
- Open the [terminal](docs/terminal.md) from the green Algiz or type
  `yylva`. Paste images, resume chats and see waiting work in the title.
- Follow a run from Inbox through its plan, task graph, worktrees,
  checks and review in the terminal or [Qt desktop](apps/desktop/README.md).
  Filter changed files, inspect numbered diffs, leave comments and
  separately confirm approval, apply and exact undo.
- Try [a full local run](docs/first-ten-minutes.md) without a provider
  account. The disposable project exercises the real daemon and Git.
- Use [Codex goals](docs/codex-goals.md) with one execution approval per
  reviewed plan. OpenCode and the optional native runtime remain available.
- List and clone GitHub projects through `gh`. Stage selected files in
  the Git panel. The separate publish actions can commit all changes,
  push a branch and open or reuse a pull request.
- Inspect [Ratchet](README.md#rozenregen-and-ratchet) status, runs, events
  and pending decisions through an optional read-only bridge.
- Rebuild a [Linux candidate](tools/release/README.md) twice with independent
  paths. Check the archive, file list, hashes and CycloneDX 1.6 inventory.
  The [owner kit](tools/verify-live/README.md) keeps live trials separate.

### Changed

- The desktop and Agents share one daemon client. Both use square controls,
  a monospace type scale and keyboard commands. The Algiz and window rims
  stay green across system themes. Gemini stays in the model chooser.
- Native transcripts share unchanged messages across snapshots. The
  daemon reuses a read-only health connection. Median peak RSS fell
  from 113.2 to 54.6 MiB in the [recorded Linux workload](PERFORMANCE.md).
  Memory use for indefinitely growing sessions remains open.

### Fixed

- Home selects a local read-only Plan. Code keeps the selected project
  directory. Mutating runs require a Git project.
- Daemon help, version and invalid arguments exit before service startup.
- Lost write receipts and daemon interruptions have explicit recovery
  paths. The [crash tests](TESTING.md#reproduce-the-safety-checks)
  cover journal interruptions and retries with isolated fixtures.

### Security

- Replaced the generic OpenCode proxy with typed operations. Journaled
  Git, session, review, GitHub and automation writes require stable IDs.
  Reuse an ID only for the same operation.
- The legacy importer now writes the device registry through the same
  private file helper as the daemon. A destination link cannot redirect
  the new contents.
- Device IDs stay bound to the original endpoint and transport after
  unpairing. Use a fresh ID for a different server. See the
  [threat model](docs/security/threat-model.md) for remaining risks.
