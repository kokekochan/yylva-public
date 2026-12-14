# Testing

## Layers

1. Unit tests for protocol, paths, state and policies.
2. Integration tests for daemon/database/IPC.
3. End-to-end CLI → daemon → SQLite test.
4. Git fixture tests with dirty repositories.
5. Permission and recovery tests.
6. QML component/validation tests on a desktop-capable environment.
7. Offscreen render checks and separate main-PC theme and compositor checks.
8. Benchmarks with recorded environment and raw results.

## Commands

The [owner kit](tools/verify-live/README.md) is optional. Its offline
tests run in `cargo xtask verify` using Bash, Git, util-linux
(`script`, `setpriv`), loopback doubles and temporary directories.
CI does not launch a model or the installed service. The separate
Bubblewrap and Landlock preflights are documented in the kit.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked
cargo build --workspace --bins --locked
bash tests/e2e/vertical-slice.sh
```

## Terminal and bar checks

The [keyboard guide](docs/terminal.md) explains the two launch paths.
The Linux terminal test starts the actual client under util-linux
`script`, with a private HOME, an authenticated loopback fixture and
a synthetic `wl-paste`. It checks clipboard ordering, the Home Plan,
same-ID retries after lost receipts, title counts and terminal cleanup.
The post-build case checks an image-only turn through the matching
`yylva-d` and OpenCode adapter into a private loopback HTTP server.
These tests never need a display, system clipboard or subscription.

```bash
cargo build --workspace --bins --locked
cargo test --locked -p yylva-tui
cargo test --locked -p yylva-tui --test terminal -- --ignored
bash tests/e2e/vertical-slice.sh
bash tests/e2e/codex.sh
bash tests/e2e/qml.sh
bash tests/e2e/qt-daemon.sh
```

The vertical slice runs `icons.sh` and passes a staged `bin` directory
to `terminal.sh`. The icon test substitutes a fake `hyprctl` and a red system theme.
The launch test stages a development wrapper under a temporary root
and uses a fake Foot to check the window class and CLI path. A private
PTY verifies that the color controls only reach a dedicated Foot window.
The Codex fixture uses the real CLI to approve a synthetic team in a
temporary Git checkout and checks the return to chat. The [desktop tests](tests/qt-desktop/README.md)
use a stub shell with Qt Quick Test. The second Qt command sends keyboard
events through the packaged views into a real disposable daemon, checks
the working diff and verifies the checkout after undo.
Check the real compositor, widget and clipboard separately on the
intended machine.

### Optional disposable displays

After the locked build, the [display test](tests/e2e/terminal-display.mjs)
uses Node built-ins and real Linux clipboard tools. Run only modes whose
dependencies are installed. Run as a regular user.

```bash
node tests/e2e/terminal-display.mjs foot
node tests/e2e/terminal-display.mjs kitty
node tests/e2e/terminal-display.mjs alacritty
node tests/e2e/terminal-display.mjs x11
```

Each Wayland mode needs the named terminal, Sway, wl-clipboard, grim,
wtype and software rendering. It starts a private headless compositor
with a two-pixel rule for the Yylva class and a red terminal theme.
It checks the app ID, focus, green outline and grayscale interior.
The Sway rule stands in for the owner's Hyprland configuration.

The X11 mode uses Xvfb, xauth, xclip and util-linux `script`. It checks
clipboard delivery in a PTY. Each mode starts a fresh daemon and a local
HTTP fixture. Before the test sends keys it checks the exact PNG on the
private clipboard. On Wayland it also waits for the title set by the running
TUI. Expect a single read-only Home Plan session and one exact PNG after
Enter. No host clipboard, real service or subscription is used.
These tests are optional and run separately from `cargo xtask verify`.

## Release performance

Use `tools/benchmark > report.json` in a clean checkout after caching
the locked dependencies. The [Linux measurements](benchmarks/README.md)
use synthetic local services and private state. `bash benchmarks/check-table`
checks [both release tables](PERFORMANCE.md) against six comparison runs
and three long-session trials. `tools/yylva-verify` checks the tables and
runs the standard benchmark on Linux.

Use `tools/benchmark --long-history > history.json` for the optional
1,024-turn test. Expect 12,048 messages and 12,049 provider messages
including the system prompt. The harness stops and reopens its private
daemon and checks that no turn was replayed.

## Reproduce the safety checks

On Linux with dependencies already fetched, run `tools/yylva-verify`.
Use `--pair` with a trusted sibling checkout and `--github` for read-only
PR and workflow evidence. The runner creates a private home, removes provider
credentials from the child environment and disables service supervision.
A passing local run can have open owner checks. `--strict` returns 2 in
that case.

For a focused pass on a disposable checkout, use the commands below.

```bash
cargo test --locked -p yylva-daemon --lib sigkill
cargo test --locked -p yylva-daemon --lib wire_tests
cargo test --locked -p yylva-runtime -p yylva-git --lib
bash tests/e2e/qml.sh
bash tests/e2e/install-profile.sh
```

The Linux harness launches isolated child processes. It kills them at
journal boundaries and counts effects independently of the interrupted
receipt transaction. Eight suites exercise 63 checkpoints. Session and
workspace writes cover 20, Git PR creation and GitHub clone cover ten,
automation with RPC covers ten, comments cover five, review apply and undo
cover 12, and scheduler dispatch covers six. The separate Codex CLI fixture
kills a daemon after a real edit in a temporary Git repository. The
intentionally ignored daemon child is a harness entry point. The three
loopback CLI integration tests run explicitly in `cargo xtask verify`.

The [Git fuzz workspace](fuzz/README.md) contains synthetic seeds and
a reproducible command. Treat a failed run as open until a minimized, redacted regression
fixture is committed. A successful local run is separate evidence.

## Reproducible candidate checks

The [candidate guide](tools/release/README.md) lists the Linux prerequisites.
Use a trusted clean commit and a new output directory. With the locked
target dependencies cached, run the following from the repository root.

```sh
cargo deny --locked check -D warnings
node --test tests/e2e/release-sbom.mjs
candidate=$(mktemp -d)/dist
tools/release-artifact --check "$candidate"
bash tests/e2e/release-artifact.sh "$candidate"
```

Cargo Deny can update the advisory database. The packaging step builds
offline. The [policy](deny.toml) rejects new duplicate versions. Six
specific locked versions have documented duplicate-only exceptions.
Recheck them when the resolver changes. Advisory, license and source
checks still apply.

The release check compares two builds from separate paths, then tests
one extracted payload in a private environment. It checks refusal of a
dirty index and an existing destination, verifies the archive, graph,
hashes and plugin layout, then starts and stops an isolated daemon.
The terminal test repeats approval, apply and undo with the extracted
binaries. CI
runs this without uploading the PR build. The separate tag workflow
keeps publication behind owner authorization.

## Rules

- A feature is not complete without a test or recorded manual verification.
- Tests must not require personal dotfiles, credentials or a particular hostname.
- Live-provider tests are separate, explicitly authorized and never required for untrusted PRs.
- Rendering/heavy tests never run on the Mac.
- Fuzz crashes become regression fixtures.
