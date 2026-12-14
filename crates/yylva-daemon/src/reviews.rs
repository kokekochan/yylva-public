//! Professional review: exact integrated trees, comments, scoped fixes,
//! idempotent apply/decline/undo. The user's Git index is never staged.

#[cfg(all(test, target_os = "linux"))]
mod crash;
mod journal;
#[cfg(test)]
mod regressions;

use crate::{state, store};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use yylva_core::*;

pub struct ReviewEngine {
    database: Arc<std::path::PathBuf>,
    git: Arc<dyn GitBackend>,
    clock: Arc<dyn Clock>,
}

impl ReviewEngine {
    pub fn new(
        database: Arc<std::path::PathBuf>,
        git: Arc<dyn GitBackend>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            database,
            git,
            clock,
        }
    }

    fn connection(&self) -> Result<rusqlite::Connection, String> {
        rusqlite::Connection::open(&*self.database).map_err(|error| error.to_string())
    }

    fn now(&self) -> Timestamp {
        self.clock.now_millis()
    }

    pub fn get(&self, review_id: &str) -> Result<Review, String> {
        let connection = self.connection()?;
        store::get_review(&connection, review_id)?.ok_or_else(|| "review not found".to_owned())
    }

    pub fn list(&self, run_id: &str) -> Result<Vec<Review>, String> {
        let connection = self.connection()?;
        store::list_reviews(&connection, run_id)
    }

    pub async fn create(&self, run_id: &str) -> Result<Review, String> {
        let mut connection = self.connection()?;
        let run = store::get_run(&connection, run_id)?.ok_or_else(|| "run not found".to_owned())?;
        let current_worktrees: Vec<Worktree> = run
            .tasks
            .iter()
            .filter(|task| !task.worktree_id.is_empty())
            .filter_map(|task| {
                store::get_worktree(&connection, &task.worktree_id)
                    .ok()
                    .flatten()
            })
            .collect();
        if current_worktrees.is_empty() {
            return Err("run has no isolated worktrees to review".to_owned());
        }
        let diff = self
            .git
            .integrate(
                Path::new(&run.workspace),
                &run.base_tree,
                &current_worktrees,
            )
            .await?;
        if diff.files.is_empty() {
            return Err("the run has no changes to review".to_owned());
        }
        let now = self.now();
        let review = Review {
            id: format!("rev-{}", uuid::Uuid::new_v4().simple()),
            run_id: run.id.clone(),
            tree_hash: diff.tree_hash.clone(),
            status: ReviewStatus::Open,
            title: format!("Review: {}", run.goal),
            summary: format!("{} changed file(s)", diff.files.len()),
            comments: Vec::new(),
            created_at: now,
            updated_at: now,
        };
        let patch = combined_patch(&diff);
        let artifact = Artifact {
            id: format!("artifact-{}-diff", review.id),
            run_id: run.id.clone(),
            task_id: String::new(),
            kind: "review_diff".to_owned(),
            name: "integrated.patch".to_owned(),
            path: String::new(),
            metadata: json!({
                "generation": run.generation,
                "base_tree": run.base_tree,
                "tree_hash": diff.tree_hash,
                "patch": patch,
                "diff": diff,
            }),
            created_at: now,
        };
        // Never expose a review without its exact diff and recovery source.
        let tx = journal::write(&mut connection)?;
        store::save_review(&tx, &review)?;
        store::save_artifact(&tx, &artifact)?;
        store::append_event(
            &tx,
            &run.id,
            "review.created",
            &json!({"review": review.id, "tree": review.tree_hash, "files": diff.files.len()}),
            now,
        )?;
        state::bump_revision(&tx)?;
        tx.commit().map_err(|error| error.to_string())?;
        Ok(review)
    }

    pub fn diff(&self, review_id: &str) -> Result<Diff, String> {
        let review = self.get(review_id)?;
        let connection = self.connection()?;
        let artifact = store::get_artifact(&connection, &format!("artifact-{}-diff", review.id))?
            .filter(|artifact| artifact.kind == "review_diff" && artifact.run_id == review.run_id)
            .ok_or_else(|| "review diff artifact is missing".to_owned())?;
        serde_json::from_value(
            artifact
                .metadata
                .get("diff")
                .cloned()
                .unwrap_or(Value::Null),
        )
        .map_err(|error| format!("invalid review diff: {error}"))
    }

    pub fn add_comment(
        &self,
        review_id: &str,
        path: &str,
        line: u32,
        body: &str,
    ) -> Result<ReviewComment, String> {
        validate_relative(path)?;
        if body.trim().is_empty() {
            return Err("comment body is required".to_owned());
        }
        let connection = self.connection()?;
        let review = store::get_review(&connection, review_id)?
            .ok_or_else(|| "review not found".to_owned())?;
        if review.status == ReviewStatus::Applied || review.status == ReviewStatus::Declined {
            return Err("review is closed".to_owned());
        }
        let comment = ReviewComment {
            id: format!("comment-{}", uuid::Uuid::new_v4().simple()),
            review_id: review.id,
            path: path.to_owned(),
            line,
            body: body.trim().to_owned(),
            status: "open".to_owned(),
            created_at: self.now(),
        };
        store::save_review_comment(&connection, &comment)?;
        Ok(comment)
    }

    pub fn comment(&self, review_id: &str, comment_id: &str) -> Result<ReviewComment, String> {
        let connection = self.connection()?;
        let review = store::get_review(&connection, review_id)?
            .ok_or_else(|| "review not found".to_owned())?;
        review
            .comments
            .into_iter()
            .find(|comment| comment.id == comment_id)
            .ok_or_else(|| "comment not found".to_owned())
    }

    pub fn set_comment_status(
        &self,
        review_id: &str,
        comment_id: &str,
        status: &str,
    ) -> Result<ReviewComment, String> {
        let connection = self.connection()?;
        let mut comment = self.comment(review_id, comment_id)?;
        comment.status = status.to_owned();
        store::save_review_comment(&connection, &comment)?;
        Ok(comment)
    }

    pub fn update_status(&self, review_id: &str, status: ReviewStatus) -> Result<Review, String> {
        let mut connection = self.connection()?;
        let tx = journal::write(&mut connection)?;
        journal::ensure_idle(&tx, review_id)?;
        let mut review =
            store::get_review(&tx, review_id)?.ok_or_else(|| "review not found".to_owned())?;
        if matches!(status, ReviewStatus::Applied | ReviewStatus::Declined) {
            return Err("use the dedicated apply/decline operation".to_owned());
        }
        if review.status == ReviewStatus::Applied {
            return Err("applied review must be undone before changing status".to_owned());
        }
        review.status = status;
        review.updated_at = self.now();
        store::save_review(&tx, &review)?;
        store::append_event(
            &tx,
            &review.run_id,
            "review.status",
            &json!({"review": review.id, "status": status}),
            self.now(),
        )?;
        state::bump_revision(&tx)?;
        tx.commit().map_err(|error| error.to_string())?;
        Ok(review)
    }
}

