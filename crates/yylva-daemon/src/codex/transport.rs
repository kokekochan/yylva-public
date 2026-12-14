//! One private Codex app-server per task. The scheduler owns the overall
//! deadline and cancellation by dropping run(), including its child handle.
use rustix::process::{Pid, Signal, kill_process_group};
use serde_json::{Value, json};
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    process::Command,
    time::timeout,
};

// Only static, non-provider error categories can leave the transport.
pub(super) type RecordThread = Box<dyn FnOnce(&str) -> Result<(), &'static str> + Send>;

pub(super) struct Job {
    pub binary: PathBuf,
    pub setpriv: PathBuf,
    pub cwd: PathBuf,
    pub model: Option<String>,
    pub prompt: String,
    pub goal_budget: Option<u64>,
}

const MAX_FRAME: usize = 4 * 1024 * 1024;
const RPC_TIMEOUT: Duration = Duration::from_secs(30);
const IDLE_TIMEOUT: Duration = Duration::from_secs(600);
const INVALID: &str = "Invalid Codex app-server response";
const CLOSED: &str = "Codex app-server disconnected";
const TIMEOUT: &str = "Codex app-server timed out";
const LOGIN: &str = "Codex requires a ChatGPT subscription login";
const DENIED: &str = "Unexpected Codex app-server request denied";

// A cancelled future drops this guard before the child handle. The server
// and helpers still in its process group are stopped together. util-linux
// sets the kernel parent-death signal for a hard daemon exit, when no Rust
// destructor can run.
struct ServerGroup(Option<Pid>);

impl Drop for ServerGroup {
    fn drop(&mut self) {
        if let Some(pid) = self.0 {
            let _ = kill_process_group(pid, Signal::KILL);
        }
    }
}

pub(super) async fn run(job: Job, started: RecordThread) -> Result<String, &'static str> {
    if !job.binary.is_absolute() || !job.cwd.is_absolute() || !job.setpriv.is_absolute() {
        return Err("Invalid Codex paths");
    }
    let mut command = Command::new(&job.setpriv);
    command
        .process_group(0)
        .args(["--pdeathsig=KILL", "--"])
        .arg(&job.binary)
        .args(["app-server", "--listen", "stdio://"])
        .current_dir(&job.cwd)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    // Use the CLI's own login. No inherited provider keys or daemon tokens.
    for name in ["HOME", "PATH", "CODEX_HOME", "LANG"] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    let mut child = command
        .spawn()
        .map_err(|_| "Cannot start Codex app-server")?;
    let mut group = ServerGroup(Some(
        Pid::from_raw(child.id().ok_or(CLOSED)? as i32).ok_or(CLOSED)?,
    ));
    let mut wire = Wire {
        reader: BufReader::new(child.stdout.take().ok_or(CLOSED)?),
        writer: child.stdin.take().ok_or(CLOSED)?,
    };
    let result = wire.execute(&job, started).await;
    drop(wire);
    // Always reap the dedicated server before the caller starts verification.
    // Give successful sessions a short EOF shutdown window for persistence.
    if result.is_ok()
        && let Ok(status) = timeout(Duration::from_secs(2), child.wait()).await
    {
        // The leader was reaped. Never signal a potentially reused PID.
        group.0 = None;
        if !status.is_ok_and(|status| status.success()) {
            return Err("Codex app-server exited unsuccessfully");
        }
    } else {
        drop(group);
        child
            .kill()
            .await
            .map_err(|_| "Cannot stop Codex app-server")?;
    }
    result
}

struct Wire<R, W> {
    reader: BufReader<R>,
    writer: W,
}

