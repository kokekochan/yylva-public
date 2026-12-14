# Yylva_ threat model

14 December 2026 · Linux · protocol 10 · schema 5

The operator runs a private daemon on one account. A terminal, desktop
and CLI can all act through it. A run can outlive any of them. The
operator must be able to tell where a command went, which tree was
reviewed and whether retrying can repeat an effect.

## Local chat setup

[Chat setup](../chat-profiles.md) adds an optional trusted destination.
The helper reads a key on stdin. The profile uses an owner-only file
and directory. Other code running as the same user and backups can read
the plaintext key. The helper does not return it to QML. Use HTTPS
outside numeric loopback. A local listener can also be hostile. Check
its owner and the port. The gateway client rejects redirects and has
no local tool execution. An upstream can keep requests, call its own
tools or charge an account.

Project instructions are untrusted input. Preview binds a digest to
the selected connection and local project. Recheck the file before
forwarding. A shared managed session cannot switch models or fork to
carry its context elsewhere. OpenCode can retain the original first
turn, even after the operator clears the local setting. Private keys
and instructions are excluded from normal chat receipts. Treat the
resulting conversation and any provider echoes as sensitive. The
setting governs only what Yylva adds. Managed tools can have their
own workspace access and instruction discovery.

The [gateway](../../tests/e2e/chat-profile.mjs), [managed-service](../../tests/e2e/managed-chat.mjs)
and [desktop](../../tests/e2e/qt-chat.mjs) tests use isolated listeners.

## Assets and actors

| Asset | What can go wrong | Who or what could cause it |
|---|---|---|
| Primary checkout, index, refs, ignored files and review history | Overwrite, unintended publish, stale approval or wrong undo | Another editor, a faulty client, an untrusted repository, a second worker |
| Runtime bearer, device credentials and provider account | Disclosure, wrong recipient, unintended paid usage | Another local account, an edited registry, a provider response, an overprivileged integration |
| Conversations, source, artifacts and usage history | Cross-device display, sending a draft to the wrong service, logging secrets | A late callback, colliding IDs, a malicious provider, a copied profile |
| Worktrees, operation receipts and task generations | Duplicate effects, a lost session or a false completion | A timeout, process death, storage failure, stale or concurrent clients |
| Human decisions | Broad permissions, hidden writes or acceptance of unverified output | Prompt injection, malicious tool output, a misleading UI or an operator mistake |

Trust the operator, OS, profile directories, installed binaries and selected
provider accounts. Treat model output, selected repositories, remote payloads
and asynchronous callbacks as untrusted input. A process with the same Unix
identity can read private files and use the daemon token. Root, malware
running as the user, a compromised Git binary or a compromised endpoint
with valid credentials can defeat these controls. Keep untrusted jobs in
a separate account or VM.

## Boundaries and controls

### Clients to daemon

- The daemon binds a random loopback port. A fresh bearer is written to
  the private runtime file. The runtime and state locks prevent competing
  instances. Directories use mode 0700 and private files use 0600. The
  bearer is redacted in debug output. Protect backups and crash dumps too.
- CLI, TUI and desktop negotiate the exact protocol. A bearer grants
  broad authority. The loopback port and the version handshake do not
  establish a caller's identity. Never expose the daemon through a public
  reverse proxy or give its token to a worker.
- The [operation inventory](../../tests/fixtures/protocol-v10.json)
  fixes 24 session actions and 27 OpenCode operations. The adapter owns
  upstream methods, headers and paths. The old generic proxy returns 404.
  The [boundary check](../../tests/e2e/boundaries.sh) checks Rust and QML.
  SSE has its own typed device and event filters. UI callbacks check their
  original daemon, device and generation.
- The development OpenCode read-only flag suppresses OpenCode mutations.
  It does **not** disable Git, GitHub, local state changes or other backends.
  Use an isolated profile, synthetic repository and disabled backend for
  offline checks.

### Daemon to providers and remote devices

- Pair over HTTPS, or use HTTP on loopback. A per-device migration override
  permits remote HTTP and exposes traffic to network observers. Keep it
  off. Redirects and HTTP proxy discovery are disabled in the OpenCode
  and native adapters. Credentials, query strings and fragments are
  rejected in base URLs. Both adapters limit individual JSON responses to
  8 MiB. Streams and transcripts have separate lifetimes.
- Pairing accepts a fresh Basic password for OpenCode or a bearer for the
  remote harness. The daemon generates the credential reference. After
  saving the registry, it removes an unreferenced old credential. The
  [file store](../../crates/yylva-core/src/traits.rs) uses local filesystem
  permissions. Its contents are plaintext. A crash across the two file
  replacements can leave an orphaned secret. Do not copy these files into
  a report.
- The [legacy importer](../../crates/yylva-cli/src/install.rs) can temporarily
  put a token in the device registry before the daemon moves it to the
  store. It uses the [same private writer](../../crates/yylva-core/src/private_file.rs)
  as the daemon, including replacement of a destination symlink. The
  parent directory must be trusted. A failed transfer can leave a token
  in this private file. Protect legacy backups as well.
