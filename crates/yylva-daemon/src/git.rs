//! Git workspace routes: status, structured diffs, selective staging, commit,
//! branch switch, ff-only pull, safe push, worktree management, and PR create/edit.

#[cfg(test)]
use crate::state;
use crate::{AppState, authorized, error_response, journal, unauthorized, validate_workspace};
use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use serde::Deserialize;
use std::path::PathBuf;
use yylva_git::workspace;

#[derive(Deserialize, serde::Serialize)]
pub(crate) struct WorkspaceQuery {
    workspace: String,
}

#[derive(Deserialize, serde::Serialize)]
pub(crate) struct DiffQuery {
    workspace: String,
    #[serde(default)]
    mode: String,
}

#[derive(Deserialize, serde::Serialize)]
pub(crate) struct PathsRequest {
    workspace: String,
    paths: Vec<String>,
    #[serde(default)]
    expected_head: Option<String>,
    #[serde(default)]
    expected_index_hash: Option<String>,
    #[serde(default)]
    request_id: String,
}

#[derive(Deserialize, serde::Serialize)]
pub(crate) struct CommitRequest {
    workspace: String,
    message: String,
    #[serde(default)]
    expected_head: Option<String>,
    #[serde(default)]
    expected_index_hash: Option<String>,
    #[serde(default)]
    request_id: String,
}

#[derive(Deserialize, serde::Serialize)]
pub(crate) struct SwitchRequest {
    workspace: String,
    branch: String,
    #[serde(default)]
    create: bool,
    #[serde(default)]
    expected_head: Option<String>,
    #[serde(default)]
    request_id: String,
}

#[derive(Deserialize, serde::Serialize)]
pub(crate) struct SyncRequest {
    workspace: String,
    #[serde(default)]
    expected_head: Option<String>,
    #[serde(default)]
    request_id: String,
}

#[derive(Deserialize, serde::Serialize)]
pub(crate) struct AddWorktreeRequest {
    workspace: String,
    path: String,
    branch: String,
    #[serde(default)]
    request_id: String,
}

#[derive(Deserialize, serde::Serialize)]
pub(crate) struct RemoveWorktreeRequest {
    workspace: String,
    path: String,
    #[serde(default)]
    request_id: String,
}

#[derive(Deserialize, serde::Serialize)]
pub(crate) struct CreatePrRequest {
    workspace: String,
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default = "default_true")]
    draft: bool,
    #[serde(default)]
    expected_head: Option<String>,
    #[serde(default)]
    request_id: String,
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize, serde::Serialize)]
pub(crate) struct EditPrRequest {
    workspace: String,
    number: u64,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    expected_repo: Option<String>,
    #[serde(default)]
    request_id: String,
}

type GitResult<T = serde_json::Value> = axum::response::Result<Json<T>>;

fn checked_workspace(
    headers: &HeaderMap,
    state: &AppState,
    workspace: &str,
) -> axum::response::Result<PathBuf> {
    if !authorized(headers, &state.token) {
        return Err(unauthorized().into());
    }
    validate_workspace(workspace)
        .map_err(|error| error_response(StatusCode::BAD_REQUEST, error).into())
}

/// Reserve the client key before polling the mutation. A crash or uncertain
/// remote failure must never turn a retry into a second commit, push or PR.
async fn mutate(
    database: &std::path::Path,
    id: &str,
    action: &str,
    request: &impl serde::Serialize,
    operation: impl Future<Output = Result<yylva_core::GitMutationResponse, String>>,
) -> GitResult {
    let connection =
        rusqlite::Connection::open(database).map_err(|_| journal::Failure::Unavailable)?;
    let intent = match journal::begin(&connection, "git", id, action, request)? {
        journal::Start::Replay(value) => return Ok(Json(value)),
        journal::Start::New(intent) => intent,
    };
    let result = operation.await.map_err(map_git_error)?;
    let value = serde_json::to_value(result).map_err(|_| journal::Failure::Unavailable)?;
    intent.finish(&connection, &value, |_| Ok(()))?;
    Ok(Json(value))
}

