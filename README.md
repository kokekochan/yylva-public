# yylva_

**Run a team of coding agents on Linux. See what needs a decision, inspect
the exact Git changes and decide when they enter your checkout.**

Yylva_ has a Rust daemon, a CLI, a full-screen terminal client and a Qt
desktop. The clients share one record of runs, approvals and recovery.
This private development branch uses protocol 10. The owner checks for
real providers, paired devices and Hyprland are still open.

[First ten minutes](docs/first-ten-minutes.md) · [Chat setup](docs/chat-profiles.md) · [Usage advice](docs/usage-advisor.md) · [Desktop keys](apps/desktop/README.md) · [Terminal keys](docs/terminal.md)


## Try one complete run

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

## Inspect the work

- **Inbox.** See waiting items first. Open a run to inspect its plan,
  task graph, events and verification. The daemon records transitions
  and runs approved work in isolated Git worktrees.
- **Review.** Filter the tree on the right, jump to a numbered change
  and leave a line comment. Review approval keeps the checkout unchanged.
  Apply checks the reviewed tree and workspace. Undo checks the applied state.
- **Chat.** Click **ᛉ** beside the name or press **Ctrl+N**. Home asks
  “What repo are we working in today?” Choose a folder, stay in a
  read-only Plan, or use **Plan together** in a project. Answer the
  questions that matter to the run. Paste screenshots with **Ctrl+V**.
- **Connections.** Check the provider and region in each picker.
  Use an existing subscription or [set up a gateway](docs/chat-profiles.md).
  Sharing a project's `AGENTS.md` is optional and requires a preview.
- **Usage.** See available limits and reset times. Press **Alt+Y** for
  [local advice](docs/usage-advisor.md) about retries and model choice.
  Review the optional draft before sending it to an agent.
- **Keyboard.** On the desktop, press **Ctrl+Shift+P** for commands.
  Right-click the green Algiz or %
  for a dedicated terminal. In an existing terminal, `yylva` opens the forest prompt and `yylva tui --dashboard`
  opens Runs. Press **F1** in chat for commands.


## Connect a client

Keep the daemon, CLI, TUI and desktop on the same revision. The
[protocol 10 guide](docs/protocol-v10.md) covers typed OpenCode operations,
stable write IDs and device bindings. The [threat model](docs/security/threat-model.md)
explains the limits of approval, tool confinement and crash recovery.

The daemon supports OpenCode, [Codex goals](docs/codex-goals.md) and an
optional native runtime. Availability and cost depend on the configured
backend. The [owner kit](tools/verify-live/README.md) separates opt-in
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
