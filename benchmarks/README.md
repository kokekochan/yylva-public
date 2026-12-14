# Linux release benchmark

Run `tools/benchmark > report.json` in a clean checkout after the locked
Cargo dependencies are available. The [workspace checks](../TESTING.md)
populate the cache. The script requires Git, Bash, jq, Linux `/proc` and
the pinned Rust toolchain. It runs Cargo offline and needs no credentials.
Build and test logs go to stderr. Stdout contains a single JSON document.

Use `tools/benchmark --long-history > history.json` for a longer local
trial. It extends the same session by 1,024 turns. Each turn sends the
full provider context to a local fixture. Expect several GiB of loopback
traffic and temporary disk writes. CI uses the shorter default workload.

The script builds `yylva` and `yylva-d` with `--release --locked`. The
[measurement harness](../crates/yylva-daemon/src/performance.rs) is an
ignored release test in the daemon crate so it can also exercise the private
store. It launches the actual release executables, clears the child
environment, supplies a new home and XDG directories, disables service
supervision and uses only ephemeral loopback listeners. Each daemon must
report the expected PID, backend and database status. Only a disposable
OpenCode double and an OpenAI-compatible test endpoint receive requests.
No package install or production service is involved.

## Reading the report

All durations use a monotonic clock and whole microseconds. Percentiles use
nearest rank. Compare like environments, including CPU quotas and memory
limits. The script records the commit, toolchain, kernel, OS, CPU, binary
sizes and whether benchmark or Rust sources differ from the commit. It
does not flush kernel caches or alter system settings.

| Field | Work measured |
| --- | --- |
| `baseline.doctor` | Start a new `yylva doctor --json` process 25 times against a ready daemon with no execution backend. Each sample covers spawn through exit and output collection. `first_us` is the first process launch, with the filesystem cache left as found. |
| `baseline.health` | Exercise the matched client’s authenticated `GET /v1/health` over loopback HTTP. After 20 warm-ups, time 500 serial calls on a reusable client. Each call includes the SQLite probe, response decoding and client validation. |
| `baseline.health_throttled_periods` | Count CPU quota periods in which Linux throttled the cgroup during the health sample, or `null` if unavailable. Other jobs can consume the same quota. The counter provides context and never removes a sample. |
| `baseline.idle_kib` | Median of five `VmRSS` readings at 100 ms intervals after doctor and before the health loop. |
| `peak_daemon_kib` | Highest single-daemon `VmHWM` observed before shutdown across the baseline, stream, native jobs and loaded history. Linux reports both memory counters in KiB. Fixtures and the test runner are separate processes. |
| `events.delivery` | On one open stream, the fixture writes one numbered SSE frame, the real daemon forwards it through `/v1/events`, and a client reads the complete frame before acknowledging it. Ten warm-ups precede 200 timed deliveries. The interval includes the inbound loopback hop to the daemon. |
| `store.load` | Seed a separate WAL database outside the timed interval. Each of five samples opens a fresh connection and hydrates 1,000 distinct completed Plan runs including their sessions through `store::get_run`. Validate every run and session ID. No HTTP, repeated first pages or fixture creation time is included. |
| `transcript.ready_us` | Restart a native daemon on a persisted session populated with 10,000 synthetic messages and matching provider history. Time from spawn to the first successful health response, with 1 ms polling for discovery. |
| `transcript.first_page_us` and `tail_200` | Fetch the newest 200 messages through the matched client. Verify newest and oldest records in separate reads. Then repeat the latest-page read for 20 warm-ups and 100 measured samples. Each measured request includes the daemon’s SQLite cache update. |
| `transcript.growth_kib` | Largest increase over post-warm-up daemon RSS, sampled every ten reads. The ten readings are included. This checks repeated access to a fixed history. The initial peak is recorded as `read_peak_kib`. |
| `transcript.appends` | After checking that reads never reached a provider, send 16 consecutive prompts by default or 1,024 with `--long-history`. Time each request through the client reading the matching answer. Sample RSS after each turn. Growth is the maximum increase over the fourth turn. |
| `transcript.restart` | Stop the daemon. Check all original message IDs, each new prompt and answer, and the matching role and text in the saved provider context. Start a fresh daemon in the same profile. Check the first and last messages through the client without another provider call. Record the snapshot size, both message counts, startup time and RSS after reading both ends. |
| `agents.all_replies_us` | Start eight simultaneous prompts in pre-created, read-only native Plan sessions. The fixture withholds replies until all eight requests overlap. Stop after the client observes completion and verifies each distinct reply. Exactly eight provider calls must have occurred. |

The native backend retains the session history, including its provider
context. These tests quantify the cost of a long session, repeated reads
and appends with a synthetic provider. They cannot establish a
fixed bound for arbitrarily large or indefinitely growing conversations.

## CI and targets

Run the same command in CI. Its exit status is nonzero for correctness
failures, missing metrics or any limit in `ceilings` exceeded. The report
lists threshold violations under `regressions`. Preserve it even on a slow
runner. The generous limits catch major regressions on shared hosts.
Evaluate the tighter [product targets](../PERFORMANCE.md) separately, with
the recorded environment. A passing run does not establish live provider
latency, desktop rendering speed or performance on another machine.
