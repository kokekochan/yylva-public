# One approval for a Codex goal

Use this optional backend for a Yylva_ run with a local Codex CLI and an
existing personal ChatGPT subscription. A single approval covers the exact
reviewed plan in isolated Git worktrees. Codex can take multiple turns on
each approved task. The daemon does not apply the resulting review.

This is an experimental integration. The cloud tests used a synthetic
app-server, the CLI's generated schemas and disposable repositories. There
has been no real account, inference, production or main-PC test.

## Try it without a subscription or network request

With Rust dependencies cached, from the repository root run

```bash
cargo build --offline --workspace --bins --locked
bash tests/e2e/codex.sh
```

This fixture uses Bash, Git, jq, coreutils and util-linux with `script` and
`setpriv --pdeathsig`. It supplies its own executable, HOME, Git identity
and XDG paths. Expect three success messages for execution, interruption
recovery and interactive approval. It never uses a real Codex profile.

## How the opt-in profile works

For a future owner-controlled trial, use a separate development daemon,
a disposable Git checkout and a trusted Codex profile. Keep the profile
outside the checkout. Select fresh private XDG runtime, state, config,
data and cache directories for both Yylva_ processes. Keep those same
directories for recovery. Set `OPENCODE_SERVICE_FILE` to an absent path,
`YYLVA_SUPERVISE_OPENCODE=0` and `YYLVA_NO_AUTOSTART=1`. Leave Ratchet
variables unset. Keep the development daemon running for the whole run.

| Daemon setting | Meaning |
|---|---|
| `YYLVA_BACKEND=codex` | Explicit opt-in. The profile must have no runs or sessions from another backend. |
| `YYLVA_CODEX_BIN` | Optional absolute path to the trusted Codex executable. Otherwise the daemon searches absolute PATH directories. |
| `YYLVA_CODEX_MODEL` | Optional exact model ID offered by that account. The CLI's `--model` takes precedence for the run. |
| `YYLVA_CODEX_GOAL_TOKENS` | 100,000 by default, 1–10,000,000 per executor goal. |
| `YYLVA_CODEX_TIMEOUT_SECS` | 43,200 by default, 1–86,400 per backend job. |

Check `yylva status --json` for backend `codex` and the matching protocol
before initiating a run. In that isolated profile, the interactive command
is

```bash
yylva run start --workspace . --interactive 'Describe the change and how to verify it'
```

The command starts read-only planning immediately. It can use subscription
quota before the approval prompt. Add `--model "$MODEL_ID"` only with an
actual available identifier. For Astra, use the identifier offered by your
Codex profile. The inspected CLI exposes native thread goals. It does not
expose a standalone `--persistent-mode` switch. The integration uses that
goal mechanism and does not infer a model from a display name.

1. Review the terminal's goal, repository, base, tasks, models, file lists,
   dependencies, acceptance criteria and previous attempts. Input and
   output must be terminals. The CLI waits up to ten minutes for a plan
   and five minutes for a complete line containing `y` or `yes`. The
   default leaves execution unapproved. Keep the run ID.
2. Use `yylva run show "$RUN_ID" --json` to inspect the run. To review a
   pending plan later, use `yylva run approve "$RUN_ID"`. Scripted callers
   must supply the reviewed revision and graph hash and, after generation
   zero, the matching generation. Changes during review invalidate approval.
3. Inspect the result and worktrees. A review action is still necessary to
   change the primary checkout. On pause, cancellation, quota loss or a
   crash, inspect the task and worktree before deciding on a fresh attempt.
   A resumed interrupted writer returns to approval with a new generation.

## Contracts and limits

- The [transport](../crates/yylva-daemon/src/codex/transport.rs) starts one
  private stdio app-server per job. It forwards only HOME, PATH, CODEX_HOME
  and LANG when set. It requests account metadata without token refresh.
  An API-key login, unknown plan, unrequested model, provider mismatch or
  wider returned sandbox stops submission. No provider secret is persisted
  by this adapter. Codex owns its credentials and thread data.
- The allowed personal plan names are `go`, `plus`, `pro`, `prolite` and
  `promax`. Subscription checks cannot guarantee zero cost or remaining
  quota. Check the account's own credit settings. The token limit applies
  per goal. It does not cap total spend or total tokens across the run.
- Planning, verification and synthesis use ephemeral read-only turns.
  An executor needs a matching approval and an active linked worktree with
  the expected repository, branch and HEAD. It requests workspace-write,
  excludes temporary roots and disables sandbox network access. The named
  files are guidance, not a file allowlist. Inspect trusted profile hooks,
  tools, MCP servers and endpoints separately. The sandbox policy alone
  cannot establish the safety of configured external integrations.
- The [journal](../crates/yylva-daemon/src/codex/sessions.rs) reserves the
  run/task/generation and records the returned thread ID before dispatch.
  One active `thread/goal/set` supplies the entire objective, at most
  4,000 Unicode scalar values after trimming, including the task wrapper.
  There is no second `turn/start` for that goal. The adapter waits for a
  successful final turn and a complete goal. It rejects unexpected server
  requests, frames over 4 MiB and final answers over 1 MiB. Setup RPCs
  have a 30-second limit and an idle connection a ten-minute limit.
- The daemon limits automatic Codex attempts to one. A restarted daemon
  marks unfinished reservations interrupted and never replays their goals.
  A hard exit signals the direct server child. Normal cancellation also
  stops its process group. Independently detached programs are outside
  this guarantee. A retry is a fresh, reviewed attempt. This does not
  guarantee recovery of every side effect or automatic continuation of
  a provider thread.

## Why this adapter exists

Reuse the existing Yylva_ scheduler, SQLite store, Git worktrees, review
engine and backend trait. Codex owns the multi-turn loop through its
[goal processor](https://github.com/openai/codex/blob/main/codex-rs/app-server/src/request_processors/thread_goal_processor.rs)
and [goal runtime](https://github.com/openai/codex/blob/main/codex-rs/ext/goal/src/runtime.rs).
The inspected upstream [Rust client](https://github.com/openai/codex/blob/main/codex-rs/app-server-client/src/lib.rs)
embeds runtime code. Its [remote transport](https://github.com/openai/codex/blob/main/codex-rs/app-server-remote-client/src/remote.rs)
uses sockets. The bounded stdio connection lets the installed, user-selected
CLI handle login and execution without another persistent server. Revisit
this choice when the upstream client supports this transport and policy.