impl<R: AsyncRead + Unpin, W: AsyncWrite + Unpin> Wire<R, W> {
    async fn send(&mut self, message: Value) -> Result<(), &'static str> {
        let mut frame = serde_json::to_vec(&message).map_err(|_| INVALID)?;
        frame.push(b'\n');
        if frame.len() > MAX_FRAME {
            return Err("Codex request too large");
        }
        timeout(RPC_TIMEOUT, self.writer.write_all(&frame))
            .await
            .map_err(|_| TIMEOUT)?
            .map_err(|_| CLOSED)
    }

    async fn receive(&mut self, wait: Duration) -> Result<Value, &'static str> {
        let mut frame = Vec::new();
        let mut limited = (&mut self.reader).take(MAX_FRAME as u64);
        timeout(wait, limited.read_until(b'\n', &mut frame))
            .await
            .map_err(|_| TIMEOUT)?
            .map_err(|_| CLOSED)?;
        if frame.last() != Some(&b'\n') {
            return Err(if frame.len() == MAX_FRAME {
                "Codex response too large"
            } else {
                CLOSED
            });
        }
        let msg: Value = serde_json::from_slice(&frame).map_err(|_| INVALID)?;
        if let Some(id) = msg.get("id") {
            if msg.get("method").is_some() {
                // Refuse *all* server requests, including tool and approval
                // requests. Do not copy any server-provided details into errors.
                self.send(json!({"id":id,"error":{"code":-32601,"message":DENIED}}))
                    .await?;
                return Err(DENIED);
            }
            if msg.get("error").is_some() {
                return Err("Codex app-server rejected request");
            }
            if !msg["result"].is_object() {
                return Err(INVALID);
            }
        } else if !msg["method"].is_string() || msg.get("error").is_some() {
            return Err(INVALID);
        }
        if msg["method"] == "account/updated"
            && (msg["params"]["authMode"] != "chatgpt"
                || !subscription_plan(&msg["params"]["planType"]))
        {
            return Err(LOGIN);
        }
        Ok(msg)
    }

    async fn setup_rpc(
        &mut self,
        id: u64,
        method: &str,
        params: Value,
    ) -> Result<Value, &'static str> {
        self.send(json!({"id":id,"method":method,"params":params}))
            .await?;
        timeout(RPC_TIMEOUT, async {
            loop {
                let mut msg = self.receive(RPC_TIMEOUT).await?;
                if msg["id"] == id {
                    return Ok(msg["result"].take());
                }
                if msg.get("id").is_some() || msg["method"] == "error" {
                    return Err(INVALID);
                }
                // Startup diagnostics and thread/started can precede the reply.
            }
        })
        .await
        .map_err(|_| TIMEOUT)?
    }

    async fn execute(&mut self, job: &Job, started: RecordThread) -> Result<String, &'static str> {
        if job.prompt.trim().is_empty()
            || matches!(job.goal_budget, Some(n) if n==0 || n>i64::MAX as u64)
        {
            return Err("Invalid Codex task");
        }
        self.setup_rpc(
            1,
            "initialize",
            json!({
                "clientInfo":{"name":"yylva","version":env!("CARGO_PKG_VERSION")},
                "capabilities":{"experimentalApi":true}
            }),
        )
        .await?;
        self.send(json!({"method":"initialized"})).await?;

        // Rely on the installed CLI's login. Never request a token or store
        // account data. Check before opening a thread or submitting a prompt.
        {
            let info = self
                .setup_rpc(0, "account/read", json!({"refreshToken":false}))
                .await?;
            if info["requiresOpenaiAuth"] != true
                || info["account"]["type"] != "chatgpt"
                || !subscription_plan(&info["account"]["planType"])
            {
                return Err(LOGIN);
            }
        }
        let write = job.goal_budget.is_some();
        let mut params = json!({
            "cwd":job.cwd.to_str().ok_or("Invalid Codex workspace")?,
            "approvalPolicy":"never",
            "modelProvider":"openai",
            "sandbox":if write {"workspace-write"} else {"read-only"},
            "ephemeral":!write,
            "config":{"sandbox_workspace_write":{
                "writable_roots":[], "network_access":false,
                "exclude_tmpdir_env_var":true, "exclude_slash_tmp":true
            }}
        });
        if let Some(model) = &job.model {
            params["model"] = json!(model);
        }
        let reply = self.setup_rpc(2, "thread/start", params).await?;
        let thread = identifier(&reply["thread"]["id"])?;
        if reply["cwd"].as_str() != job.cwd.to_str()
            || reply["modelProvider"] != "openai"
            || reply["model"].as_str().is_none_or(|model| {
                model.is_empty()
                    || job
                        .model
                        .as_deref()
                        .is_some_and(|requested| model != requested)
            })
            || reply
                .get("runtimeWorkspaceRoots")
                .is_some_and(|roots| roots != &json!([job.cwd]))
            || reply["approvalPolicy"] != "never"
            || !sandbox_matches(&reply["sandbox"], job)
        {
            return Err("Codex workspace or permissions mismatch");
        }
        started(thread)?;
        // Setting an active goal delegates subsequent turns to Codex. Never
        // submit the objective a second time as an ordinary turn.
        let request = match job.goal_budget {
            Some(budget) => json!({"method":"thread/goal/set","id":3,"params":{
                "threadId":thread,"objective":job.prompt,"tokenBudget":budget,"origin":"user","status":"active"
            }}),
            None => json!({"method":"turn/start","id":3,"params":{
                "threadId":thread,"input":[{"type":"text","text":job.prompt}]
            }}),
        };
        self.send(request).await?;
        let mut state = Progress::default();
        // Notifications can race the RPC acknowledgement in either direction.
        let deadline = tokio::time::Instant::now() + RPC_TIMEOUT;
        loop {
            let wait = if state.ack {
                IDLE_TIMEOUT
            } else {
                deadline
                    .checked_duration_since(tokio::time::Instant::now())
                    .ok_or(TIMEOUT)?
            };
            let msg = self.receive(wait).await?;
            state.event(job, thread, &msg)?;
            if state.ack && state.turn_done && (!write || state.goal_done) {
                return state
                    .answer
                    .filter(|s| !s.trim().is_empty())
                    .ok_or("Codex completed without a final answer");
            }
        }
    }
}

