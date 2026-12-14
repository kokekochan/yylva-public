# Local usage advice

Open **Usage** and choose **Analyze usage** (Alt+Y). The desktop and the
command below use the same local rules. Use **Analyze again** after a new
run or a usage refresh.

- **Compare models** opens the picker so you can check the provider and
  region. It leaves the active selection alone.
- **Draft question** prepares the visible observations and recommendations
  in an editable Home Plan chat. The draft asks your agent which tasks
  merit a stronger model, which follow-up questions matter and how to
  test a cheaper alternative. It stays local until you press **Send**.
  Check the selected destination first. The usual provider costs apply.
  This option needs a local desktop with an empty composer and no pending
  action. A paired device never receives the draft.

Run these commands with the matched v10 daemon already running.

```sh
yylva usage advise
yylva usage advise --json
```

Look for a task you can handle with a local command or a smaller model
next time. For example, two brief Git status checks with Claude Opus
selected can lead to a suggestion to use `git status --short`. If you
want an explanation of the changes, compare a lighter model on a similar
request and check the result yourself.

The command uses local rules. It never switches models, starts a run,
refreshes a collector, reads a chat transcript or contacts a provider.
A recommendation cannot establish whether a smaller model would have
succeeded or how much the change would save.

## What counts as evidence

The [advisor](../crates/yylva-usage/src/advisor/mod.rs) reads the latest
100 runs at most. A **recorded** label comes from a run session. A
**requested** label comes from that role's setting when the session
omits the model. The actual choice is unconfirmed in this case.

| Signal | Trigger | Suggested action |
|---|---|---|
| `model_fit` | A completed, narrow check or spelling edit with a recognized model label and a brief result | Use a direct command or compare a lighter model on the next similar task. |
| `local_command` | At least two matching Plan checks with no model labels and no other model-fit candidates | Run the equivalent command directly. |
| `retry` | A task has multiple execution or verification attempts | Check the failure and scope before retrying. Attempt counts include dispatches that may have failed before billing. |
| `quota` | A measured window is at least 80% used and its known reset time has yet to pass, or no reset time was supplied | Check capacity before launching parallel work. |
| `context` | A model counter shows at least 10,000 input tokens and at least eight times as many input as output tokens, with positive output. A fallback uses at least five prompts and 20,000 tokens per prompt on average in one daily snapshot. | Try a fresh chat for unrelated work. Keep long context for analysis. |

[Model comparisons](../crates/yylva-usage/src/advisor/fit.rs) match complete
short English requests. The read-only cases are Git status, the current
branch, daemon status and recent runs. A spelling edit must be a single
README task with matching scope, one executor attempt and a separate
verification session. Results must fit in 512 bytes and 12 lines.
Reviews and verification sessions never trigger a proposed model change.
The comparison covers recognizable Claude Opus, Claude Sonnet, GPT-5,
GPT-6, OpenAI o1 and o3, and Gemini Pro labels. The rules skip custom or
lighter variants they cannot identify. The report shows the three most
frequent task and model combinations.

[Cached observations](../crates/yylva-usage/src/advisor/cache.rs) must have
a reliable timestamp within the previous hour. Stale data is excluded.
Reading an undated file again leaves its readings stale. The collector
accepts Unix seconds, milliseconds and RFC 3339 dates with a time zone.
An explicit but invalid window timestamp cannot borrow the refresh time.
The panel shows a capacity even when the provider omits the used count.
Only a measured zero appears as 0%. A missing count contributes no quota
recommendation unless the provider also reports a share.

The advisor compares windows individually and shows the highest eligible
usage. Account and device data can overlap. It never sums their limits
or attributes provider totals to a specific task.

## Data handling and failures

The [CLI](../crates/yylva-cli/src/advisor.rs) makes two authenticated
loopback reads with redirects disabled. It limits `GET /v1/usage` to 4 MiB
and `GET /v1/runs` to 8 MiB. The daemon returns complete run records.
The CLI checks goals, task metadata, session roles and result text in
memory and outputs fixed names and counts. It excludes paths, raw model
IDs, prompts, account details and daemon error bodies.

JSON output is one line containing `summary`, `counts`,
`recommendations` and `limitations`. Each recommendation has a `kind`,
`title`, `evidence` and `action`. Empty caches return a report with
no recommendations. One failed read produces a partial report with a
limitation. If discovery or both reads fail, the command exits nonzero
and writes a short message to standard error.
