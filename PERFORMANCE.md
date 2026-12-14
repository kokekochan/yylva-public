# Performance

No performance claims are made without measurements.

## Linux release measurements, 14 December 2026

Three runs per revision measured the same workload. On this host the
median peak daemon RSS fell from **113.2 to 54.6 MiB**. Reading the newest
200 messages of a 10,000-message chat took **3.46 ms** at the median,
down from 7.11 ms. Each column shows the median of the three results
with the minimum and maximum in parentheses. A p99 is calculated within
each run. No sample was removed. Divide µs by 1,000 to get ms.

<!-- release-table -->
| Metric | Before `129cc50` | After `2025221` |
| --- | ---: | ---: |
| Doctor first launch, µs | 4685 (3328–14176) | 3112 (2740–8333) |
| Doctor p50, µs | 3005 (2328–4239) | 2071 (2036–2456) |
| Health p50, µs | 457 (440–503) | 68 (67–90) |
| Health p99, µs | 646 (620–654) | 160 (150–168) |
| Idle daemon RSS, KiB | 8344 (8340–8448) | 8416 (8336–8456) |
| Peak daemon RSS, KiB | 115872 (115228–130692) | 55904 (53284–56044) |
| Event delivery p50, µs | 35 (34–36) | 31 (26–37) |
| Event delivery p99, µs | 66 (53–87) | 77 (63–81) |
| Load 1,000 runs p50, µs | 34216 (33666–35513) | 34001 (33504–35251) |
| Start with 10,000 messages, µs | 34044 (24735–34981) | 23442 (21600–26890) |
| Newest 200 p50, µs | 7113 (6922–7365) | 3460 (3457–3580) |
| Newest 200 p99, µs | 63884 (9346–70807) | 4380 (3746–10547) |
| Warm transcript RSS, KiB | 33584 (33516–33756) | 26020 (25832–26176) |
| RSS growth over 100 reads, KiB | 44 (40–44) | 76 (56–80) |
| Read peak daemon RSS, KiB | 33628 (33556–33800) | 27760 (27756–28144) |
| Append turn p50, µs | 54417 (47776–57845) | 25715 (23679–26409) |
| Append RSS growth after turn four, KiB | 28764 (8144–29324) | 696 (112–5192) |
| Eight simultaneous replies, µs | 43172 (33169–44817) | 29315 (29048–37647) |
<!-- end-release-table -->

### Targets