fn map_git_error(error: String) -> Response {
    let status = if error.starts_with("stale ")
        || error.starts_with("refusing ")
        || error.starts_with("wrong-repo ")
    {
        StatusCode::CONFLICT
    } else {
        StatusCode::BAD_REQUEST
    };
    error_response(status, error)
}

pub(crate) async fn status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<WorkspaceQuery>,
) -> GitResult<yylva_core::GitStatusResponse> {
    let root = checked_workspace(&headers, &state, &query.workspace)?;
    Ok(Json(workspace::status(&root).await.map_err(map_git_error)?))
}

pub(crate) async fn diff(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<DiffQuery>,
) -> GitResult<yylva_core::GitDiffResponse> {
    let root = checked_workspace(&headers, &state, &query.workspace)?;
    Ok(Json(
        workspace::diff(&root, query.mode.trim())
            .await
            .map_err(map_git_error)?,
    ))
}

pub(crate) async fn branches(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<WorkspaceQuery>,
) -> GitResult<yylva_core::GitBranchesResponse> {
    let root = checked_workspace(&headers, &state, &query.workspace)?;
    Ok(Json(
        workspace::branches(&root).await.map_err(map_git_error)?,
    ))
}

pub(crate) async fn worktrees(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<WorkspaceQuery>,
) -> GitResult<yylva_core::GitWorktreesResponse> {
    let root = checked_workspace(&headers, &state, &query.workspace)?;
    Ok(Json(
        workspace::worktrees(&root).await.map_err(map_git_error)?,
    ))
}

pub(crate) async fn stage(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<PathsRequest>,
) -> GitResult {
    let root = checked_workspace(&headers, &state, &req.workspace)?;
    mutate(
        &state.database,
        &req.request_id,
        "git.stage",
        &req,
        workspace::stage(
            &root,
            &req.paths,
            req.expected_head.as_deref(),
            req.expected_index_hash.as_deref(),
        ),
    )
    .await
}

pub(crate) async fn unstage(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<PathsRequest>,
) -> GitResult {
    let root = checked_workspace(&headers, &state, &req.workspace)?;
    mutate(
        &state.database,
        &req.request_id,
        "git.unstage",
        &req,
        workspace::unstage(
            &root,
            &req.paths,
            req.expected_head.as_deref(),
            req.expected_index_hash.as_deref(),
        ),
    )
    .await
}

pub(crate) async fn commit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CommitRequest>,
) -> GitResult {
    let root = checked_workspace(&headers, &state, &req.workspace)?;
    mutate(
        &state.database,
        &req.request_id,
        "git.commit",
        &req,
        workspace::commit(
            &root,
            &req.message,
            req.expected_head.as_deref(),
            req.expected_index_hash.as_deref(),
        ),
    )
    .await
}

pub(crate) async fn switch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<SwitchRequest>,
) -> GitResult {
    let root = checked_workspace(&headers, &state, &req.workspace)?;
    mutate(
        &state.database,
        &req.request_id,
        "git.switch",
        &req,
        workspace::switch_branch(
            &root,
            req.branch.trim(),
            req.create,
            req.expected_head.as_deref(),
        ),
    )
    .await
}

pub(crate) async fn push(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<SyncRequest>,
) -> GitResult {
    let root = checked_workspace(&headers, &state, &req.workspace)?;
    mutate(
        &state.database,
        &req.request_id,
        "git.push",
        &req,
        workspace::push(&root, req.expected_head.as_deref()),
    )
    .await
}

pub(crate) async fn pull(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<SyncRequest>,
) -> GitResult {
    let root = checked_workspace(&headers, &state, &req.workspace)?;
    mutate(
        &state.database,
        &req.request_id,
        "git.pull",
        &req,
        workspace::pull(&root, req.expected_head.as_deref()),
    )
    .await
}

pub(crate) async fn add_worktree(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<AddWorktreeRequest>,
) -> GitResult {
    let root = checked_workspace(&headers, &state, &req.workspace)?;
    let target = PathBuf::from(&req.path);
    if !target.is_absolute() {
        return Err(
            error_response(StatusCode::BAD_REQUEST, "worktree path must be absolute").into(),
        );
    }
    mutate(
        &state.database,
        &req.request_id,
        "git.worktree.add",
        &req,
        workspace::add_worktree(&root, &target, req.branch.trim()),
    )
    .await
}