// These are the individual ChatGPT plans in the CLI schema. A managed,
// metered, unknown or missing plan needs its own spending policy.
fn subscription_plan(plan: &Value) -> bool {
    matches!(
        plan.as_str(),
        Some("go" | "plus" | "pro" | "prolite" | "promax")
    )
}

fn sandbox_matches(policy: &Value, job: &Job) -> bool {
    if policy.get("networkAccess").is_some_and(|v| v != false) {
        return false;
    }
    if job.goal_budget.is_none() {
        return policy["type"] == "readOnly" && policy.get("writableRoots").is_none();
    }
    policy["type"] == "workspaceWrite"
        && policy["excludeSlashTmp"] == true
        && policy["excludeTmpdirEnvVar"] == true
        && policy.get("writableRoots").is_none_or(|v| {
            v.as_array()
                .is_some_and(|roots| roots.iter().all(|p| p.as_str() == job.cwd.to_str()))
        })
}

fn identifier(value: &Value) -> Result<&str, &'static str> {
    value
        .as_str()
        .filter(|v| {
            !v.is_empty()
                && v.len() <= 128
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
        .ok_or(INVALID)
}

#[derive(Default)]
struct Progress {
    ack: bool,
    turn: Option<String>,
    turn_done: bool,
    goal_done: bool,
    answer: Option<String>,
}

impl Progress {
    fn goal(&mut self, job: &Job, thread: &str, goal: &Value) -> Result<(), &'static str> {
        if job.goal_budget.is_none()
            || goal["threadId"] != thread
            || goal["objective"] != job.prompt
            || goal["tokenBudget"].as_u64() != job.goal_budget
        {
            return Err(INVALID);
        }
        match goal["status"].as_str() {
            Some("complete") => self.goal_done = true,
            Some("active") => (),
            Some("paused") => return Err("Codex goal paused"),
            Some("blocked") => return Err("Codex goal blocked"),
            Some("budgetLimited") => return Err("Codex goal exhausted token budget"),
            Some("usageLimited") => return Err("Codex goal reached usage limit"),
            _ => return Err(INVALID),
        }
        Ok(())
    }

    fn bind(&mut self, id: &Value) -> Result<(), &'static str> {
        let id = identifier(id)?;
        if self.turn.get_or_insert_with(|| id.to_owned()) != id {
            return Err(INVALID);
        }
        Ok(())
    }

    fn item(&mut self, item: &Value) -> Result<(), &'static str> {
        if item["type"] == "agentMessage"
            && item["delivery"].is_null()
            && item["moderation"]["moderated"] != true
            && (item["phase"] == "final_answer" || item["phase"].is_null())
        {
            self.answer = Some(item["text"].as_str().ok_or(INVALID)?.to_owned());
        }
        Ok(())
    }

    fn event(&mut self, job: &Job, thread: &str, msg: &Value) -> Result<(), &'static str> {
        if let Some(id) = msg.get("id") {
            if id != 3 || self.ack {
                return Err(INVALID);
            }
            self.ack = true;
            return if job.goal_budget.is_some() {
                self.goal(job, thread, &msg["result"]["goal"])
            } else {
                let turn = &msg["result"]["turn"];
                if turn["status"] != "inProgress" && turn["status"] != "completed" {
                    return Err("Codex turn failed");
                }
                self.bind(&turn["id"])
            };
        }
        let params = &msg["params"];
        let method = msg["method"].as_str().ok_or(INVALID)?;
        match method {
            "error"
            | "thread/goal/cleared"
            | "thread/closed"
            | "thread/goal/updated"
            | "turn/started"
            | "turn/completed"
            | "item/completed" => (),
            _ => return Ok(()),
        }
        if params["threadId"] != thread {
            return Err(INVALID);
        }
        let turn = &params["turn"];
        match method {
            "thread/goal/updated" => {
                if self.goal_done && params["goal"]["status"] != "complete" {
                    return Err(INVALID);
                }
                self.goal(job, thread, &params["goal"])?;
                if self.goal_done && !params["turnId"].is_null() {
                    self.bind(&params["turnId"])?;
                }
            }
            "turn/started" => {
                if self.turn_done {
                    if job.goal_budget.is_none()
                        || self.goal_done
                        || turn["id"] == self.turn.as_deref().unwrap_or_default()
                    {
                        return Err(INVALID);
                    }
                    self.turn_done = false;
                    self.turn = None;
                    self.answer = None;
                }
                self.bind(&turn["id"])?;
            }
            "item/completed" if !self.turn_done => {
                self.bind(&params["turnId"])?;
                self.item(&params["item"])?;
            }
            "turn/completed" if !self.turn_done => {
                self.bind(&turn["id"])?;
                if turn["status"] != "completed" || !turn["error"].is_null() {
                    return Err("Codex turn failed or interrupted");
                }
                for item in turn["items"].as_array().ok_or(INVALID)? {
                    self.item(item)?;
                }
                self.turn_done = true;
            }
            "error" if params["willRetry"] == true => (),
            _ => return Err("Codex task stopped before completion"),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(budget: Option<u64>) -> Job {
        Job {
            binary: "/unused".into(),
            setpriv: "/unused".into(),
            cwd: "/scratch".into(),
            model: None,
            prompt: "first\nsecond".into(),
            goal_budget: budget,
        }
    }

    fn setup(write: bool) -> Vec<Value> {
        let sandbox = if write {
            json!({"type":"workspaceWrite","excludeSlashTmp":true,"excludeTmpdirEnvVar":true,"writableRoots":[]})
        } else {
            json!({"type":"readOnly"})
        };
        vec![
            json!({"id":1,"result":{}}),
            json!({"id":0,"result":{"requiresOpenaiAuth":true,"account":{"type":"chatgpt","planType":"pro"}}}),
            json!({"id":2,"result":{"thread":{"id":"t"},"cwd":"/scratch","model":"chosen","modelProvider":"openai","approvalPolicy":"never","sandbox":sandbox}}),
        ]
    }

    fn goal(status: &str) -> Value {
        json!({"status":status,"objective":"first\nsecond","threadId":"t","tokenBudget":200})
    }

    fn item(turn: &str, phase: &str, text: &str) -> Value {
        json!({"method":"item/completed","params":{"threadId":"t","turnId":turn,"item":{
            "type":"agentMessage","phase":phase,"text":text}}})
    }

    fn done(turn: &str) -> Value {
        json!({"method":"turn/completed","params":{"threadId":"t","turn":{"id":turn,"status":"completed","items":[]}}})
    }

    async fn exchange(job: &Job, frames: &[Value]) -> (Result<String, &'static str>, Vec<Value>) {
        let data = frames
            .iter()
            .map(|value| format!("{value}\n"))
            .collect::<String>();
        let mut wire = Wire {
            reader: BufReader::new(data.as_bytes()),
            writer: Vec::new(),
        };
        let result = wire
            .execute(
                job,
                Box::new(|id| {
                    assert_eq!(id, "t");
                    Ok(())
                }),
            )
            .await;
        let messages = serde_json::Deserializer::from_slice(&wire.writer)
            .into_iter::<Value>()
            .map(Result::unwrap)
            .collect();
        (result, messages)
    }

    #[tokio::test]
    async fn read_only_uses_one_turn_and_only_its_final_message() {
        let mut frames = setup(false);
        frames.extend([
            item("a", "commentary", "private"),
            json!({"id":3,"result":{"turn":{"id":"a","status":"inProgress"}}}),
            item("a", "partial_answer", "unfinished"),
            item("a", "final_answer", "done"),
            done("a"),
        ]);
        let (result, sent) = exchange(&job(None), &frames).await;
        assert_eq!(result.unwrap(), "done");
        assert_eq!(sent.len(), 5);
        assert_eq!(sent[0]["method"], "initialize");
        assert_eq!(sent[1]["method"], "initialized");
        assert_eq!(sent[2]["method"], "account/read");
        assert_eq!(sent[2]["params"]["refreshToken"], false);
        assert_eq!(sent[3]["params"]["modelProvider"], "openai");
        assert_eq!(sent[3]["params"]["sandbox"], "read-only");
        assert_eq!(sent[3]["params"]["approvalPolicy"], "never");
        assert!(sent[3]["params"].get("model").is_none());
        assert_eq!(sent[4]["method"], "turn/start");
        assert_eq!(sent[4]["params"]["input"][0]["text"], job(None).prompt);
        frames.retain(|frame| frame["params"]["item"]["phase"] != "final_answer");
        assert!(exchange(&job(None), &frames).await.0.is_err());
    }

    #[tokio::test]
    async fn active_goal_spans_turns_without_replaying_the_prompt() {
        let mut task = job(Some(200));
        task.model = Some("chosen".into());
        let mut frames = setup(true);
        frames.extend([
            json!({"id":3,"result":{"goal":goal("active")}}),
            item("a", "final_answer", "not the result"),
            done("a"),
        ]);
        assert_eq!(exchange(&task, &frames).await.0.unwrap_err(), CLOSED);
        frames.extend([
            json!({"method":"turn/started","params":{"threadId":"t","turn":{"id":"b"}}}),
            json!({"method":"thread/goal/updated","params":{"threadId":"t","turnId":"b","goal":goal("complete")}}),
            item("b","final_answer","finished"),
            done("b"),
        ]);
        let (result, sent) = exchange(&task, &frames).await;
        assert_eq!(result.unwrap(), "finished");
        assert_eq!(sent.len(), 5);
        assert_eq!(sent[3]["params"]["model"], "chosen");
        assert_eq!(sent[3]["params"]["sandbox"], "workspace-write");
        assert_eq!(
            sent[4],
            json!({"id":3,"method":"thread/goal/set","params":{
            "objective":task.prompt,"threadId":"t","tokenBudget":200,"status":"active","origin":"user"}})
        );
        // The terminal goal event may also follow turn/completed.
        frames[7..].rotate_left(1);
        assert_eq!(exchange(&task, &frames).await.0.unwrap(), "finished");
    }

    #[tokio::test]
    async fn goal_needs_matching_budget_identity_and_completion() {
        for status in [
            "paused",
            "blocked",
            "budgetLimited",
            "usageLimited",
            "unknown",
        ] {
            let mut frames = setup(true);
            frames.extend([
                json!({"id":3,"result":{"goal":goal("active")}}),
                item("a","final_answer","not complete"),done("a"),
                json!({"method":"thread/goal/updated","params":{"threadId":"t","goal":goal(status)}}),
            ]);
            assert!(exchange(&job(Some(200)), &frames).await.0.is_err());
        }
        let mut state = Progress::default();
        assert!(state.goal(&job(Some(199)), "t", &goal("complete")).is_err());
        assert!(
            state
                .goal(&job(Some(200)), "other", &goal("complete"))
                .is_err()
        );
        state.bind(&json!("first")).unwrap();
        assert!(state.event(&job(None), "t", &done("other")).is_err());
        let mut interrupted = done("first");
        interrupted["params"]["turn"]["status"] = json!("interrupted");
        assert!(state.event(&job(None), "t", &interrupted).is_err());
    }

    #[tokio::test]
    async fn no_prompts_with_api_keys_metered_accounts_or_unrequested_models() {
        for account in [
            Value::Null,
            json!({"type":"apiKey"}),
            json!({"type":"gcp"}),
            json!({"type":"chatgpt","planType":"self_serve_business_usage_based"}),
        ] {
            let mut frames = setup(false);
            frames[1]["result"]["account"] = account;
            let (result, sent) = exchange(&job(None), &frames).await;
            assert_eq!(result.unwrap_err(), LOGIN);
            assert_eq!(sent.len(), 3);
        }
        let mut task = job(Some(200));
        task.model = Some("requested".into());
        let (result, sent) = exchange(&task, &setup(true)).await;
        assert!(result.is_err());
        assert_eq!(sent.len(), 4);
        let mut frames = setup(true);
        frames.insert(
            2,
            json!({"method":"account/updated","params":{"authMode":"apikey"}}),
        );
        assert_eq!(
            exchange(&job(Some(200)), &frames).await.0.unwrap_err(),
            LOGIN
        );
        let mut frames = setup(true);
        frames[2]["result"]["runtimeWorkspaceRoots"] = json!(["/another"]);
        assert_eq!(exchange(&job(Some(200)), &frames).await.1.len(), 4);
    }

    #[tokio::test]
    async fn no_prompt_sent_on_policy_downgrade() {
        for (path, value) in [
            ("/sandbox/type", json!("dangerFullAccess")),
            ("/sandbox/excludeSlashTmp", json!(false)),
            ("/sandbox/writableRoots", json!(["/"])),
            ("/approvalPolicy", json!("on-request")),
            ("/cwd", json!("/other")),
            ("/modelProvider", json!("third-party")),
            ("/model", Value::Null),
        ] {
            let mut frames = setup(true);
            *frames[2]["result"].pointer_mut(path).unwrap() = value;
            let (result, sent) = exchange(&job(Some(200)), &frames).await;
            assert!(result.is_err());
            assert_eq!(sent.len(), 4);
        }
        let mut frames = setup(false);
        frames[2]["result"]["sandbox"]["networkAccess"] = json!(true);
        assert_eq!(exchange(&job(None), &frames).await.1.len(), 4);
    }

    #[tokio::test]
    async fn ignores_foreign_and_moderated_text_as_final_answers() {
        let mut frames = setup(false);
        frames.extend([
            json!({"id":3,"result":{"turn":{"id":"a","status":"inProgress"}}}),
            item("a", "final_answer", "private"),
            done("a"),
        ]);
        frames[4]["params"]["threadId"] = json!("foreign");
        assert_eq!(exchange(&job(None), &frames).await.0.unwrap_err(), INVALID);
        frames[4]["params"]["threadId"] = json!("t");
        frames[4]["params"]["item"]["moderation"] = json!({"moderated":true});
        assert!(exchange(&job(None), &frames).await.0.is_err());
    }

    #[tokio::test]
    async fn rejects_server_requests_and_suppresses_error_payloads() {
        let mut frames = setup(false);
        frames.push(json!({"method":"item/commandExecution/requestApproval","params":{"command":"PRIVATE"},"id":"approval"}));
        let (result, sent) = exchange(&job(None), &frames).await;
        assert_eq!(result.unwrap_err(), DENIED);
        assert_eq!(
            sent.last().unwrap(),
            &json!({"id":"approval","error":{"code":-32601,"message":DENIED}})
        );
        frames[3] = json!({"id":3,"error":{"message":"PRIVATE"}});
        assert!(
            !exchange(&job(None), &frames)
                .await
                .0
                .unwrap_err()
                .contains("PRIVATE")
        );
    }

    #[tokio::test]
    async fn bounds_each_frame_and_rejects_malformed_or_partial_input() {
        for bytes in [
            b"{bad}\n".to_vec(),
            b"{\"id\":1,\"result\":{}}".to_vec(),
            vec![b' '; MAX_FRAME + 10],
        ] {
            let mut wire = Wire {
                reader: BufReader::new(&bytes[..]),
                writer: Vec::new(),
            };
            assert!(wire.receive(RPC_TIMEOUT).await.is_err());
        }
        let (mut peer, stream) = tokio::io::duplex(128);
        peer.write_all(b"{").await.unwrap();
        let mut wire = Wire {
            reader: BufReader::new(stream),
            writer: Vec::new(),
        };
        assert_eq!(
            wire.receive(Duration::from_millis(5)).await.unwrap_err(),
            TIMEOUT
        );
    }
}
