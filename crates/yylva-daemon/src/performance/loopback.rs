//! Independent, loopback-only peers for streamed events and native Plan agents.

use super::process::{Backend, Daemon};
use super::{TIMEOUT, elapsed_us, timings};
use axum::{Json, Router, routing::post};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};
use tempfile::tempdir;
use yylva_core::{ContinueSessionRequest, CreateSessionRequest};

pub(super) fn events() -> Value {
    const WARMUP: usize = 10;
    const MEASURED: usize = 200;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let daemon = Daemon::launch(tempdir().unwrap(), Backend::Events(port));
    let (sent, times) = mpsc::channel();
    let (ack, received) = mpsc::channel();
    let fixture = thread::spawn(move || {
        let (mut socket, peer) = listener.accept().unwrap();
        assert!(peer.ip().is_loopback());
        socket.set_read_timeout(Some(TIMEOUT)).unwrap();
        socket.set_write_timeout(Some(TIMEOUT)).unwrap();
        socket.set_nodelay(true).unwrap();
        let mut lines = BufReader::new(&socket).lines().map(Result::unwrap);
        assert_eq!(
            lines.next().unwrap(),
            "GET /api/event?types=session.idle HTTP/1.1"
        );
        assert!(lines.any(|line| line.is_empty()));
        socket
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
            )
            .unwrap();
        for index in 0..WARMUP + MEASURED {
            // Gate each write on the previous delivery so neither HTTP leg
            // can make a buffered batch look like a fast stream.
            let payload = format!("data: {}\n\n", json!({"type":"session.idle","n":index}));
            let start = Instant::now();
            socket.write_all(payload.as_bytes()).unwrap();
            sent.send(start).unwrap();
            received.recv_timeout(TIMEOUT).unwrap();
        }
    });
    let info = daemon.client.info();
    let response = reqwest::blocking::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIMEOUT)
        .build()
        .unwrap()
        .get(format!(
            "http://127.0.0.1:{}/v1/events?types=session.idle",
            info.port
        ))
        .bearer_auth(&info.token)
        .send()
        .unwrap()
        .error_for_status()
        .unwrap();
    assert_eq!(response.headers()["content-type"], "text/event-stream");
    let mut lines = BufReader::new(response).lines().map(Result::unwrap);
    let mut samples = Vec::new();
    for index in 0..WARMUP + MEASURED {
        let line = lines.next().unwrap();
        assert_eq!(lines.next().unwrap(), "");
        let arrival = Instant::now();
        let elapsed = arrival.duration_since(times.recv_timeout(TIMEOUT).unwrap());
        let data: Value = serde_json::from_str(line.strip_prefix("data: ").unwrap()).unwrap();
        assert_eq!(data, json!({"type":"session.idle","n":index}));
        if index >= WARMUP {
            samples.push(elapsed.as_micros() as u64);
        }
        ack.send(()).unwrap();
    }
    fixture.join().unwrap();
    assert!(lines.next().is_none());
    let peak = daemon.memory_kib("VmHWM:");
    daemon.stop();
    json!({"delivery":timings(samples), "peak_kib":peak})
}

fn session(daemon: &Daemon, name: &str) -> String {
    daemon
        .client
        .create_session(&CreateSessionRequest {
            workspace: daemon.home(),
            title: name.into(),
            model: None,
            agent: Some("plan".into()),
            device_id: None,
            request_id: format!("create-{name}"),
            permissions: Value::Null,
        })
        .unwrap()
        .session_id
}

fn synthetic_provider(
    listener: TcpListener,
    concurrency: usize,
) -> (tokio::runtime::Runtime, Arc<AtomicUsize>) {
    let barrier = Arc::new(tokio::sync::Barrier::new(concurrency));
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let route = post(move |Json(body): Json<Value>| {
        let gate = barrier.clone();
        let count = count.clone();
        async move {
            assert_eq!(body["model"], "benchmark");
            let input = body["messages"].as_array().unwrap().last().unwrap()["content"]
                .as_str()
                .unwrap();
            count.fetch_add(1, Ordering::SeqCst);
            // No reply can complete before the required turns overlap.
            tokio::time::timeout(TIMEOUT, gate.wait()).await.unwrap();
            Json(
                json!({"choices":[{"message":{"role":"assistant","content":format!("done {input}")}}]}),
            )
        }
    });
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    listener.set_nonblocking(true).unwrap();
    runtime.spawn(async move {
        let listener = tokio::net::TcpListener::from_std(listener).unwrap();
        axum::serve(listener, Router::new().route("/v1/chat/completions", route))
            .await
            .unwrap();
    });
    (runtime, calls)
}