pub(crate) async fn remove_worktree(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<RemoveWorktreeRequest>,
) -> GitResult {
    let root = checked_workspace(&headers, &state, &req.workspace)?;
    let target = PathBuf::from(&req.path);
    if !target.is_absolute() {
        return Err(
            error_response(StatusCode::BAD_REQUEST, "worktree path must be absolute").into(),
        );
    }
    mutate(
        &state.database,
        &req.request_id,
        "git.worktree.remove",
        &req,
        workspace::remove_worktree(&root, &target),
    )
    .await
}

pub(crate) async fn create_pr(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreatePrRequest>,
) -> GitResult {
    let root = checked_workspace(&headers, &state, &req.workspace)?;
    mutate(
        &state.database,
        &req.request_id,
        "git.pr.create",
        &req,
        workspace::create_pr(
            &root,
            &req.title,
            &req.body,
            req.draft,
            req.expected_head.as_deref(),
        ),
    )
    .await
}

pub(crate) async fn edit_pr(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<EditPrRequest>,
) -> GitResult {
    let root = checked_workspace(&headers, &state, &req.workspace)?;
    mutate(
        &state.database,
        &req.request_id,
        "git.pr.edit",
        &req,
        workspace::edit_pr(
            &root,
            req.number,
            req.title.as_deref(),
            req.body.as_deref(),
            req.expected_repo.as_deref(),
        ),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;
    use yylva_core::GitMutationResponse;

    async fn unexpected() -> Result<GitMutationResponse, String> {
        panic!("request must not be executed")
    }

    #[tokio::test]
    async fn git_keys_bind_to_the_exact_action_and_request() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("test.db");
        state::initialize_database(&db).unwrap();
        let request = serde_json::json!({"message":"private fixture", "workspace":"a"});
        let first = mutate(&db, "one", "git.commit", &request, async {
            let duplicate = mutate(&db, "one", "git.commit", &request, unexpected())
                .await
                .into_response();
            assert_eq!(duplicate.status(), StatusCode::CONFLICT);
            Ok(GitMutationResponse {
                ok: true,
                action: "commit".into(),
                head: "abc".into(),
                branch: "feature".into(),
                detail: "done".into(),
                pr: None,
            })
        })
        .await
        .into_response();
        assert_eq!(first.status(), StatusCode::OK);
        let replay = mutate(&db, "one", "git.commit", &request, unexpected())
            .await
            .into_response();
        assert_eq!(replay.status(), StatusCode::OK);
        let read = |response: Response| axum::body::to_bytes(response.into_body(), 4096);
        let body = |bytes: &[u8]| serde_json::from_slice::<serde_json::Value>(bytes).unwrap();
        assert_eq!(
            body(&read(first).await.unwrap()),
            body(&read(replay).await.unwrap())
        );
        for (verb, data) in [
            ("git.push", request),
            ("git.commit", serde_json::json!({"workspace":"b"})),
        ] {
            let conflict = mutate(&db, "one", verb, &data, unexpected())
                .await
                .into_response();
            assert_eq!(conflict.status(), StatusCode::CONFLICT);
        }
        let conn = rusqlite::Connection::open(db).unwrap();
        let saved: String = conn
            .query_row("SELECT request FROM operations", [], |row| row.get(0))
            .unwrap();
        assert!(!saved.contains("private fixture"));
    }

    #[tokio::test]
    async fn uncertain_side_effect_or_unavailable_log_blocks_keyed_reexecution() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("test.db");
        let unavailable = mutate(&db, "key", "git.push", &(), unexpected())
            .await
            .into_response();
        assert_eq!(unavailable.status(), StatusCode::INTERNAL_SERVER_ERROR);
        state::initialize_database(&db).unwrap();
        let failed = mutate(&db, "key", "git.push", &(), async {
            Err("connection lost".into())
        })
        .await
        .into_response();
        assert_eq!(failed.status(), StatusCode::BAD_REQUEST);
        let replay = mutate(&db, "key", "git.push", &(), unexpected())
            .await
            .into_response();
        assert_eq!(replay.status(), StatusCode::CONFLICT);
    }
}
