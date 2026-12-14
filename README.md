# yylva_

<img src="docs/media/friedrich-moon.webp" width="640" alt="Two figures beneath an old oak looking up at a crescent moon.">

<sub>Caspar David Friedrich, <i>Two Men Contemplating the Moon</i>, c. 1825–30 · <a href="https://www.metmuseum.org/art/collection/search/438417">The Met, public domain</a></sub>

I wanted to leave a job running, go make coffee, and come back without reconstructing the last hour from a chat log. Where did the work stop? What's actually changed? What do you need me to decide?

That's yylva_. I can open a run in the terminal or on the desktop, read the diff, and decide when it goes into my checkout. Approving a change and applying it are two separate moves.

[Try it offline](#quickstart) · [Look at the app](#a-closer-look) · [Read the development notes](#development)

## Quickstart

Try one round before wiring up anything real. On Linux, you'll need rustup, a C compiler, Git, Bash, jq and util-linux. Open a UTF-8 terminal at the root of a checkout you trust:

```sh
cargo build --workspace --bins --locked
tools/try-yylva
```

Open **Update proof.txt** with **Enter**. Read the plan, press **a**, then **Enter**. The [walkthrough](docs/first-ten-minutes.md) takes you through review, apply and undo. It's a scripted worker in a throwaway project with its own daemon. Close the dashboard and the project goes away. No sign-in, API key or service to set up first.

## A closer look

![yylva_ desktop inbox: a waiting review, active runs, and a summary of Git changes](docs/media/inbox.png)

**The inbox.** Put the things that need a decision at the top. I want to know what needs me before I open the run.

![yylva_ desktop review: changed files, numbered diff lines, and review controls](docs/media/review.png)

**The diff.** I want to see the lines, not just read a summary of them. Applying a change checks the reviewed tree and the workspace; undo checks what was actually applied.

<details>
<summary>The terminal, too</summary>

<p>
  <img src="docs/media/terminal.png" width="840" alt="The native yylva_ terminal in Foot, with the Algiz prompt and a generated clipboard attachment">
</p>

Start a read-only plan, attach an image, or open the run dashboard without leaving the keyboard.

</details>

<sub><img src="docs/media/algiz.svg" width="22" height="22" alt="yylva_ Algiz mark"> The screens are real Qt and Rust clients running on test data. <a href="docs/media/README.md">How they were captured</a>.</sub>

[Chat setup](docs/chat-profiles.md) · [Usage advice](docs/usage-advisor.md) · [Desktop keys](apps/desktop/README.md) · [Terminal keys](docs/terminal.md)

## Connect a client

Keep the daemon, CLI, terminal and desktop on the same revision. They share the record of runs and approvals through one Rust daemon. This source preview uses [protocol 10](docs/protocol-v10.md); that's where the typed OpenCode operations, stable write IDs and device bindings are documented.

OpenCode, [Codex goals](docs/codex-goals.md) and an optional native runtime are supported by the daemon. What runs and what it costs depends on the backend you set up. Live provider sessions, paired devices and Hyprland integration still need their own checks. The [live verification guide](tools/verify-live/README.md) is separate from the offline walkthrough. The [threat model](docs/security/threat-model.md) says what approval and recovery actually cover.

## Rozenregen and Ratchet

Only set this up if you want to look at Ratchet runs from yylva_. The bridge is read-only. yylva_ runs without it, and requests and approvals stay in Rozenregen. Use matching v10 binaries for the client and daemon.

For a disposable instance, enable Rozenregen’s scoped listener (`RATCHET_REMOTE_PORT`). Use a dedicated, expiring reader token with exactly `status_summary`, `list_runs`, `get_run`, `events` and `pending_decisions`. Keep the token in a private regular file (mode 0600, no symlink). Don't reuse the local service key. Set these on the **daemon** before starting it, with your actual listener and file location:

```bash
export YYLVA_RATCHET_URL=http://127.0.0.1:17840
export YYLVA_RATCHET_TOKEN_FILE="$HOME/.config/yylva/ratchet.token"
```

Use a bare origin: no path, user info, query or fragment. HTTP is for loopback IPs only; remote connections need HTTPS. You can rotate the token without restarting because the daemon rereads the file on each request. Seeing `ratchet-read` tells you it's configured, not that the other end is healthy.

```bash
yylva ratchet status
yylva ratchet runs --json
yylva ratchet show "$RUN_ID"
yylva ratchet watch "$RUN_ID" --json
yylva ratchet watch "$RUN_ID" --after 11 --once --json
yylva ratchet decisions
```

Pick a run ID from the list. The watch command gives you JSONL event pages; save the last `last_event_id` if you want to pick up where you left off. **Ctrl+C** stops the viewer. Keep reports and event payloads private if they contain your work.

In terminal chat, use **F7** or `/ratchet`. From the dashboard, press **6**. **↑/↓** selects, **Enter** opens details, **d** shows pending decisions, **r** refreshes, and **Esc** goes back. The project count Ratchet returns is a count of conversations.

### Verify both products locally

For the paired check, use a trusted sibling checkout of Rozenregen (tested at `166b390`), Node 22.13+, jq and Linux util-linux `script`. From the yylva_ checkout:

```bash
export ROZENREGEN_DIR="$(realpath ../Rozenregen)"
(cd "$ROZENREGEN_DIR" && npm ci --ignore-scripts --no-audit --no-fund)
cargo xtask verify-pair
```

This runs the allocator tests, Rust verification and development smoke test. It starts an isolated Ratchet gateway with a simulated executor; the CLI and TUI should show the same running task and pending decision. Its token, database and listener are temporary. Regular `cargo xtask verify` doesn't need a sibling checkout.

## Development

Run `cargo xtask verify` for the workspace and isolated integration tests. For Qt, coverage and the rest of the checks, use the [development guide](docs/development.md). If you're sending changes, read [Contributing](CONTRIBUTING.md) first.

| If you're looking for… | Start here |
| --- | --- |
| Who owns state and credentials | [Architecture](ARCHITECTURE.md) and [decisions](DECISIONS.md) |
| What survives a crash | [Failure matrix](FAILURE-MATRIX.md) and [repeatable tests](TESTING.md) |
| How long conversations behave | [Linux release measurements](PERFORMANCE.md) |
| What's in the Linux package | [Reproducible build and software bill of materials](tools/release/README.md) |
| What's still open | [Roadmap](ROADMAP.md) |

## License and security

The original code is [Apache 2.0](LICENSE). Third-party work keeps its [own licenses](THIRD_PARTY_NOTICES.md). If you find a vulnerability, [please report it privately](SECURITY.md).