fn validate_relative(path: &str) -> Result<(), String> {
    if path.is_empty()
        || path.starts_with('/')
        || path
            .split(['/', '\\'])
            .any(|component| component == ".." || component == ".")
    {
        return Err(format!("unsafe review path: {path}"));
    }
    Ok(())
}

fn combined_patch(diff: &Diff) -> String {
    let mut patch = String::new();
    for file in &diff.files {
        if !file.patch.is_empty() {
            patch.push_str(&file.patch);
            if !patch.ends_with('\n') {
                patch.push('\n');
            }
        }
    }
    patch
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;

    fn repo() -> (tempfile::TempDir, PathBuf) {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("repo");
        std::fs::create_dir(&path).expect("repo");
        for args in [
            &["init", "-q"][..],
            &["config", "user.email", "test@example.com"][..],
            &["config", "user.name", "Test"][..],
        ] {
            Command::new("git")
                .args(args)
                .current_dir(&path)
                .status()
                .expect("git");
        }
        std::fs::write(path.join("a.txt"), "a\n").expect("a");
        std::fs::write(path.join("b.txt"), "b\n").expect("b");
        Command::new("git")
            .args(["add", "."])
            .current_dir(&path)
            .status()
            .expect("add");
        Command::new("git")
            .args(["commit", "-q", "-m", "base"])
            .current_dir(&path)
            .status()
            .expect("commit");
        (directory, path)
    }

    fn seed_run(database: &std::path::Path, repo: &Path, worktrees: Vec<Worktree>) -> Run {
        let mut run = Run {
            id: "run-review".to_owned(),
            goal: "Review feature".to_owned(),
            mode: "team".to_owned(),
            status: RunStatus::Done,
            phase: "done".to_owned(),
            revision: 3,
            generation: 0,
            workspace: repo.to_string_lossy().into_owned(),
            repository_root: repo.to_string_lossy().into_owned(),
            base_head: String::new(),
            base_tree: String::new(),
            dirty_snapshot: String::new(),
            roles: RoleAssignment::default(),
            budget: 0,
            concurrency: 2,
            max_attempts: 2,
            plan: None,
            tasks: Vec::new(),
            sessions: Vec::new(),
            approved_revision: None,
            result: String::new(),
            error: String::new(),
            created_at: 1,
            updated_at: 1,
        };
        for (index, worktree) in worktrees.iter().enumerate() {
            run.tasks.push(Task {
                id: format!("task-{index}"),
                title: format!("Task {index}"),
                description: String::new(),
                depends: Vec::new(),
                files: Vec::new(),
                acceptance: Vec::new(),
                role: "executor".to_owned(),
                status: TaskStatus::Done,
                attempts: 1,
                verify_attempts: 1,
                session_id: String::new(),
                worktree_id: worktree.id.clone(),
                result: String::new(),
                verdict: "PASS".to_owned(),
                error: String::new(),
            });
        }
        crate::state::initialize_database(database).expect("db");
        let connection = rusqlite::Connection::open(database).expect("open");
        store::create_run(&connection, &run).expect("create");
        for worktree in worktrees {
            store::save_worktree(&connection, &worktree).expect("worktree");
        }
        run
    }

    pub(super) async fn fixture() -> (tempfile::TempDir, PathBuf, ReviewEngine, Review) {
        let (directory, repo_path) = repo();
        let git = yylva_git::GitCli::new();
        let snapshot = git.snapshot(&repo_path).await.expect("snapshot");
        let worktree_path = directory.path().join("wt");
        let worktree = git
            .create_worktree(&WorktreeSpec {
                run_id: "run-review".to_owned(),
                task_id: "task-0".to_owned(),
                repository: repo_path.to_string_lossy().into_owned(),
                base_head: snapshot.head.clone(),
                branch: "yylva/review/task-0".to_owned(),
                path: worktree_path.to_string_lossy().into_owned(),
            })
            .await
            .expect("worktree");
        std::fs::write(worktree_path.join("a.txt"), "a changed\n").expect("a change");
        std::fs::write(worktree_path.join("b.txt"), "b changed\n").expect("b change");
        std::fs::write(worktree_path.join("c.txt"), "c\n").expect("c");

        let database = directory.path().join("state/yylva").join(DATABASE_FILE);
        let mut run = seed_run(&database, &repo_path, vec![worktree.clone()]);
        run.base_head = snapshot.head.clone();
        run.base_tree = snapshot.tree.clone();
        let connection = rusqlite::Connection::open(&database).expect("open");
        connection
            .execute(
                "UPDATE runs SET base_head=?2, base_tree=?3 WHERE id=?1",
                rusqlite::params![run.id, run.base_head, run.base_tree],
            )
            .expect("base");
        drop(connection);

        let engine = ReviewEngine::new(
            Arc::new(database),
            Arc::new(git),
            Arc::new(ManualClock::new(10)),
        );
        let review = engine.create(&run.id).await.expect("review");
        (directory, repo_path, engine, review)
    }

    #[tokio::test]
    async fn multi_file_review_applies_and_undoes_exactly() {
        let (_directory, repo_path, engine, review) = fixture().await;
        let diff = engine.diff(&review.id).expect("diff");
        assert_eq!(diff.files.len(), 3);
        assert!(diff.files.iter().all(|file| !file.patch.is_empty()));

        let applied = engine
            .apply(&ApplyRequest {
                review_id: review.id.clone(),
                tree_hash: review.tree_hash.clone(),
                patch: String::new(),
                request_id: "apply-1".to_owned(),
            })
            .await
            .expect("apply");
        assert_eq!(applied["review"]["status"], "applied");
        assert_eq!(
            std::fs::read_to_string(repo_path.join("a.txt")).expect("a"),
            "a changed\n"
        );
        assert_eq!(
            std::fs::read_to_string(repo_path.join("b.txt")).expect("b"),
            "b changed\n"
        );
        let replay = engine
            .apply(&ApplyRequest {
                review_id: review.id.clone(),
                tree_hash: review.tree_hash.clone(),
                patch: String::new(),
                request_id: "apply-1".to_owned(),
            })
            .await
            .expect("replay");
        assert_eq!(replay, applied);

        engine.undo(&review.id, "undo-1").await.expect("undo");
        assert_eq!(
            std::fs::read_to_string(repo_path.join("a.txt")).expect("a"),
            "a\n"
        );
        assert_eq!(
            std::fs::read_to_string(repo_path.join("b.txt")).expect("b"),
            "b\n"
        );
        assert!(!repo_path.join("c.txt").exists());
        assert_eq!(
            engine.get(&review.id).expect("review").status,
            ReviewStatus::Approved
        );
    }

    #[test]
    fn rejects_unsafe_comment_paths() {
        let (directory, _repo) = repo();
        let database = directory.path().join("yylva.db");
        crate::state::initialize_database(&database).expect("db");
        assert!(validate_relative("../secret").is_err());
        assert!(validate_relative("/etc/passwd").is_err());
        assert!(validate_relative("src/main.rs").is_ok());
    }
}