pub(super) fn agents() -> Value {
    const WORKERS: usize = 8;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (_server, calls) = synthetic_provider(listener, WORKERS);
    let daemon = Daemon::launch(tempdir().unwrap(), Backend::Native(port));
    let ids: Vec<_> = (0..WORKERS)
        .map(|i| session(&daemon, &format!("agent-{i}")))
        .collect();
    let client = &daemon.client;
    let start = Instant::now();
    thread::scope(|scope| {
        for (index, id) in ids.iter().enumerate() {
            scope.spawn(move || {
                let sent = client
                    .continue_session(&ContinueSessionRequest {
                        session_id: id.clone(),
                        text: format!("agent-{index}"),
                        files: vec![],
                        model: None,
                        agent: None,
                        device_id: None,
                        request_id: format!("turn-{index}"),
                    })
                    .unwrap();
                assert_eq!(sent.session_id, *id);
                assert_eq!(sent.status, "queued");
            });
        }
    });
    loop {
        let active = client.sessions(WORKERS as u32, None).unwrap().sessions;
        assert_eq!(active.len(), WORKERS);
        if active.iter().all(|s| s.status == "done") {
            break;
        }
        assert!(start.elapsed() < TIMEOUT, "agent completion timed out");
        thread::sleep(Duration::from_millis(2));
    }
    for (index, id) in ids.iter().enumerate() {
        let page = client.session_messages(id, 2, None).unwrap();
        assert_eq!(page.messages.len(), 2);
        assert_eq!(page.messages[0].text, format!("done agent-{index}"));
    }
    let elapsed = elapsed_us(start);
    assert_eq!(calls.load(Ordering::SeqCst), WORKERS);
    let peak = daemon.memory_kib("VmHWM:");
    daemon.stop();
    json!({"concurrency":WORKERS, "all_replies_us":elapsed, "peak_kib":peak})
}

fn check_oldest(daemon: &Daemon, id: &str) {
    let oldest: yylva_core::SessionMessagesResponse = daemon
        .client
        .get(&format!("/v1/sessions/{id}/messages?order=asc&limit=1"))
        .unwrap();
    assert_eq!(oldest.messages[0].id, "entry-0");
}

