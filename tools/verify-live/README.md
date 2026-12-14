# Owner checks in a disposable Linux environment

These checks exercise optional integrations. They never install a profile
or use the installed daemon. A normal build, test or preview makes no live
request. Only the owner should run a live trial. Use disposable targets
with no billing, production data or access to personal services. Skip any
trial where you cannot establish that. A skip leaves that integration
unverified.

## Prepare and preview

1. In a clean VM, check out a trusted revision and review its code. Use the
   pinned Rust toolchain, Linux, Bash, Git and util-linux (`setpriv` and
   `script`). Build and test the same trusted checkout with the default
   Cargo target directory. Do this before introducing any test secret.
2. Run the previews. They print what the trial would do, its success
   criteria and its time budget. Previews ignore any configuration.
3. Pick one trial below. Inspect its target, network scope and cost. Use
   a separate disposable machine for the team trial.

```bash
cargo build --locked --workspace --bins
cargo xtask verify
tools/verify-live/native-provider.sh --dry-run
tools/verify-live/remote-device.sh --dry-run
tools/verify-live/opencode-team.sh --dry-run
umask 077
settings=$(mktemp -d "${XDG_RUNTIME_DIR:?}/yylva-kit.XXXXXXXX")
```

For the selected trial, set `YYLVA_VERIFY_CONFIG` as shown below. Create
the file using a trusted local editor with history and backups disabled.
Use an absolute path, your own account, permissions `0600` and at most
8 KiB. No symlink, hard link or extra JSON keys. Keep credentials out of
shell arguments, history, screenshots, the checkout and all reports.
Examples use dummy values. Point them only at the development environment.

`--run` requires a terminal on stdin and stdout. It prints the plan again.
Type the exact phrase it requests once, or press Enter to decline before
the configuration is opened. Do not pipe a confirmation. Every accepted
trial uses new private HOME, XDG and database directories. Repeating a
trial starts independent work and may make new model requests.

## 1. Native provider

Use a dedicated local test server with a known no-cost model and an
explicit loopback port. An isolated HTTPS test server also works. Set

```bash
export YYLVA_VERIFY_CONFIG="$settings/yylva-dev-native-provider.json"
```

```json
{
  "profile": "yylva-dev",
  "target": {
    "provider": "openai-compatible",
    "url": "http://127.0.0.1:1234/v1",
    "model": "your-test-model"
  }
}
```

The native runtime appends `/chat/completions`. For `anthropic` it
appends `/messages`. A dedicated test-only `api_key` string is optional.
There is no need to buy an API key.

Run `tools/verify-live/native-provider.sh --run`. Type
`verify native-provider` to authorize one nonce prompt in a read-only Plan
with shell disabled. Tool use could cause up to 12 inference calls.
Expect PASS for a completed session, exact assistant reply and untouched
workspace. An unexpected response, provider error or three-minute timeout
fails the trial.

## 2. Remote device

Prepare a dedicated HTTPS test server with one known synthetic session at
the top of its list. Do not use a device that has personal sessions. Set

```bash
export YYLVA_VERIFY_CONFIG="$settings/yylva-dev-remote-device.json"
```

```json
{
  "profile": "yylva-dev",
  "target": {
    "kind": "opencode",
    "url": "https://device.example.invalid",
    "credential": "replace-in-private-editor",
    "session_id": "synthetic-session"
  }
}
```

Use `opencode` for Basic authentication or `remote-harness` for Bearer.
The server must implement the compatible info and session-list endpoints.
Check the destination and certificate independently.

Run `tools/verify-live/remote-device.sh --run`. Type `verify remote-device`
to pair in scratch state, read server info and one session summary, then
remove the local pairing. Expect PASS for a real version, the exact
session on that device and an empty remote pairing list. A mismatched
session, authentication error, failed removal or three-minute timeout
fails. No remote writes or inference.

## 3. OpenCode team

Use a fresh disposable VM with no installed services, credentials, shared
folders, SSH agent or production route. Restrict its egress at the VM
boundary, including DNS, UDP and internal networks. The model controls
tools including a shell inside the sandbox. Bubblewrap shares the network
namespace. Landlock limits outbound TCP to port 443, which still permits
arbitrary HTTPS destinations without an external firewall.

Install `/usr/bin/bwrap`, `/usr/bin/git`, `setpriv` and system TLS roots.
Use a kernel with Landlock ABI 6 or later and unprivileged user namespaces.
Run this offline preflight first. It uses a local listener and an inert
stand-in for the server.

```bash
cargo test --locked -p xtask combined_sandbox_preflight -- --ignored
```

Require **one passing test**. On refusal or a missing prerequisite, stop.
Do not weaken the sandbox. Supply a trusted standalone OpenCode v2
executable owned by you or root without set-ID or group/world write bits.
Check its source and checksum. Use an absolute regular file path. Set

```bash
export YYLVA_VERIFY_CONFIG="$settings/yylva-dev-opencode-team.json"
```

```json
{
  "profile": "yylva-dev",
  "target": {
    "executable": "/opt/test-bin/opencode",
    "model": "opencode/replace-with-current-free-model"
  }
}
```

Independently verify the anonymous model is currently free. The local
catalog check requires an enabled model with unambiguous zero pricing
across tiers. It cannot guarantee the upstream price. Multiple calls are
possible and there is no spending cap. Never sign in or supply a paid key.

Run `tools/verify-live/opencode-team.sh --run`. Type `verify opencode-team`
to start a fresh foreground server on a random loopback port and approve
one fixed two-file task graph. Expect two independent edits, two verifier
passes and a synthesis across five distinct sessions. PASS requires the
expected reviewed Git tree and a clean, unchanged primary checkout.
There is no apply. Missing isolation, identity or pricing evidence, a
different tree or a twelve-minute timeout fails the trial.

The launch and pricing checks follow the upstream [foreground CLI](https://github.com/anomalyco/opencode/blob/d44d9655426d5fb87cb3fcd8c44caf0d2bfda248/packages/cli/src/server-process.ts#L69-L128),
[server startup](https://github.com/anomalyco/opencode/blob/d44d9655426d5fb87cb3fcd8c44caf0d2bfda248/packages/server/src/process.ts#L182-L197)
and [pricing schema](https://github.com/anomalyco/opencode/blob/d44d9655426d5fb87cb3fcd8c44caf0d2bfda248/packages/schema/src/model.ts#L108-L118).
Version drift may require a new adapter.

## Record the result

Successful and failed probes print a fresh `/tmp/yylva-dev-…json` path.
Check the private record. Only share the check, profile, protocol, result,
stage, elapsed milliseconds and completion time, plus the tested Git SHA.
Never share the configuration, logs, network responses or scratch tree.
Preview, decline and early process or storage failures may produce no
record. A missing result is unverified.

An in-flight HTTP request may extend a deadline. Interrupts request
cleanup. A kill, crash or power loss can leave private state or processes
behind. Discard the VM after collecting the report and revoke any test
credential. Record failures and reproduction conditions in a redacted report.
