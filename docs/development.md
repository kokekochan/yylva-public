# Development

Start with the [disposable walkthrough](first-ten-minutes.md) to try the
product without using your installed profile or starting OpenCode.

## Linux build

Use a trusted checkout. Install rustup, a C compiler and linker, Git, Bash,
jq, GNU coreutils, Node.js 22 and util-linux with `script` and `setpriv --pdeathsig`.
The [toolchain file](../rust-toolchain.toml) selects Rust 1.100.1, rustfmt
and Clippy. Keep the toolchain and lockfile together.

```sh
rustup toolchain install --no-self-update --no-update
cargo fetch --locked --target x86_64-unknown-linux-gnu
cargo xtask verify
```

The first two commands can use the network. On another host architecture,
replace the target with the host printed by `rustc -vV`. Once the dependencies
are cached, use `CARGO_NET_OFFLINE=true cargo xtask verify`. This entry point
checks formatting, Clippy, workspace tests, binaries, protocol boundaries,
the terminal and temporary integration fixtures. Two Node scripts exercise
chat against local test services with generated credentials. Those tests
need no npm dependencies. The [test guide](../TESTING.md)
has focused commands. Keep daemon and clients on the
[same revision](protocol-v10.md).

## Desktop in isolation

The [offscreen tests](../tests/qt-desktop/README.md) use Qt 6.8, Qt Quick
Test, the Basic style, SVG support and a Quickshell test host. The
[CI job](../.github/workflows/ci.yml) lists Debian packages. Set
`QMLTESTRUNNER` to the Qt 6 runner if detection fails. Stage new QML files
in Git first. The installer and the tests use the same tracked inputs.

```sh
cargo build --workspace --bins --locked
bash tests/e2e/qml.sh
bash tests/e2e/qt-daemon.sh
node tests/e2e/qt-chat.mjs
shots=$(mktemp -d)
bash tests/e2e/qt-desktop.sh --capture "$shots"
```

The second script drives a disposable Rust daemon with keyboard events
and checks a temporary Git repository after apply and undo. The third
opens chat setup, saves a local route through the real CLI and uses the
daemon for a reply, a rate-limited turn, retry and an inline image.
The upstream, clipboard and Quickshell process adapter are fixtures.
The test captures use synthetic data.
Keep the system tray, compositor rules and the real clipboard for a
separate test on an authorized desktop.

## Full check

Install `cargo-llvm-cov` and the `llvm-tools-preview` component for coverage.
Run `tools/yylva-verify` for the local checklist, including offscreen Qt and
Linux release benchmarks. The optional switches can be combined.

| Switch | Extra work |
| --- | --- |
| `--pair` | Use a trusted [Rozenregen checkout](../README.md#verify-both-products-locally) with its Node dependencies installed. |
| `--github` | Read draft age, landing evidence and scheduled fuzz status through an authenticated GitHub CLI. |
| `--strict` | Return 2 if the portable checks pass but any evidence remains open. |

Use the [candidate instructions](../tools/release/README.md) separately for
two offline release builds, the CycloneDX inventory and an extracted
payload check. The [owner kit](../tools/verify-live/README.md) keeps
optional real-provider and device trials outside this workflow.

## Multi-machine workflow

1. `git fetch --all --prune`.
2. For parallel work, create a separate worktree on a new branch.

   ```bash
   git worktree add -b review/desktop ../yylva_-desktop
   ```

3. Commit and push frequently. Never leave the only copy of work on one machine.
4. Rebase only after committing or explicitly stashing local work.
5. Record reproducible verification and remaining gaps.

## Live development terminals and chats

The optional `tools/yylva-live` launcher starts sessions on a chosen host.
Use it only for authorized live work. Install it on the initiating device.

```bash
install -Dm755 tools/yylva-live "$HOME/.local/bin/yylva-live"
yylva-live local terminal
yylva-live --window local chat
yylva-live --detach user@other-host chat dev
yylva-live user@other-host list
yylva-live user@other-host join dev
```

Use `local` on the host running the session or its Tailscale SSH address
from the other device. Optional aliases go in
`$XDG_STATE_HOME/yylva-live/devices` (default `~/.local/state/yylva-live/devices`),
one `alias local` or `alias user@host` per line. Reverse the mappings on the
second machine. Remote use requires the Tailscale CLI and authorized SSH.
The target needs Bash, tmux, a checkout at `~/Projects/yylva_`, and OpenCode
for chats. The launcher runs directly over SSH.

`--window` opens a terminal on the initiating desktop via `xdg-terminal-exec`.
Without a flag, the session opens in the current terminal. Names are generated
if omitted. `Ctrl-b` then `d` detaches. The `join` command shares input
with attached clients. Exit the shell or quit the chat to end it. Sessions
survive client disconnects while the host and tmux server remain running,
and end when the host reboots. Joining uses the host’s checkout and
credentials. It does not
synchronize files or copy session databases. This is a development helper,
separate from daemon-managed Plan runs.

Run `bash tests/e2e/live.sh` with tmux installed for isolated local and
simulated remote tests.

## Installed profiles

The installed desktop needs Quickshell and the corresponding Qt modules.
The production profile uses `yylva`, `yylva-d.service` and its own XDG
directories. The development profile uses `yylva-dev`,
`yylva-dev-d.service` and separate runtime, state, config and cache
directories. Keep sockets, databases and plugin IDs separate.

**A development installation can read the configured OpenCode service.**
It disables supervision and rejects writes, but it can read session,
model and event data. Use the offscreen workflow above for isolated work.
Keep live plugins unchanged. The owner controls any deployment or
[production migration](../MIGRATION.md) separately.
