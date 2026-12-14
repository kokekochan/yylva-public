# Contributing to yylva_

Thank you for considering a contribution. yylva_ is preparing for public release; until then, contributions are limited to invited collaborators.

## Development setup

1. Install the Rust toolchain selected by `rust-toolchain.toml`.
2. Clone the repository and run:

   ```bash
   cargo build --workspace --bins --locked
   cargo test --workspace --all-targets --locked
   ```

3. For desktop work, install the QML/Quickshell dependencies documented in `docs/development.md`.

## Pull requests

- Create one branch/worktree per task.
- Keep commits small and explain the reason for the change.
- Add tests for new behavior.
- Update relevant documentation and record what you verified.
- Do not include secrets, private transcripts, runtime state or build artifacts.
- Sign off commits with `git commit -s` to certify the Developer Certificate of Origin.

## Code style

- `cargo fmt` and `cargo clippy -D warnings` are required.
- Keep business logic out of QML.
- Prefer small modules with explicit ownership and error behavior.
- Do not add a dependency without documenting why it is needed.

## Reporting bugs

Use the issue forms and include `yylva doctor --json` output after removing sensitive paths. Never attach credentials or private conversations.
