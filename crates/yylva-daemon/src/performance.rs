//! Linux-only release measurements. The harness lives here to exercise the
//! real, private store without widening the daemon's production API.

mod loopback;
mod process;

use crate::{state, store};
use process::{Backend, Daemon};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tempfile::tempdir;
use yylva_core::Run;

const TIMEOUT: Duration = Duration::from_secs(20);

fn elapsed_us(start: Instant) -> u64 {
    start.elapsed().as_micros() as u64
}

fn timings(mut samples: Vec<u64>) -> Value {
    let first = samples[0];
    samples.sort_unstable();
    let rank = |percent: usize| samples[(percent * samples.len()).div_ceil(100) - 1];
    json!({"samples":samples.len(),"first_us":first,"p50_us":rank(50),
        "p99_us":rank(99),"max_us":rank(100)})
}

// Shared Linux runners can pause every process in a cgroup after it uses
// its CPU quota. Record that context without dropping any slow samples.
fn throttled_periods() -> Option<u64> {
    std::fs::read_to_string("/sys/fs/cgroup/cpu.stat")
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("nr_throttled ")?.parse().ok())
}

fn baseline() -> Value {
    let daemon = Daemon::launch(tempdir().unwrap(), Backend::None);
    let doctor = timings((0..25).map(|_| daemon.doctor_us()).collect());
    let mut idle = Vec::new();
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(100));
        idle.push(daemon.memory_kib("VmRSS:"));
    }
    idle.sort_unstable();
    let rpc = || {
        let start = Instant::now();
        let reply = daemon.client.health().unwrap();
        let us = elapsed_us(start);
        assert_eq!(reply.database, "ok");
        us
    };
    for _ in 0..20 {
        rpc();
    }
    let before = throttled_periods();
    let health = timings((0..500).map(|_| rpc()).collect());
    let throttling = before
        .zip(throttled_periods())
        .map(|(start, end)| end.saturating_sub(start));
    let peak = daemon.memory_kib("VmHWM:");
    daemon.stop();
    json!({"doctor":doctor,"health":health,"idle_kib":idle[2],"peak_kib":peak,
        "health_throttled_periods":throttling})
}

fn store_load() -> Value {
    let root = tempdir().unwrap();
    let database = root.path().join("store.db");
    state::initialize_database(&database).unwrap();
    let ids: Vec<_> = (0..1000).map(|i| format!("run-{i}")).collect();
    {
        let mut connection = Connection::open(&database).unwrap();
        let transaction = connection.transaction().unwrap();
        for (index, id) in ids.iter().enumerate() {
            let run: Run = serde_json::from_value(json!({
                "id":id, "goal":"inspect project", "mode":"plan","status":"done",
                "phase":"done","revision":2,"generation":1,"workspace":"/fixture",
                "repository_root":"","base_head":"","base_tree":"","dirty_snapshot":"",
                "created_at":index, "updated_at":index,
                "sessions":[{"session_id":format!("session-{index}"),"purpose":"plan"}]
            }))
            .unwrap();
            store::create_run(&transaction, &run).unwrap();
        }
        transaction.commit().unwrap();
    }
    let mut samples = Vec::new();
    for _ in 0..5 {
        // list_runs is intentionally capped. Hydrate each distinct row once
        // through the production read path instead of repeating a first page.
        let start = Instant::now();
        let connection = Connection::open(&database).unwrap();
        let rows: Vec<_> = ids
            .iter()
            .map(|id| store::get_run(&connection, id).unwrap().unwrap())
            .collect();
        samples.push(elapsed_us(start));
        assert_eq!(rows.len(), 1000);
        for (index, run) in rows.iter().enumerate() {
            assert_eq!(run.id, ids[index]);
            assert_eq!(run.sessions[0].session_id, format!("session-{index}"));
        }
    }
    json!({"runs":ids.len(),"load":timings(samples)})
}

// These deliberately generous CI limits are not the product targets.
const LIMITS: &[(&str, u64)] = &[
    ("/baseline/doctor/first_us", 150_000),
    ("/baseline/doctor/p50_us", 30_000),
    ("/baseline/health/p50_us", 2_000),
    ("/baseline/health/p99_us", 50_000),
    ("/baseline/idle_kib", 32 * 1024),
    ("/peak_daemon_kib", 128 * 1024),
    ("/events/delivery/p50_us", 1_000),
    ("/events/delivery/p99_us", 15_000),
    ("/store/load/p50_us", 500_000),
    ("/transcript/ready_us", 1_000_000),
    ("/transcript/tail_200/p50_us", 60_000),
    ("/transcript/tail_200/p99_us", 300_000),
    ("/transcript/growth_kib", 24 * 1024),
    ("/transcript/appends/delivery/p50_us", 3_000_000),
    ("/transcript/appends/growth_kib", 96 * 1024),
    ("/agents/all_replies_us", 3_000_000),
];

fn regressions(report: &Value, limits: &[(&str, u64)]) -> Vec<String> {
    limits
        .iter()
        .filter_map(
            |(path, limit)| match report.pointer(path).and_then(Value::as_u64) {
                Some(actual) if actual <= *limit => None,
                Some(actual) => Some(format!("{path} measured {actual}, ceiling {limit}")),
                None => Some(format!("{path} missing or invalid")),
            },
        )
        .collect()
}

#[test]
fn nearest_rank_uses_the_upper_tail_and_preserves_cold_start() {
    let values = timings((1..=100).rev().collect());
    assert_eq!(
        values,
        json!({"samples":100,"first_us":100,"p50_us":50,"p99_us":99,"max_us":100})
    );
    assert_eq!(timings(vec![42])["p99_us"], 42);
}

#[test]
fn regression_check_rejects_missing_invalid_and_slow_metrics() {
    let limits = &[("/case/us", 10)];
    for value in [
        Value::Null,
        json!({"case":{"us":"0"}}),
        json!({"case":{"us":11}}),
    ] {
        assert_eq!(regressions(&value, limits).len(), 1);
    }
    assert!(regressions(&json!({"case":{"us":10}}), limits).is_empty());
}

#[test]
#[ignore = "Linux release process benchmark, run tools/benchmark"]
fn measure_release() {
    measure(16);
}

#[test]
#[ignore = "Linux release stress test, run tools/benchmark --long-history"]
fn measure_long_history() {
    measure(1024);
}

fn measure(turns: usize) {
    let destination = std::env::var_os("YYLVA_BENCHMARK_REPORT").expect("run tools/benchmark");
    let mut report = json!({
        "protocol":yylva_core::PROTOCOL_VERSION,
        "schema":state::SCHEMA_VERSION,
        "binary_bytes":{
            "yylva":std::fs::metadata(process::binary("yylva")).unwrap().len(),
            "yylva-d":std::fs::metadata(process::binary("yylva-d")).unwrap().len()
        },
        "baseline":baseline(),
        "store":store_load(),
        "events":loopback::events(),
        "agents":loopback::agents(),
        "transcript":loopback::transcript(turns),
    });
    let peak = ["baseline", "events", "agents", "transcript"]
        .iter()
        .map(|case| report[*case]["peak_kib"].as_u64().unwrap())
        .max()
        .unwrap();
    report["peak_daemon_kib"] = json!(peak);
    let failures = regressions(&report, LIMITS);
    report["ceilings"] = json!(
        LIMITS
            .iter()
            .copied()
            .collect::<std::collections::BTreeMap<_, _>>()
    );
    report["regressions"] = json!(failures);
    let file = std::fs::File::create_new(destination).unwrap();
    serde_json::to_writer(file, &report).unwrap();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
