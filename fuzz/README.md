# Git parser fuzzing

The separate Cargo workspace keeps libFuzzer out of product dependencies.
It resolves the local Git crate and the core crate independently. When
their dependencies change, refresh this workspace from the repository
root with `cargo fetch --manifest-path fuzz/Cargo.toml`. Review the diff
and commit `fuzz/Cargo.lock` with the change. The Rust CI job checks it
with `cargo fetch --locked --manifest-path fuzz/Cargo.toml`. This check
uses the pinned stable toolchain and does not run libFuzzer.

Run from the repository root on Linux with nightly Rust installed.

```sh
cargo +nightly install cargo-fuzz --version 0.13.2 --locked
cargo +nightly fetch --locked --manifest-path fuzz/Cargo.toml
mkdir -p fuzz/corpus/git
CARGO_NET_OFFLINE=true cargo +nightly fuzz run git fuzz/corpus/git fuzz/seeds/git -- \
  -max_total_time=605 -timeout=15 -max_len=16384 -rss_limit_mb=1024 -print_final_stats=1
```

Only synthetic, reviewed bytes belong in `seeds/git`. Inputs never select a
filesystem path. The target runs the in-memory raw/numstat, porcelain, row
and patch path parsers. The writable mutation corpus and artifacts stay ignored.

## Turn each crash into a regression

The scheduled workflow uploads only the synthetic reproducer files on failure.
Download them to an empty scratch directory and replay each input at the failing
revision. Substitute the run number and artifact filename below.

```sh
scratch=$(mktemp -d)
gh run download RUN_ID -n git-reproducers -D "$scratch"
cargo +nightly fuzz run git "$scratch/crash-HASH"
cargo +nightly fuzz tmin git "$scratch/crash-HASH"
```

Review the minimized bytes in hex. Replace any identifying content with synthetic
equivalents and verify that the redacted input still reproduces the failure.
Save only that fixture under `fuzz/seeds/git/`. Add a typed assertion for the
expected result in `crates/yylva-git/src/properties.rs` and include it in the
seed replay test. Fix the bug, run `cargo test --locked -p yylva-git`, replay
the fixture with libFuzzer, and rerun the timed campaign. Never commit raw
artifacts, uncontrolled corpus files, or logs.
