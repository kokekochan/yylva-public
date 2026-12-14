//! Local asynchronous Codex jobs. Persist intent before spawning, never replay a
//! job after restart. Only the daemon's approved executor gets a writable goal.
mod sessions;
mod transport;

use sessions::Sessions;

use crate::state::now_millis;
use async_trait::async_trait;
use serde_json::Value;
use std::{
    collections::HashMap,
    env,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::task::JoinHandle;
use transport::{Job, RecordThread};
use yylva_core::{
    BackendError, BackendPlan, ContinueSessionRequest, ContinueSessionResponse,
    CreateSessionRequest, CreateSessionResponse, ExecutionBackend, Run, RunSession, RunStatus,
    SessionListResponse, SessionMessagesResponse, SessionPurpose, SessionSummary, Task, TaskStatus,
    Worktree,
};

type ResultB<T> = Result<T, BackendError>;

pub struct CodexBackend {
    binary: PathBuf,
    setpriv: PathBuf,
    model: Option<String>,
    budget: u64,
    timeout: Duration,
    worktrees: PathBuf,
    sessions: Arc<Sessions>,
    workers: Arc<Mutex<HashMap<String, JoinHandle<()>>>>,
}

fn bounded(key: &str, default: u64, max: u64) -> Result<u64, String> {
    match env::var(key) {
        Err(env::VarError::NotPresent) => Ok(default),
        value => value
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|v| (1..=max).contains(v))
            .ok_or_else(|| format!("{key} must be 1..={max}")),
    }
}

fn local(device: &str) -> ResultB<()> {
    if device == "local" {
        Ok(())
    } else {
        Err(BackendError::unsupported("remote Codex devices"))
    }
}