| Product target | Outcome on this host |
| --- | --- |
| Doctor cold process under 20 ms | Passed. The first launch was 2.74–8.33 ms. The daemon was already running. The OS page cache was left intact. |
| Health RPC p99 under 1 ms | Passed in all three measured candidate runs at 0.150–0.168 ms. This includes a real SQLite read. |
| Idle daemon under 15 MiB | Passed at 8.14–8.26 MiB. The median rose by 72 KiB after the changes. |
| No unbounded growth | Open for indefinitely growing sessions. The fixed-history trial added at most 80 KiB after warm-up. Across 16 additional user and assistant turns, RSS grew by up to 5,192 KiB after turn four. All 10,032 messages persisted. The [longer trial](#long-conversations-and-restart) below checks 1,024 more turns from the same starting size. |

The matched client reuses one authenticated loopback HTTP client. The
daemon reuses a read-only SQLite handle, rechecks the file identity and
queries the current schema and revision in one statement each time.
It discards a failed handle. The runtime projects only the requested
page, shares unchanged history between snapshots and serializes borrowed
messages directly into requests. Provider and snapshot JSON stay compatible.

The event p99 median went from 66 to 77 µs with overlapping ranges.
The eight-agent fixture gates responses until all eight prompts overlap.
It measures local coordination and a loopback model double. These
numbers cannot predict a real model's response time. Earlier health
trials on this shared host occasionally exceeded 1 ms, including a
30 ms tail in pre-integration testing. No cgroup throttling was recorded
in the three final health windows. Scheduling and load on the owner's
machine still need separate measurement.

### Environment and reproduction

Debian GNU/Linux 13 (trixie), Linux 6.18.64 x86_64, AMD EPYC 9V74,
five visible logical processors, CPU quota 400,000 µs per 100,000 µs
period, 34,905,980 KiB host RAM and a 32 GiB memory limit. Rustc
1.100.1 (20ddd0171), Cargo 1.100.1 (3acc79c0c), locked release build,
thin LTO, one codegen unit. Protocol 10 and schema 5. The candidate CLI
was 7,426,416 bytes and the daemon was 13,859,560 bytes.

Run from each clean checkout with the locked dependencies already cached.

```sh
for i in 1 2 3; do
  CARGO_BUILD_JOBS=3 tools/benchmark > "report-$i.json"
done
```

See the [measurement definitions](benchmarks/README.md) and
[six raw reports](benchmarks/results/2026-12-14-linux.json).
`bash benchmarks/check-table` verifies the recorded numbers and
their limits. [CI](.github/workflows/ci.yml) also runs a fresh
measurement. Its generous ceilings detect major regressions on shared
runners. Check the tighter targets separately.

## Health latency follow-up on the release candidate

At `dc06b82`, `tools/yylva-verify --pair --github` reported a health p99
of **3.989 ms**. This misses the 1 ms product target. Doctor took 6.537 ms
and the idle daemon used 8,472 KiB. All CI limits passed. The verifier
retained only those three values. The cause of the spike is unknown.

Five consecutive standalone runs at the same commit measured health p99
of 194, 132, 149, 140 and 234 µs in order. All five reported zero CPU
throttling periods during the health sample. Each run made 500 measured
requests. The [five raw reports](benchmarks/results/2026-12-14-m6-followup.json)
include the host environment and limits. These results leave the
original comparison above unchanged. Evaluate the target on the intended
machine as well. A single passing sample cannot establish steady latency.

```sh
for i in 1 2 3 4 5; do
  CARGO_BUILD_JOBS=3 tools/benchmark > "follow-up-$i.json"
done
```

The verifier now also prints the maximum health latency, sample count
and CPU throttling periods. No timing sample is discarded.

### Mint desktop follow-up

Two full verifier runs during other work on the Cloud host missed the
1 ms health p99 target at **2.568 ms** and **2.687 ms**. Doctor took
7.149 and 12.233 ms respectively, both under the 20 ms target.
Peak health latency reached 32.406 and 14.741 ms. No CPU throttling
periods were recorded. Both runs passed the CI ceilings. The source of
the latency spikes is unconfirmed.

Three consecutive standalone runs of `tools/benchmark` at `bed5247`
used the same 500-request sample and passed all ceilings. The [raw
reports](benchmarks/results/2026-12-14-mint.json) include the environment
and timestamps. These numbers describe this Linux host only.

| Run | Doctor first, µs | Health p99, µs | Health max, µs | Idle RSS, KiB |
| --- | ---: | ---: | ---: | ---: |
| 1 | 4,757 | 199 | 362 | 8,716 |
| 2 | 3,270 | 470 | 1,238 | 8,512 |
| 3 | 2,780 | 303 | 1,228 | 8,540 |

## Long conversations and restart

Three more trials at `d2d9d34` each started with 10,000 synthetic messages.
The matched client sent 1,024 Plan prompts and read each answer. The daemon
saved all **12,048 messages** and 12,049 provider entries including the
system prompt. After a clean stop, a fresh daemon returned both ends of
the conversation. The local fixture received exactly 1,024 requests per
trial. Restarting and reading made no extra call.

<!-- history-table -->
| Metric | 1,024 turns at `d2d9d34` |
| --- | ---: |
| Turn p50, µs | 26126 (26048–26370) |
| Turn p99, µs | 51743 (49762–80153) |
| RSS at turn four, KiB | 52836 (50772–55440) |
| RSS at turn 1,024, KiB | 74340 (69864–84844) |
| Largest increase after turn four, KiB | 21504 (14424–34072) |
| Peak daemon RSS, KiB | 74340 (69864–84844) |
| Startup after restart, µs | 27081 (25300–38363) |
| RSS after restart and reads, KiB | 29848 (29812–30024) |
<!-- end-history-table -->

The table shows medians and ranges on the [same Linux host](#environment-and-reproduction).
The largest increase after turn four was **33.3 MiB** in one trial. Each
snapshot grew from 4,865,643 to 5,511,271 bytes. RSS after restart and
two reads fell below 30 MiB in every trial. The measurement does not
separate live allocations from memory retained by the allocator.

The native runtime keeps the transcript and provider context. Each new
turn sends the full context and rewrites the snapshot. All three trials
passed the regression limits. Memory use for an indefinitely growing
chat remains open. The local endpoint does not enforce a model's token
window or account limits.

```sh
for i in 1 2 3; do
  CARGO_BUILD_JOBS=3 tools/benchmark --long-history > "history-$i.json"
done
```

The [three raw reports](benchmarks/results/2026-12-14-long-history.json)
include all 3,072 RSS readings. `bash benchmarks/check-table` recomputes
growth from those samples and checks the table and restart counts. The
[standard benchmark](benchmarks/README.md) keeps the 16-turn CI workload.

## Metrics

- cold and warm startup;
- idle and peak RSS;
- binary size;
- allocations and bytes copied;
- IPC latency;
- input-to-frame latency;
- large transcript and repository behavior;
- concurrent agent overhead;
- provider stream parsing throughput.

## Method

- Use `yylva_forge` and Criterion for microbenchmarks as they are added.
- Use `perf`, allocation counters and real fixtures for system measurements.
- Record CPU, RAM, OS, kernel, compiler/toolchain and command.
- Compare assembly/SIMD only against a scalar Rust baseline with identical inputs.
- Store results in `benchmarks/results/` with the commit and environment.

## Historical measurements from 12 December 2026

Environment: AMD Ryzen 5 3600X (12 threads), 32 GiB RAM, Linux 7.3.6-11-omarchy
x86_64, rustc/cargo 1.100.1, debug profile (`target/debug`). Numbers are from
the main PC and are not release-build claims.

| Measurement | Command | Result |
|---|---|---|
| Run store, 100 create + 100 get | `cargo test -p yylva-daemon performance_baseline_smoke -- --nocapture` | 19.3 ms total, ~10,366 ops/s |
| CLI process launch (`yylva --version`, 20 runs, warm filesystem) | shell timing around `target/debug/yylva --version` | median 2.43 ms, min 2.22 ms, max 2.82 ms |
| CLI → daemon → SQLite health E2E | `bash tests/e2e/vertical-slice.sh` | 2.07 s |
| Debug binary size | `stat target/debug/{yylva,yylva-d,yylva-tui}` | 95.4 MB, 135.9 MB, 71.2 MB |
| Release binary size | `stat target/release/{yylva,yylva-d,yylva-tui}` | 6.50 MB, 10.55 MB, 3.88 MB |
| Release CLI process launch (`yylva --version`, 20 runs, warm filesystem) | shell timing around `target/release/yylva --version` | median 1.21 ms, min 1.18 ms, max 1.68 ms |
| Full staged release artifact smoke | extract `tools/install-profile production`, start `libexec/yylva-d` with isolated XDG dirs, `yylva status --json` | protocol 4, status ok, `yylva-tui --help` passed |

The store baseline uses one WAL-mode SQLite connection, no task payloads, and
asserts a generous regression ceiling so CI does not depend on exact timing.
The release artifact smoke uses the same staging path as the GitHub release
workflow and does not touch the production daemon.
