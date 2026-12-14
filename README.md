<p align="center">
  <img src="docs/media/algiz.svg" width="72" height="72" alt="Yylva Algiz logo">
</p>

<h1 align="center">yylva_</h1>

<p align="center"><strong>A Linux workbench for coding agents and the people who review their work.</strong></p>

<p align="center">
  <a href="#quickstart">Quickstart</a> ·
  <a href="#a-closer-look">Screenshots</a> ·
  <a href="docs/development.md">Development</a> ·
  <a href="docs/security/threat-model.md">Threat model</a>
</p>

<p align="center">
  <img src="docs/media/inbox.png" width="960" alt="Yylva Qt Inbox showing a waiting review, active runs, and a summary of Git changes">
</p>

The inbox puts decisions first. Open a run to see its plan and checks, inspect the exact Git diff, then decide when the change enters your checkout. The Qt desktop and terminal client use the same Rust daemon, so they share the run record and approval state.

**Public source preview, protocol 10.** The offline walkthrough below needs no account or API key. Live provider sessions, paired devices, and Hyprland integration still need separate verification.

## Quickstart

Use a trusted checkout on Linux with rustup, a C compiler, Git, Bash, jq and util-linux.
From the repository root, run these commands in a UTF-8 terminal.

```sh
cargo build --workspace --bins --locked
tools/try-yylva
```

Open **Update proof.txt** with **Enter**. Read the plan and press **a**,
then **Enter**. The [guided walkthrough](docs/first-ten-minutes.md) shows
how to review, apply and undo the result. A scripted worker uses a temporary
project and a private daemon. Closing the dashboard discards the project.
The demo needs no account, API key or running service.

## A closer look

- **Inbox:** Triage runs that need your attention and review what changed before opening a run.
- **Review:** Approval and application are separate. Applying checks the reviewed tree and workspace; undo checks the applied state.
- **Terminal:** Start a fresh read-only plan, attach an image, or open the run dashboard without leaving the keyboard.

<details>
<summary>Qt review and the native terminal</summary>

<p>
  <img src="docs/media/review.png" width="960" alt="Yylva Qt Review showing numbered diff hunks, a changed-file tree, and controls for approval or requesting changes">
</p>

<p>
  <img src="docs/media/terminal.png" width="840" alt="Yylva native terminal prompt in Foot showing the mint Algiz, a forest illustration, and a generated clipboard attachment">
</p>

</details>

The screenshots show the actual Qt and Rust clients with synthetic test data; see [capture provenance and reproduction](docs/media/README.md).

[Chat setup](docs/chat-profiles.md) · [Usage advice](docs/usage-advisor.md) · [Desktop keyboard shortcuts](apps/desktop/README.md) · [Terminal guide](docs/terminal.md)

## Connect a client

Keep the daemon, CLI, TUI and desktop on the same revision. The
[protocol 10 guide](docs/protocol-v10.md) covers typed OpenCode operations,
stable write IDs and device bindings. The [threat model](docs/security/threat-model.md)
explains the limits of approval, tool confinement and crash recovery.

The daemon supports OpenCode, [Codex goals](docs/codex-goals.md) and an
optional native runtime. Availability and cost depend on the configured
backend. The [live verification guide](tools/verify-live/README.md) separates opt-in
live trials from offline checks.

## Rozenregen and Ratchet

The optional bridge gives Yylva_ a read-only view of Ratchet. Without configuration,
Yylva_ runs independently. Use matching v10 binaries for the client and daemon.

For a disposable instance, enable Rozenregen’s scoped listener
(`RATCHET_REMOTE_PORT`). Use a dedicated, expiring reader token with exactly
`status_summary`, `list_runs`, `get_run`, `events` and `pending_decisions`.
Store only the token in a private regular file (mode 0600, no symlink).
Never use the local service key. Set these variables on the **daemon** before
starting it, substituting your actual listener and file location.

```bash
export YYLVA_RATCHET_URL=http://127.0.0.1:17840
export YYLVA_RATCHET_TOKEN_FILE="$HOME/.config/yylva/ratchet.token"
```

The URL must be an origin with no path, user info, query or fragment. HTTP is
restricted to loopback IPs. Remote connections require HTTPS. The daemon
rereads the file on each request so rotation does not require restarting.
The `ratchet-read` capability indicates configured transport, not upstream health.

```bash
yylva ratchet status
yylva ratchet runs --json
yylva ratchet show "$RUN_ID"
yylva ratchet watch "$RUN_ID" --json
yylva ratchet watch "$RUN_ID" --after 11 --once --json
yylva ratchet decisions
```

Use a run ID from the list. Watch emits JSONL event pages. Resume from the
last saved `last_event_id` for that run. Ctrl+C ends the viewer only. Run
reports and event payloads may contain private content. In terminal chat,
press **F7** or enter `/ratchet`. From the dashboard, press **6**. Use
↑/↓ to select, Enter for details, **d** for pending decisions, **r** to
refresh and Esc to return. Requests and approvals stay in Rozenregen.
The project count returned by Ratchet represents conversations.

### Verify both products locally

Use a trusted sibling checkout of Rozenregen (tested at `166b390`), Node
22.13+, jq and Linux util-linux `script`. From the Yylva_ checkout run

```bash
export ROZENREGEN_DIR="$(realpath ../Rozenregen)"
(cd "$ROZENREGEN_DIR" && npm ci --ignore-scripts --no-audit --no-fund)
cargo xtask verify-pair
```

This runs the allocator tests, Rust verification, the cumulative development
smoke test and a real isolated Ratchet gateway with a simulated executor.
The CLI and TUI must display the same running task and pending decision.
The test owns its temporary token, database and listener. The standard
`cargo xtask verify` remains independent of the sibling checkout.

## Development

Run `cargo xtask verify` for the workspace and isolated integration tests.
Use [the development guide](docs/development.md) to set up Qt, coverage
and the full checklist. See [Contributing](CONTRIBUTING.md) before changing code.

| Question | Evidence |
| --- | --- |
| Who owns state and credentials? | [Architecture](ARCHITECTURE.md) and [decisions](DECISIONS.md) |
| What happens after a crash? | [Failure matrix](FAILURE-MATRIX.md) and [repeatable tests](TESTING.md) |
| How does a long conversation behave? | [Linux release measurements](PERFORMANCE.md) |
| What goes into the Linux package? | [Reproducible build and software bill of materials](tools/release/README.md) |
| What remains open? | [Roadmap](ROADMAP.md) |

## License and security

Original Yylva_ code uses [Apache 2.0](LICENSE). Third-party components
retain their [own licenses](THIRD_PARTY_NOTICES.md). Report vulnerabilities
[privately](SECURITY.md).
