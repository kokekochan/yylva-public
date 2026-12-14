# Rebuild each table from complete, comparable runs. Treat a missing metric
# as missing evidence, even if an old regressions list says the run passed.
def complete($turns):
  . as $sample
  | .profile == "release" and .dirty_sources == false
    and (.commit | test("^[0-9a-f]{40}$"))
    and .protocol == 10 and .schema == "5"
    and .environment.rustc and .environment.kernel and .environment.cpu
    and .baseline.doctor.samples == 25 and .baseline.health.samples == 500
    and .events.delivery.samples == 200 and .store.runs == 1000
    and .transcript.messages == 10000 and .transcript.tail_200.samples == 100
    and .transcript.appends.delivery.samples == $turns
    and (.transcript.appends.rss_kib_per_turn | type == "array" and length == $turns)
    and .agents.concurrency == 8 and .regressions == []
    and (.ceilings | length >= 16)
    and all(.ceilings | to_entries[];
      . as $limit
      | ($sample | getpath($limit.key | split("/")[1:])) as $actual
      | ($actual | type == "number") and $actual >= 0 and $actual <= $limit.value);

def series($turns):
  if length == 3 and all(.[]; complete($turns))
    and (map([.commit, .environment, .ceilings]) | unique | length) == 1
  then . else error("Expected three complete, passing release runs of one revision") end;

def stats(field):
  map(field) | sort
  | if length == 3 and all(.[]; type == "number" and . >= 0)
    then "\(.[1]) (\(.[0])–\(.[2]))" else error("Missing numeric metric") end;

def row($label; field):
  "| \($label) | \(.reference | stats(field)) | \(.candidate | stats(field)) |";

def comparison:
  .reference |= series(16) | .candidate |= series(16)
  | if ((.reference + .candidate) | map([.environment, .ceilings]) | unique | length) != 1
    then error("Different environments or limits") else . end
  | "| Metric | Before `\(.reference[0].commit[:7])` | After `\(.candidate[0].commit[:7])` |",
    "| --- | ---: | ---: |",
    row("Doctor first launch, µs"; .baseline.doctor.first_us),
    row("Doctor p50, µs"; .baseline.doctor.p50_us),
    row("Health p50, µs"; .baseline.health.p50_us),
    row("Health p99, µs"; .baseline.health.p99_us),
    row("Idle daemon RSS, KiB"; .baseline.idle_kib),
    row("Peak daemon RSS, KiB"; .peak_daemon_kib),
    row("Event delivery p50, µs"; .events.delivery.p50_us),
    row("Event delivery p99, µs"; .events.delivery.p99_us),
    row("Load 1,000 runs p50, µs"; .store.load.p50_us),
    row("Start with 10,000 messages, µs"; .transcript.ready_us),
    row("Newest 200 p50, µs"; .transcript.tail_200.p50_us),
    row("Newest 200 p99, µs"; .transcript.tail_200.p99_us),
    row("Warm transcript RSS, KiB"; .transcript.warm_kib),
    row("RSS growth over 100 reads, KiB"; .transcript.growth_kib),
    row("Read peak daemon RSS, KiB"; .transcript.read_peak_kib),
    row("Append turn p50, µs"; .transcript.appends.delivery.p50_us),
    row("Append RSS growth after turn four, KiB"; .transcript.appends.growth_kib),
    row("Eight simultaneous replies, µs"; .agents.all_replies_us);

def history:
  series(1024)
  | if all(.[];
      .transcript as $t
      | $t.appends.rss_kib_per_turn as $rss
      | all($rss[]; type == "number" and . > 0 and . <= $t.peak_kib)
        and $t.appends.growth_kib == (($rss[3:] | max) - $rss[3])
        and $t.restart.messages == 12048 and $t.restart.provider_messages == 12049
        and ($t.snapshot_bytes | type == "number" and . > 0)
        and ($t.restart.snapshot_bytes | type == "number" and . > $t.snapshot_bytes)
        and ($t.restart.rss_kib | type == "number" and . > 0 and . <= $t.peak_kib)
        and ($t.restart.ready_us | type == "number" and . > 0))
    then . else error("Incomplete history or restart evidence") end
  | "| Metric | 1,024 turns at `\(.[0].commit[:7])` |",
    "| --- | ---: |",
    "| Turn p50, µs | \(stats(.transcript.appends.delivery.p50_us)) |",
    "| Turn p99, µs | \(stats(.transcript.appends.delivery.p99_us)) |",
    "| RSS at turn four, KiB | \(stats(.transcript.appends.rss_kib_per_turn[3])) |",
    "| RSS at turn 1,024, KiB | \(stats(.transcript.appends.rss_kib_per_turn[-1])) |",
    "| Largest increase after turn four, KiB | \(stats(.transcript.appends.growth_kib)) |",
    "| Peak daemon RSS, KiB | \(stats(.peak_daemon_kib)) |",
    "| Startup after restart, µs | \(stats(.transcript.restart.ready_us)) |",
    "| RSS after restart and reads, KiB | \(stats(.transcript.restart.rss_kib)) |";

if type == "array" then history else comparison end
