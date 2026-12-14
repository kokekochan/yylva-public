# Local release candidate

Use a trusted, clean checkout on x86-64 GNU/Linux. The build uses the pinned
Rust toolchain, a C compiler, Git, Bash, Node 22 or later, GNU tar, gzip,
coreutils, jq and util-linux with `script` and `setpriv --pdeathsig`.
Run the following in CI or locally. Choose a new output directory each time.

```sh
cargo fetch --locked --target x86_64-unknown-linux-gnu
tools/release-artifact --check dist
bash tests/e2e/release-artifact.sh dist
```

The first command populates Cargo's cache. Skip it when the locked target
dependencies are already available. Packaging uses offline Cargo, a private
Git index at `HEAD`, isolated build directories and a disposable data root.
Only the three product binaries enter the archive. The existing staging tool
adds the wrappers, desktop, Agents, assets, templates and receipt. The archive
includes license notices and the exact lockfile under `share/yylva/doc`.

`--check` performs two complete release builds in different absolute paths.
It compares the archive, CycloneDX sidecar, member list and checksums byte
for byte. A mismatch fails before copying files to the output directory.
Omit `--check` for one local build. Compare results on the same OS, CPU
target, Rust and C toolchain, linker, tar and gzip versions. This check
does not establish cross-distribution reproducibility.

The smoke command executes the trusted extracted binaries. It uses private
HOME and XDG directories, disables service supervision and checks that the
daemon reports no backend. It verifies checksums, module staging, the SBOM
graph and version agreement. A terminal test then uses the extracted
binaries to approve a plan, review, apply and undo one file in a temporary
Git repository. No installation, migration, publication or interaction
with an existing daemon is required.

## Inventory

`yylva-x86_64-unknown-linux-gnu.cdx.json` describes the exact archive by
SHA-256. Its build inputs are Cargo compiler artifacts for the three product
packages. The dependency edges come from the locked target tree for those
packages, limited to normal and build relationships between compiled crates.
The graph includes build scripts and procedural macros. Registry hashes refer to
locked crate archives. Binary hashes refer to the packaged executables.
The QML plugin versions and licenses come from their staged manifests.

The inventory covers compiled packages and the two plugin manifests.
It does not recursively identify code vendored inside crates, the Rust
standard library, host libraries or external services. `SHA256SUMS` inside
the archive covers the rest of the payload. The separate `SHA256SUMS` in
the output directory covers the archive, sidecar and `CONTENTS`.
Checksums detect mismatches. Authenticity requires a trusted source.

Run `node --test tests/e2e/release-sbom.mjs` for the fast standalone
inventory tests. The optional schema check uses the official
[CycloneDX 1.6 JSON Schema](https://github.com/CycloneDX/specification/blob/1.6/schema/bom-1.6.schema.json)
with a draft 7 compatible validator.