/// The run protocol has no per-run backend field. A different backend must
/// not take over a stored approval or poll another provider after a restart.
pub(crate) fn check_profile(path: &Path, use_codex: bool) -> Result<(), String> {
    let db = rusqlite::Connection::open(path).map_err(|e| e.to_string())?;
    let (codex, history): (bool, bool) = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM meta WHERE key='codex_profile'),
         EXISTS(SELECT 1 FROM runs) OR EXISTS(SELECT 1 FROM sessions)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
    if codex != use_codex && history {
        return Err("Codex and other backends require separate state profiles. Use the original backend or a fresh XDG_STATE_HOME.".into());
    }
    if codex && !use_codex {
        db.execute("DELETE FROM meta WHERE key='codex_profile'", [])
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn executable(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|p| p.is_absolute())
        .map(|p| p.join(name))
        .find(|p| {
            p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

impl CodexBackend {
    pub fn from_env(state_dir: PathBuf) -> Result<Self, String> {
        let binary = match env::var_os("YYLVA_CODEX_BIN") {
            Some(path) if Path::new(&path).is_absolute() => PathBuf::from(path),
            Some(_) => return Err("YYLVA_CODEX_BIN must be absolute".into()),
            None => executable("codex").ok_or("codex executable not found on PATH")?,
        };
        if !binary
            .metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        {
            return Err("YYLVA_CODEX_BIN must name an executable file".into());
        }
        let setpriv = executable("setpriv")
            .ok_or("Codex tasks require util-linux setpriv to stop on daemon exit")?;
        Ok(Self {
            binary,
            setpriv,
            model: env::var("YYLVA_CODEX_MODEL")
                .ok()
                .filter(|s| !s.trim().is_empty()),
            budget: bounded("YYLVA_CODEX_GOAL_TOKENS", 100_000, 10_000_000)?,
            timeout: Duration::from_secs(bounded("YYLVA_CODEX_TIMEOUT_SECS", 43_200, 86_400)?),
            worktrees: state_dir.join("worktrees"),
            sessions: Arc::new(
                Sessions::recover(state_dir.join(yylva_core::DATABASE_FILE))
                    .map_err(|e| e.to_string())?,
            ),
            workers: Default::default(),
        })
    }

    fn job(
        &self,
        cwd: PathBuf,
        prompt: &str,
        model: Option<&str>,
        goal_budget: Option<u64>,
    ) -> ResultB<Job> {
        // Codex trims a goal and enforces a 4,000 Unicode scalar limit.
        // Never truncate the work that the owner actually approved.
        let prompt = prompt.trim();
        if prompt.is_empty() || (goal_budget.is_some() && prompt.chars().count() > 4_000) {
            return Err(BackendError::failed(
                "Codex needs a nonempty prompt and goals of at most 4,000 characters",
            ));
        }
        let model = model
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or(self.model.as_deref());
        if model.is_some_and(|s| {
            s.len() > 128
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.:/".contains(&b))
        }) {
            return Err(BackendError::failed("invalid Codex model"));
        }
        Ok(Job {
            binary: self.binary.clone(),
            setpriv: self.setpriv.clone(),
            cwd,
            prompt: prompt.to_owned(),
            model: model.map(str::to_owned),
            goal_budget,
        })
    }

    async fn task_job(&self, run: &Run, task: &Task, wt: &Worktree, prompt: &str) -> ResultB<Job> {
        let invalid = || {
            BackendError::failed(
                "Codex writes require an approved run and its isolated active worktree",
            )
        };
        let cwd = Path::new(&wt.path).canonicalize().map_err(|_| invalid())?;
        let (model, budget) = match task.role.as_str() {
            "verifier" => (&run.roles.verifier, None),
            "orchestrator" => (&run.roles.orchestrator, None),
            "executor" => {
                let plan = run.plan.as_ref().ok_or_else(invalid)?;
                let repository = Path::new(&run.repository_root)
                    .canonicalize()
                    .map_err(|_| invalid())?;
                let workspace = Path::new(&run.workspace)
                    .canonicalize()
                    .map_err(|_| invalid())?;
                let root = self.worktrees.canonicalize().map_err(|_| invalid())?;
                let active = run
                    .tasks
                    .iter()
                    .find(|t| t.id == task.id)
                    .ok_or_else(invalid)?;
                let expected = crate::runs::worktree_spec(&root, run, task, active.attempts);
                if !matches!(run.mode.as_str(), "pair" | "team" | "boost")
                    || run.status != RunStatus::Running
                    || run.approved_revision != Some(plan.revision)
                    || wt.status != "active"
                    || wt.run_id != run.id
                    || wt.task_id != task.id
                    || active.status != TaskStatus::Running
                    || active.worktree_id != wt.id
                    || active.role != "executor"
                    || active.attempts == 0
                    || wt.path != expected.path
                    || wt.branch != expected.branch
                    || wt.base_head != run.base_head
                    || wt.base_tree != run.base_tree
                    || cwd != Path::new(&wt.path)
                    || !cwd.starts_with(&root)
                    || root != self.worktrees
                    || cwd.starts_with(&repository)
                    || repository.starts_with(&cwd)
                    || cwd.starts_with(&workspace)
                    || workspace.starts_with(&cwd)
                {
                    return Err(invalid());
                }
                yylva_git::workspace::verify_linked_worktree(&repository, wt)
                    .await
                    .map_err(|_| invalid())?;
                (&run.roles.executor, Some(self.budget))
            }
            _ => return Err(BackendError::unsupported("unknown Codex task role")),
        };
        self.job(cwd, prompt, Some(model), budget)
    }

    fn launch(
        &self,
        job: Job,
        execution: Option<(String, String, u64)>,
    ) -> ResultB<SessionSummary> {
        self.launch_with(job, execution, transport::run)
    }

    fn launch_with<F>(
        &self,
        job: Job,
        execution: Option<(String, String, u64)>,
        runner: impl FnOnce(Job, RecordThread) -> F + Send + 'static,
    ) -> ResultB<SessionSummary>
    where
        F: std::future::Future<Output = Result<String, &'static str>> + Send + 'static,
    {
        let mut workers = self
            .workers
            .lock()
            .map_err(|_| BackendError::failed("Codex workers unavailable"))?;
        let id = format!("codex-{}", uuid::Uuid::new_v4());
        let now = now_millis();
        let summary = SessionSummary {
            id: id.clone(),
            title: "Codex run".into(),
            workspace: Some(job.cwd.to_string_lossy().into_owned()),
            agent: Some("codex".into()),
            model: job.model.clone(),
            parent_id: None,
            device_id: "local".into(),
            created_at: now,
            updated_at: now,
            status: "running".into(),
        };
        self.sessions.reserve(&summary, execution)?;
        let sessions = self.sessions.clone();
        let registry = Arc::downgrade(&self.workers);
        let timeout = self.timeout;
        let worker = tokio::spawn(async move {
            let journal = sessions.clone();
            let key = id.clone();
            let record = Box::new(move |thread: &str| journal.record_thread(&key, thread));
            let (status, output) = match tokio::time::timeout(timeout, runner(job, record)).await {
                Ok(Ok(text)) if !text.trim().is_empty() && text.len() <= 1024 * 1024 => {
                    ("completed", Ok(text))
                }
                Ok(Ok(_)) => ("failed", Err("Empty or oversized Codex final answer")),
                Ok(Err(reason)) => ("failed", Err(reason)),
                Err(_) => ("interrupted", Err("Codex task reached its time limit")),
            };
            if sessions.finish(&id, status, output).is_err() {
                tracing::error!("could not persist Codex outcome");
                let _ = sessions.finish(&id, "interrupted", Err("Codex result unavailable"));
            }
            if let Some(registry) = registry.upgrade()
                && let Ok(mut workers) = registry.lock()
            {
                workers.remove(&id);
            }
        });
        workers.insert(summary.id.clone(), worker);
        Ok(summary)
    }
}

fn missing() -> BackendError {
    BackendError::failed("unknown Codex session")
}

#[async_trait]
impl ExecutionBackend for CodexBackend {
    fn id(&self) -> &str {
        "codex"
    }

    async fn start_plan(&self, goal: &str, workspace: &Path) -> ResultB<BackendPlan> {
        self.start_plan_with_model(goal, workspace, None, None)
            .await
    }
    async fn start_plan_with_prompt(
        &self,
        goal: &str,
        workspace: &Path,
        prompt: &str,
    ) -> ResultB<BackendPlan> {
        self.start_plan_with_model(goal, workspace, Some(prompt), None)
            .await
    }
    async fn start_plan_with_model(
        &self,
        goal: &str,
        workspace: &Path,
        prompt: Option<&str>,
        model: Option<Value>,
    ) -> ResultB<BackendPlan> {
        let cwd = workspace
            .canonicalize()
            .map_err(|_| BackendError::failed("invalid Codex workspace"))?;
        let prompt = prompt
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Plan only. Do not edit files. Ask about missing priorities, scope, constraints, ownership and tests. Use prior answers.\nGoal: {goal}"));
        let job = self.job(cwd, &prompt, model.as_ref().and_then(Value::as_str), None)?;
        Ok(BackendPlan {
            session_id: self.launch(job, None)?.id,
        })
    }
    async fn execute_task(
        &self,
        run: &Run,
        task: &Task,
        worktree: &Worktree,
        prompt: &str,
    ) -> ResultB<RunSession> {
        let job = self.task_job(run, task, worktree, prompt).await?;
        let execution = job
            .goal_budget
            .map(|_| (run.id.clone(), task.id.clone(), run.generation));
        let summary = self.launch(job, execution)?;
        Ok(RunSession {
            session_id: summary.id,
            purpose: SessionPurpose::Execute,
            task_id: task.id.clone(),
            attempt: run
                .tasks
                .iter()
                .find(|t| t.id == task.id)
                .map_or(task.attempts, |t| t.attempts),
            generation: run.generation,
            device_id: summary.device_id,
            model: summary.model.unwrap_or_default(),
            created_at: summary.created_at,
        })
    }
    async fn list_sessions(
        &self,
        device: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> ResultB<SessionListResponse> {
        local(device)?;
        self.sessions.list(limit, cursor)
    }
    async fn session_action(
        &self,
        device: &str,
        id: &str,
        action: &yylva_core::SessionAction,
    ) -> ResultB<Value> {
        local(device)?;
        if !matches!(action, yylva_core::SessionAction::Get {}) {
            return Err(BackendError::unsupported("Codex session action"));
        }
        self.sessions.get(id)
    }
    async fn session_messages(
        &self,
        device: &str,
        id: &str,
        limit: u32,
        _order: &str,
    ) -> ResultB<SessionMessagesResponse> {
        local(device)?;
        let messages = self.sessions.messages(id, limit)?;
        Ok(SessionMessagesResponse {
            messages,
            cursor: None,
            revision: 0,
        })
    }
    async fn cancel_session(&self, device: &str, id: &str) -> ResultB<()> {
        local(device)?;
        self.sessions.get(id)?;
        let worker = self
            .workers
            .lock()
            .map_err(|_| BackendError::failed("Codex workers unavailable"))?
            .remove(id);
        if let Some(worker) = worker {
            worker.abort();
            let _ = worker.await;
        }
        self.sessions
            .finish(id, "cancelled", Err("Codex session cancelled"))
    }
    async fn create_session(
        &self,
        _device: &str,
        _request: &CreateSessionRequest,
    ) -> ResultB<CreateSessionResponse> {
        Err(BackendError::unsupported("direct Codex sessions"))
    }
    async fn continue_session(
        &self,
        _device: &str,
        _request: &ContinueSessionRequest,
    ) -> ResultB<ContinueSessionResponse> {
        Err(BackendError::unsupported("direct Codex prompts"))
    }
    async fn catalog(
        &self,
        _device: &str,
        _kind: &str,
        _directory: Option<&str>,
    ) -> ResultB<Value> {
        Err(BackendError::unsupported("Codex catalog"))
    }
    async fn server_info(&self, _device: &str) -> ResultB<Value> {
        Err(BackendError::unsupported("Codex server info"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn backend(root: &Path) -> CodexBackend {
        let path = root.join(yylva_core::DATABASE_FILE);
        crate::state::initialize_database(&path).unwrap();
        CodexBackend {
            binary: PathBuf::from("/nonexistent/fake-codex"),
            setpriv: PathBuf::from("/nonexistent/fake-setpriv"),
            model: Some("fallback".into()),
            budget: 100_000,
            timeout: Duration::from_secs(60),
            worktrees: root.join("worktrees"),
            sessions: Arc::new(Sessions::recover(path).unwrap()),
            workers: Default::default(),
        }
    }

    #[test]
    fn goal_limits_count_characters_and_never_truncate_the_plan() {
        let dir = tempfile::tempdir().unwrap();
        let backend = backend(dir.path());
        let job = |s: &str| backend.job(dir.path().into(), s, None, Some(1));
        assert!(job("  ").is_err());
        let text = "🍃".repeat(4_000);
        assert_eq!(job(&format!("  {text}\n")).unwrap().prompt, text);
        assert!(job(&format!("{text}!")).is_err());
    }

    #[tokio::test]
    async fn only_approved_isolated_executors_receive_goals() {
        use yylva_core::GitBackend;
        use yylva_git::GitCli;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let backend = backend(&root);
        let primary = root.join("primary");
        fs::create_dir_all(&primary).unwrap();
        for args in [
            &["init", "-q"][..],
            &[
                "-c",
                "user.name=fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "commit",
                "--allow-empty",
                "-q",
                "-m",
                "base",
            ],
        ] {
            assert!(
                std::process::Command::new("git")
                    .current_dir(&primary)
                    .env("GIT_CONFIG_NOSYSTEM", "1")
                    .env("HOME", &root)
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let git = GitCli::new();
        let base = git.snapshot(&primary).await.unwrap();
        let mut run:Run=serde_json::from_value(json!({
            "id":"run","goal":"test","mode":"pair","status":"running","phase":"execute","revision":4,
            "generation":1,"workspace":primary,"repository_root":primary,
            "base_head":base.head,"base_tree":base.tree,"dirty_snapshot":"",
            "roles":{"executor":"chosen"},"created_at":1,"updated_at":2,
            "plan":{"goal":"test","tasks":[],"revision":2,"graph_hash":"hash"},
            "tasks":[{"id":"task","role":"executor","title":"task","description":"",
                      "status":"running","worktree_id":"wt","attempts":1}]
        })).unwrap();
        let mut task = run.tasks[0].clone();
        let spec = crate::runs::worktree_spec(&backend.worktrees, &run, &task, 1);
        let mut wt = git.create_worktree(&spec).await.unwrap();
        run.tasks[0].worktree_id.clone_from(&wt.id);
        assert!(backend.task_job(&run, &task, &wt, "x").await.is_err());
        run.approved_revision = Some(1);
        assert!(backend.task_job(&run, &task, &wt, "x").await.is_err());
        run.approved_revision = Some(2);
        let job = backend.task_job(&run, &task, &wt, "x").await.unwrap();
        assert_eq!(job.model.as_deref(), Some("chosen"));
        assert_eq!(job.goal_budget, Some(100_000));
        run.tasks[0].attempts = 2;
        assert!(backend.task_job(&run, &task, &wt, "x").await.is_err());
        run.tasks[0].attempts = 1;
        run.mode = "plan".into();
        assert!(backend.task_job(&run, &task, &wt, "x").await.is_err());
        run.mode = "pair".into();
        wt.status = "direct".into();
        assert!(backend.task_job(&run, &task, &wt, "x").await.is_err());
        wt.status = "active".into();
        wt.path = primary.to_string_lossy().into_owned();
        assert!(backend.task_job(&run, &task, &wt, "x").await.is_err());
        let alias = backend.worktrees.join("alias");
        std::os::unix::fs::symlink(&primary, &alias).unwrap();
        wt.path = alias.to_string_lossy().into_owned();
        assert!(backend.task_job(&run, &task, &wt, "x").await.is_err());
        for role in ["verifier", "orchestrator"] {
            task.role = role.into();
            let job = backend.task_job(&run, &task, &wt, "x").await.unwrap();
            assert_eq!(job.goal_budget, None);
            assert_eq!(job.model.as_deref(), Some("fallback"));
        }
    }

    async fn wait_for(backend: &CodexBackend, id: &str, status: &str) {
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let session = backend
                    .session_action("local", id, &yylva_core::SessionAction::Get {})
                    .await
                    .unwrap();
                if session["status"] == status {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap()
    }
    fn job(b: &CodexBackend) -> Job {
        b.job(b.worktrees.clone(), "raw prompt never stored", None, None)
            .unwrap()
    }

    #[tokio::test]
    async fn stores_only_private_redacted_final_and_recovers_it() {
        let temp = tempfile::tempdir().unwrap();
        let b = backend(temp.path());
        let summary = b
            .launch_with(job(&b), None, |job, tx| async move {
                assert!(job.goal_budget.is_none());
                tx("thread-123")?;
                Ok("result Bearer fictional-secret".into())
            })
            .unwrap();
        let id = &summary.id;
        wait_for(&b, id, "completed").await;
        let db = rusqlite::Connection::open(&b.sessions.0).unwrap();
        let saved: String = db
            .query_row(
                "SELECT request || result FROM operations WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(saved.contains("thread-123"));
        assert!(!saved.contains("fictional-secret") && !saved.contains("raw prompt"));
        let restarted = backend(temp.path());
        let messages = restarted
            .session_messages("local", id, 20, "desc")
            .await
            .unwrap();
        assert_eq!(messages.messages[0].text, "result Bearer [redacted]");
        assert_eq!(
            restarted
                .list_sessions("local", 10, None)
                .await
                .unwrap()
                .sessions
                .len(),
            1
        );
        assert!(
            restarted
                .session_messages("remote", id, 20, "desc")
                .await
                .is_err()
        );
    }

    async fn pending(_: Job, tx: RecordThread) -> Result<String, &'static str> {
        tx("thread-in-progress")?;
        std::future::pending().await
    }

    #[tokio::test]
    async fn restart_marks_unfinished_work_interrupted_and_blocks_duplicate() {
        let temp = tempfile::tempdir().unwrap();
        let b = backend(temp.path());
        let key = Some(("run".into(), "task".into(), 0));
        let s = b.launch_with(job(&b), key.clone(), pending).unwrap();
        // Simulate process loss after intent, before terminal persistence.
        b.workers.lock().unwrap()[&s.id].abort();
        let restarted = backend(temp.path());
        wait_for(&restarted, &s.id, "interrupted").await;
        assert!(
            restarted
                .launch_with(job(&restarted), key, pending)
                .is_err()
        );
    }

    #[tokio::test]
    async fn cancellation_and_deadline_are_terminal() {
        let temp = tempfile::tempdir().unwrap();
        let mut b = backend(temp.path());
        let s = b.launch_with(job(&b), None, pending).unwrap();
        tokio::task::yield_now().await;
        b.cancel_session("local", &s.id).await.unwrap();
        b.cancel_session("local", &s.id).await.unwrap();
        wait_for(&b, &s.id, "cancelled").await;
        b.timeout = Duration::from_millis(5);
        let other = b.launch_with(job(&b), None, pending).unwrap();
        wait_for(&b, &other.id, "interrupted").await;
        wait_for(&backend(temp.path()), &s.id, "cancelled").await;
    }
}
