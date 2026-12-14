# Dependencies

## Runtime dependencies

| Component | Purpose | License | Required by |
|---|---|---|---|
| Rust standard library | Core runtime | MIT/Apache-2.0 | All Rust binaries |
| SQLite (bundled via rusqlite) | Transactional persistence | Public domain | Daemon |
| OpenCode (external process) | Transitional agent execution | MIT | OpenCode backend only |
| Git (external process) | Worktrees and repository operations | GPL-2.0 | Git workflows |
| Omarchy shell/Quickshell | Graphical integration | See upstream | QML frontend only |
| Omarchy usage collectors | Transitional usage data | See upstream | Agents adapter only |
| Ratatui, Crossterm, tui-tree-widget | Interactive terminal, keyboard handling and expandable file tree | MIT | TUI |
| ratatui-textarea | Multiline chat and review input on the existing Ratatui 0.30 stack | MIT | TUI |
| wl-clipboard or xclip | Explicit Ctrl+V clipboard reads | GPL-3.0-or-later / GPL-2.0-or-later | TUI, optional |
| foot, kitty, Ghostty or Alacritty | Open a dedicated terminal from the bar | External program | Desktop shortcut |

The CLI and daemon do not require QML, Quickshell, Python or Omarchy.

## Build/test dependencies

Rust crates are locked in `Cargo.lock` and reviewed with `cargo deny`. Shell utilities (`jq`, `mktemp`, `git`, util-linux `script` and `setpriv`) are used by the end-to-end test. Development tooling is not part of the product runtime.

## Policy

- No new dependency without a purpose and an owner.
- Prefer mature, maintained libraries over custom infrastructure.
- TLS and cryptography use audited platform libraries.
- Assembly/SIMD dependencies require benchmark evidence.
