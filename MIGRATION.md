# Migration

## Goal

Move from the legacy Holmgang/QML + Python installation to yylva_ without losing sessions, settings or user work.

## Rules

- The legacy installation remains intact until the new installation passes readiness checks.
- Never run the legacy and new schedulers together.
- Use XDG paths; no hardcoded home directory or hostname.
- Back up before migration; support `--dry-run` and rollback.
- Preserve old directories until the rollback window closes.
- Migrate sessions through supported APIs and settings through explicit mappings.
- Archive legacy active runs as paused/unknown; never resume the old scheduler.
- Clear unsafe wildcard session permission overrides with a report.
- Credentials, transcripts, runtime databases and machine state are never committed or synced through Git.

## Scope of the legacy importer

Leave any active profile untouched during the [v10 evaluation](docs/protocol-v10.md). Use the
[disposable walkthrough](docs/first-ten-minutes.md) for a local trial.

The CLI's `yylva migrate` command changes the production installation and
can access live OpenCode sessions. Its dry run checks the staged profile
and receipt only. A production cutover needs separate owner approval.
The importer performs the following operations.

- Stop the running Yylva_ daemon before the backup. For a legacy
  installation, stop the old scheduler and standalone QML instead.
- Back up the plugins, configuration, local state, launchers, service,
  shell integration, icons and `oc` symlink.
- Install the staged Rust daemon, QML client, desktop entry, service,
  icons and [theme hook](packaging/linux/yylva-theme-hook).
- Map legacy bar and pinned launchers to the green Yylva_ entry points.
  Leave legacy active runs in the backup.
- Import non-local devices into `devices.json` in the Yylva_ configuration
  directory. This step can temporarily store credentials in the registry.
  Treat the registry and backup as private. See the [device rules](docs/security/threat-model.md#daemon-to-providers-and-remote-devices).
- Start `yylva-d.service` and check daemon health, the database, the
  [matched protocol](crates/yylva-client/src/lib.rs) and a session list
  request. A successful list alone cannot prove live inference.
- Attempt to clear wildcard `allow` rules on up to 500 sessions and
  write a migration report. Check the report for device errors and the
  number of permission updates. A zero count can also mean a failed read.

If payload installation or system migration reports an error, the CLI
attempts a restore and reports whether it succeeded. `yylva rollback <backup>`
requests an explicit restore. Keep the matching backup under the Yylva_
data directory until the rollback window closes. The [installer](crates/yylva-cli/src/install.rs)
uses `backups/holmgang-*` for legacy cutovers and `backups/yylva-*` for
a running Yylva_ daemon. The installer uses no Python.

## Stage Linux binaries

From the checkout, run `cargo build --workspace --bins --locked` and
`tools/install-profile development --dry-run`. To stage the debug build,
run `dest=$(tools/install-profile development)`. Verify it with
`(cd "$dest" && sha256sum -c SHA256SUMS)`. Each invocation creates a new
private directory under XDG data and leaves earlier builds available.
For production use a fresh `cargo build --workspace --bins --release --locked`
and `tools/install-profile production`.

Use `"$dest/bin/yylva-d"` and `"$dest/bin/yylva" status --json` from the
same profile after stopping any existing scheduler. Development requires an
absolute XDG_RUNTIME_DIR and nests runtime, state, config and cache under
yylva-dev. `OPENCODE_SERVICE_FILE` preserves the live OpenCode discovery path
while `YYLVA_OPENCODE_READ_ONLY=1` prevents the development profile from
mutating sessions; the production service sets it to 0. Stop the daemon before
switching back to a previous compatible build. Switching binaries does not
downgrade a database.

Staging only copies files. `yylva install --profile development` installs the
isolated QML/service profile; `yylva migrate` is the explicit production
cutover.
