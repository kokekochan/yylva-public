# Moving clients to protocol 10

Use the daemon, CLI, TUI and desktop from the same commit. Check
`yylva status --json` for protocol 10. The local base path stays `/v1`.
Fixtures v2 through v9 describe older installations. Schema 5 is unchanged.
Keep v9 and v10 profiles separate during evaluation. Never point an older
daemon at a profile that has already accepted v10 writes.

## Local chat connections

The [optional chat profile](chat-profiles.md) uses the existing typed
session operations and model references. Local model catalog entries
whose provider starts with `yylva-chat-` belong to a chat-only gateway.
A `ses-ychat-` session stays on its original connection. Use the complete
provider and model on create. Send just the prompt and optional files
on continuation. A missing connection is an error. These routes cannot
be assigned to runs or paired devices. The profile helper accepts its
settings on stdin outside the wire protocol.

## Changes that affect clients

1. Remove calls to `/v1/proxy`. The [fixture](../tests/fixtures/protocol-v10.json)
   enumerates the session actions, operation variants and their wire shapes.
   Only the adapter uses the fixture's upstream method and path. Send the
   action's arguments or the tagged operation. Arbitrary methods, paths
   and extra control fields are rejected.
2. Persist one fresh, opaque request ID **before** sending a journaled
   write. Reuse it for that exact write if the response is lost. IDs must
   contain 1–512 UTF-8 bytes with no outer whitespace or control characters.
   Use UUIDs. Never put a secret or a prompt in a key.
3. Pair an OpenCode endpoint with a fresh password or a remote harness
   with a fresh token. Pairing never accepts a caller's credential reference.
   A device ID binds to one transport and canonical base URL including port
   and path. Trailing slashes and default ports normalize. You can rotate
   the credential at that destination. A different destination needs its
   own ID, even after unpairing. Legacy `lucia` transport requires a new
   supported pairing. Use `/device-add` with an explicit ID for a second
   harness. Do not save credentials in a draft.
4. Keep a session on its selected device. Missing or conflicting device
   history can block mutation. Legacy offline messages need one verified
   refresh. If a Plan session requires a different agent or model, create a
   separately reviewed session.

## Request ID placement

| Interface | Field | Scope |
|---|---|---|
| Git writes and GitHub clone or publish | `request_id` in the body | One Git mutation or one GitHub operation |
| Session creation and continuation | `request_id` in the body | One create or prompt including destination |
| `POST /v1/sessions/{id}/action/{action}` and session PATCH | `requestId` in the body for writes | Optional `deviceId`, action fields alongside the ID |
| Session DELETE | `request_id` in the query | Optional `device` |
| `POST /v1/opencode/operations` | `requestId` in the envelope | `deviceId` and one tagged `operation`. Supply the field for reads too. |
| Short OpenCode permission and interrupt routes | `request_id` in the body | A permission ID identifies a pending question, never a retry. |
| Review creation, comments, scoped fixes, status, apply, undo and decline | `request_id` in the body | Apply also needs the exact `tree_hash`. The daemon owns the patch. |
| `POST /v1/automation` | `request_id` beside `action` and `payload` | If present in the payload, it must agree. |
| `POST /v1/rpc` | `params.request_id` for writes | The top-level `id` only correlates JSON-RPC responses. |

The matched clients generate IDs for new operations. Use a saved explicit
`--request-id` on repeat CLI invocations where supported. Running a command
again without its original ID is a **new request**. Native session IDs and
operation IDs have different lifetimes.

The following requests create one Plan run when sent to the same daemon.
Substitute an existing isolated workspace for `/src` in both.

```json
{"request_id":"plan-1","action":"runs.create","payload":{"mode":"plan","workspace":"/src","goal":"private fixture"}}
```

```json
{"jsonrpc":"2.0","id":9,"method":"runs.create","params":{"request_id":"plan-1","mode":"plan","workspace":"/src","goal":"private fixture"}}
```

The dispatcher removes the redundant key before computing the fingerprint.
Retries may cross these two transports. Direct review creation and status
also use the dispatcher. Apply, undo and decline share their tree-aware
receipts across REST, automation and RPC. Keep all other writes on the
original route. Direct run lifecycle endpoints have separate revision,
generation and scheduler rules. To deduplicate a lost run-creation response,
use `runs.create` through automation or RPC.

## Handling outcomes

| Outcome | What to do |
|---|---|
| HTTP 400 or 422 for a missing ID or malformed body | Correct the client. Verify the field spelling above. |
| HTTP 401 or 403 | Check the profile, protocol, device and read-only policy. Never broaden permissions to force a retry. |
| HTTP 409 for conflicting input | Compare the stored request with the intended device, payload, tree and generation. A different intent requires a fresh decision. |
| HTTP 409 for uncertain effect | Inspect provider history, Git status, remote state or the run first. A reserved operation may have run even if a response was never received. |
| HTTP 5xx or transport loss | Preserve the key. Check service and storage health. Retry with the identical request. Do not mint a replacement key automatically. |
| Automation or RPC | Inspect `status` and `result.error`, or the JSON-RPC `error` object. HTTP 200 alone does not establish success. |

An identical committed retry replays the original receipt. It is not a
request for current state. Refresh state separately. The daemon refuses
ambiguous legacy keys. A GitHub publish can be partially complete if
commit, push or PR creation fails. Inspect the branch and pull requests
before retrying a fresh operation.

For interrupted review apply or undo, preserve the checkout and retry the
original change. The daemon can reconcile an exact post-image without
reapplying Git. User edits, staged files, a mismatched HEAD, missing objects
or another unfinished review can prevent reconciliation. Save those edits
and inspect the worktree before deciding what to do. Never delete the
journal to force progress.

See the [threat model](security/threat-model.md) for what the tests cover,
and [TESTING.md](../TESTING.md) to reproduce them without a live provider.