pub(super) fn transcript(appends: usize) -> Value {
    // Bind but do not serve. Loading a transcript must need no inference.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let setup = Daemon::launch(tempdir().unwrap(), Backend::Native(port));
    let id = session(&setup, "transcript");
    let root = setup.stop();
    let path = root
        .path()
        .join("state/yylva/native-runtime")
        .join(format!("{id}.json"));
    let bytes = seed_transcript(&path);
    let daemon = Daemon::launch(root, Backend::Native(port));
    let loaded = daemon.memory_kib("VmRSS:");
    let read = || {
        let start = Instant::now();
        let page = daemon.client.session_messages(&id, 200, None).unwrap();
        let elapsed = elapsed_us(start);
        assert_eq!(page.messages.len(), 200);
        assert_eq!(page.messages[0].id, "entry-9999");
        assert_eq!(page.messages[199].id, "entry-9800");
        elapsed
    };
    let first = read();
    check_oldest(&daemon, &id);
    for _ in 0..20 {
        read();
    }
    let warm = daemon.memory_kib("VmRSS:");
    let mut samples = Vec::new();
    let mut rss = Vec::new();
    for _ in 0..10 {
        for _ in 0..10 {
            samples.push(read());
        }
        rss.push(daemon.memory_kib("VmRSS:"));
    }
    let read_peak = daemon.memory_kib("VmHWM:");
    let growth = rss.iter().max().unwrap().saturating_sub(warm);
    let ready = daemon.ready_us;
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    // Only after proving that reading the transcript issued no prompts,
    // append real Plan turns to that same warm session.
    let (_server, calls) = synthetic_provider(listener, 1);
    let turns = append_turns(&daemon, &id, appends);
    assert_eq!(calls.load(Ordering::SeqCst), appends);
    let peak = daemon.memory_kib("VmHWM:");
    let root = daemon.stop();
    let snapshot = std::fs::read(path).unwrap();
    let saved: Value = serde_json::from_slice(&snapshot).unwrap();
    let history = saved["messages"].as_array().unwrap();
    assert_eq!(history.len(), 10_000 + 2 * appends);
    for (index, message) in history[..10_000].iter().enumerate() {
        assert_eq!(message["id"], format!("entry-{index}"));
    }
    let (pairs, remainder) = history[10_000..].as_chunks::<2>();
    assert!(remainder.is_empty());
    for (index, [prompt, reply]) in pairs.iter().enumerate() {
        assert_eq!(prompt["text"], format!("append-{index}"));
        assert_eq!(reply["text"], format!("done append-{index}"));
    }
    let context = saved["provider_messages"].as_array().unwrap();
    assert_eq!(context.len(), history.len() + 1);
    assert_eq!(context[0]["role"], "system");
    for (message, sent) in history.iter().zip(&context[1..]) {
        assert_eq!(sent["role"], message["role"]);
        assert_eq!(sent["content"], message["text"]);
    }

    // Reopen the same profile. Loading either end must not replay a turn.
    let restarted = Daemon::launch(root, Backend::Native(port));
    check_oldest(&restarted, &id);
    let page = restarted.client.session_messages(&id, 2, None).unwrap();
    assert_eq!(
        page.messages[0].text,
        format!("done append-{}", appends - 1)
    );
    assert_eq!(page.messages[1].text, format!("append-{}", appends - 1));
    let restart = json!({"ready_us":restarted.ready_us,"rss_kib":restarted.memory_kib("VmRSS:"),
        "snapshot_bytes":snapshot.len(),"messages":history.len(),"provider_messages":context.len()});
    let peak = peak.max(restarted.memory_kib("VmHWM:"));
    restarted.stop();
    assert_eq!(calls.load(Ordering::SeqCst), appends);

    json!({"messages":10_000,"snapshot_bytes":bytes,"ready_us":ready,"first_page_us":first,
        "tail_200":timings(samples),"loaded_kib":loaded,"warm_kib":warm,"rss_kib_per_10_reads":rss,
        "growth_kib":growth,"read_peak_kib":read_peak,"appends":turns,"peak_kib":peak,"restart":restart})
}

fn append_turns(daemon: &Daemon, id: &str, appends: usize) -> Value {
    let mut samples = Vec::new();
    let mut rss = Vec::new();
    for index in 0..appends {
        let text = format!("append-{index}");
        let start = Instant::now();
        let reply = daemon
            .client
            .continue_session(&ContinueSessionRequest {
                session_id: id.into(),
                text: text.clone(),
                request_id: format!("turn-{index}"),
                files: vec![],
                model: None,
                agent: None,
                device_id: None,
            })
            .unwrap();
        assert_eq!(reply.status, "queued");
        loop {
            let page = daemon.client.sessions(1, None).unwrap();
            assert_eq!(page.sessions.len(), 1);
            let session = &page.sessions[0];
            assert_eq!(session.id, id);
            if session.status == "done" {
                break;
            }
            assert_eq!(session.status, "running");
            assert!(start.elapsed() < TIMEOUT, "transcript turn timed out");
            thread::sleep(Duration::from_millis(5));
        }
        let page = daemon.client.session_messages(id, 2, None).unwrap();
        assert_eq!(page.messages[0].text, format!("done {text}"));
        assert_eq!(page.messages[1].text, text);
        samples.push(elapsed_us(start));
        rss.push(daemon.memory_kib("VmRSS:"));
    }
    let warm = rss[3];
    let growth = rss[4..].iter().max().unwrap().saturating_sub(warm);
    json!({"delivery":timings(samples), "rss_kib_per_turn":rss, "growth_kib":growth})
}

fn seed_transcript(path: &std::path::Path) -> u64 {
    let mut document: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    for index in 0..10_000 {
        let role = if index % 2 == 0 { "user" } else { "assistant" };
        let text = format!("Turn {index} {}", "test data ".repeat(10));
        let parts = if role == "user" {
            json!({})
        } else {
            json!({"role":role,"content":text})
        };
        document["messages"].as_array_mut().unwrap().push(json!({
            "id":format!("entry-{index}"), "created_at":index,
            "role":role, "text":text, "parts":parts
        }));
        document["provider_messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({"role":role,"content":text}));
    }
    assert_eq!(document["messages"].as_array().unwrap().len(), 10_000);
    std::fs::write(path, serde_json::to_vec_pretty(&document).unwrap()).unwrap();
    std::fs::metadata(path).unwrap().len()
}