- The [device binding](../../crates/yylva-daemon/src/device_pin.rs)
  records the transport and a SHA-256 digest of the parsed destination,
  including its API prefix. Re-pairing the same destination can rotate a
  credential. A different destination needs a new device ID even after
  removal. An existing unambiguous registry is the trust source on first
  v10 startup. Previously removed devices with surviving unbound sessions
  need a new ID. Check the registry before upgrading. A URL binding cannot
  detect reassignment of the same host, DNS or account. TLS and server
  administration still matter.
- A session's first write claims its device. Conflicting session owners
  fail closed. Offline messages must carry the verified device tag. Older
  untagged messages stay on disk until a successful refresh establishes
  provenance. Unpairing removes access to the configured endpoint. Local
  transcripts and device bindings survive.
- The adapter projects credential, configuration, integration, plugin and
  MCP lists onto display fields. Error bodies stay out of responses. Free
  text, model output, paths, exports, titles, shell output and diffs may
  still contain secrets. A legitimate integration can disclose data.
  Inspect destinations and redact material before sharing it.
- Ratchet remains a separate read-only bridge with scoped credentials.
  Yylva_ does not schedule its runs or write to the sibling store.

### Human approval to workers

- A mutating run needs a Git repository and approval for its revision,
  graph and generation. A local home session can use Plan only. Explicit
  Plan sessions get deny-first rules, and a provider refresh cannot clear
  that policy. An ordinary prompt cannot promote Plan to a writing agent.
  Reject or allow a single pending request. A permission migration can
  only remove the historical wildcard. Existing grants outside this
  application need separate review.
- An approved OpenCode executor can have broad tool permission. OpenCode
  is responsible for enforcing its rules. Typed shell, plugin and local
  MCP commands still confer execution authority. Regard those operations,
  Git hooks, repository filters, package scripts and configured checks as
  code execution. A linked worktree shares Git objects, refs and trust in
  the host. A clean diff cannot establish that a command was harmless.
- The [Codex backend](../codex-goals.md) is optional. Its executor uses
  a private app-server session, checked worktree and a bounded goal.
  It checks the account and sandbox, rejects wider permissions, and
  limits automatic attempts to one. Plan, verification and synthesis
  use read-only turns. User-configured tools and hooks are independent
  risks. Subscription availability, quota and total cost remain external.
- Native file tools check canonical paths and ownership. They reopen
  components with `openat` and `NOFOLLOW` and reject hard-linked or
  non-regular files before truncation. Plan and verification sessions
  cannot use write or shell tools. The sensitive-name rules cannot find
  every secret. Limit workspace contents and provider access accordingly.
- `YYLVA_NATIVE_ALLOW_SHELL=1` is a separate opt-in. The Unix shell has
  host-user privileges and can access paths outside the workspace.
  It gets a minimal environment, a 30-second limit and 64 KiB of output
  per stream. Cancellation, timeout and normal exit stop the process
  group. Deliberately detached processes and an abrupt daemon kill can
  outlive it. Leave the shell disabled on untrusted work.

## Failure and retry model

The [v10 retry guide](../protocol-v10.md) defines key placement. The
[operation journal](../../crates/yylva-daemon/src/journal.rs) commits intent
before polling a write. The request fingerprint limits accidental prompt
retention in the intent. Low-entropy inputs may be guessed from hashes.
Run state, drafts, comments, responses and native histories contain user
data. Keep the whole profile private.

| Point of interruption | Next step |
|---|---|
| Before durable reservation | Retry the identical request with the original ID. |
| Intent exists, receipt absent | Inspect status, provider history, Git and task worktrees. A conflict is expected. Avoid automatic retries with new IDs. |
| Receipt committed | An identical retry returns the saved result. A conflicting operation or input is rejected. |
| Interrupted review | Retry the original request to reconcile. The exact approved post-image can complete local metadata. A dirty, staged or ambiguous checkout requires inspection. Preserve all user edits. |
| Interrupted executor | The scheduler checks its attempt reservation and session. An uncertain attempt stops. Inspect retained worktrees and the external job before authorizing a new attempt. |

Git and SQLite cannot commit one atomic transaction together. The
[review engine](../../crates/yylva-daemon/src/reviews/journal.rs) verifies
the stored patch against real Git objects and compares the worktree using
a temporary index. It checks HEAD, the real index and overlapping reviews.
Recovery runs on demand. A missing object, a concurrent editor, an OS
failure in the middle of Git, disk corruption or manual history changes
can still require intervention. Do not reset the checkout to clear a
conflict. A partially prepared worktree can survive outside the recorded
worktree list.

Native session IDs are independent of request IDs. Initial and subsequent
snapshots use private same-directory replacement. A failed save stops the
turn. An earlier external effect may already have occurred. These
safeguards prevent automatic duplicate dispatch at the tested boundaries.
They cannot guarantee exactly-once behavior from an external service,
two distinct IDs, or a restored older database.

## Unsafe-code audit and evidence

The baseline had a direct unsafe `umask` call. Gate A replaced it with
`rustix::process::umask`. The [vertical test](../../tests/e2e/vertical-slice.sh)
starts the daemon with umask 000 and checks private runtime and database
files. The Rust source scan found no project-owned unsafe blocks or unsafe
functions. Dependencies, the OS and executables still have their own
trusted code.

Use [TESTING.md](../../TESTING.md) to reproduce isolated tests. The
[failure matrix](../../FAILURE-MATRIX.md) identifies specific regressions.
These tests use local fixtures. Real account, remote transport and
provider checks remain owner-only.
